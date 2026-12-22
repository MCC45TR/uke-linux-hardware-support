// SPDX-License-Identifier: MIT

use super::solver_policy::{self, Package, Plan};
use crate::{process, state};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const RPM_HEADER_QUERY: &str = "%{NAME}\x1f%|EPOCH?{%{EPOCH}}:{0}|\x1f%{VERSION}\x1f%{RELEASE}\x1f%{ARCH}\x1f@stored\x1f\x1f\x1f\x1f[%{PROVIDENAME} %{PROVIDEVERSION}\n]\x1f\x1f0\x1f%{SIZE}\x1e";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum Action { Install, Upgrade, Downgrade, Reinstall, Replaced, Remove }

impl Action {
    pub(super) fn text(self) -> &'static str {
        match self { Self::Install => "Install", Self::Upgrade => "Upgrade", Self::Downgrade => "Downgrade",
            Self::Reinstall => "Reinstall", Self::Replaced => "Replaced", Self::Remove => "Remove" }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Install, Self::Upgrade, Self::Downgrade, Self::Reinstall, Self::Replaced, Self::Remove]
            .into_iter().find(|action| action.text() == text)
    }

    fn inbound(self) -> bool { matches!(self, Self::Install | Self::Upgrade | Self::Downgrade | Self::Reinstall) }
}

pub(super) struct Change {
    pub action: Action,
    pub nevra: String,
    pub repository: String,
    pub rpm: Option<PathBuf>,
    pub archive_bytes: u64,
    pub install_bytes: u64,
}

// Only DNF's current RPM-only format can reach the privileged replay path.
pub(super) fn documents(input: &[u8]) -> Result<Vec<(Action, String, String, Option<PathBuf>)>, String> {
    let value = state::strict_json(input, 32).map_err(|_| "Malformed DNF replay transaction")?;
    let object = value.as_object().ok_or("Malformed DNF replay transaction")?;
    if value["version"] != "1.0" || object.keys().any(|key| !matches!(key.as_str(), "version" | "rpms")) {
        return Err("Unsupported DNF replay transaction contents".into());
    }
    let list = value["rpms"].as_array().ok_or("Missing DNF replay package list")?;
    if list.len() > 32_768 { return Err("DNF replay package list exceeds bounds".into()); }
    let mut result = Vec::with_capacity(list.len());
    let mut seen = BTreeSet::new();
    for row in list {
        let fields = row.as_object().ok_or("Invalid DNF replay package item")?;
        if fields.keys().any(|key| !matches!(key.as_str(), "action" | "nevra" | "repo_id" | "reason" | "package_path")) {
            return Err("Unsupported DNF replay package item key".into());
        }
        let action = row["action"].as_str().and_then(Action::parse).ok_or("Unknown DNF replay package action")?;
        let nevra = row["nevra"].as_str().filter(|name| !name.is_empty() && name.len() <= 1024
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+~^-:".contains(&byte)))
            .ok_or("Invalid DNF replay package identity")?;
        let source = row["repo_id"].as_str().ok_or("Missing DNF replay repository identity")?;
        if !seen.insert((action, nevra)) { return Err("Duplicate DNF replay package action".into()); }
        let (repo, rpm) = if action.inbound() {
            let repo = source.strip_prefix("@stored_transaction(").and_then(|value| value.strip_suffix(')'))
                .filter(|repo| !repo.is_empty() && repo.len() <= 256 && repo.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-:".contains(&byte)))
                .ok_or("Unknown DNF replay package provenance")?;
            let path = Path::new(row["package_path"].as_str().ok_or("Missing DNF replay package file")?);
            let components: Vec<_> = path.components().filter(|component| *component != Component::CurDir).collect();
            if !matches!(components.as_slice(), [Component::Normal(directory), Component::Normal(package)]
                if *directory == "packages" && package.as_encoded_bytes().ends_with(b".rpm")) {
                return Err("DNF replay package path escapes the private download directory".into());
            }
            (repo, Some(path.to_owned()))
        } else {
            if source != "@System" || fields.contains_key("package_path") { return Err("Invalid DNF replay outgoing item".into()); }
            (source, None)
        };
        result.push((action, nevra.to_owned(), repo.to_owned(), rpm));
    }
    Ok(result)
}

pub(super) fn safe_file(path: &Path) -> Result<fs::Metadata, String> {
    let info = fs::symlink_metadata(path).map_err(|_| "Cannot inspect DNF replay input")?;
    if !info.is_file() || info.uid() != 0 || info.nlink() != 1 || info.mode() & 0o022 != 0 {
        return Err("Untrusted DNF replay input".into());
    }
    Ok(info)
}

fn inspect(path: &Path) -> Result<String, String> {
    let mut command = Command::new("/usr/bin/rpm");
    command.args(["-qp", "--qf", RPM_HEADER_QUERY]).arg(path).env("LC_ALL", "C");
    let (status, bytes) = process::capture(&mut command, Duration::from_secs(10), 8 << 20)
        .map_err(|_| "Cannot read stored RPM header")?;
    if !status.success() { return Err("Cannot read stored RPM header".into()); }
    let value = String::from_utf8(bytes).map_err(|_| "Invalid stored RPM header")?;
    // rpm may report known keys while displaying a package header. This scan
    // only validates contents; signature verification remains a separate step.
    let value = value.lines().skip_while(|line| line.starts_with("warning: ")).collect::<Vec<_>>().join("\n");
    Ok(value)
}

// A merged kernel changes one default-profile RPM. This is never a
// permission to erase a kernel, its modules, a deployment RPM or a profile
// without its exact incoming successor in the same reviewed transaction.
fn profile_action(plan: &Plan<'_>, action: Action, nevra: &str) -> bool {
    plan.profile_change.as_ref().is_some_and(|(old, new)| match action {
        Action::Upgrade | Action::Install => new == nevra,
        Action::Replaced => old == nevra,
        _ => false,
    })
}

pub(super) fn validate(path: &Path, proposal: &Plan<'_>, installed: &[Package<'_>],
    selected: &str, synchronize: bool, ui: super::progress::Progress) -> Result<Vec<Change>, String> {
    let transaction = path.join("transaction.json");
    let metadata = safe_file(&transaction)?;
    if metadata.len() > 4 << 20 { return Err("DNF replay transaction exceeds bounds".into()); }
    let payload = state::read_bounded(&transaction, (4 << 20) + 1).map_err(|_| "Cannot read DNF replay transaction")?;
    if payload.len() as u64 != metadata.len() { return Err("DNF replay transaction changed during validation".into()); }
    let packages_path = path.join("packages");
    if let Ok(info) = fs::symlink_metadata(&packages_path) {
        if !info.is_dir() || info.uid() != 0 || info.mode() & 0o022 != 0 { return Err("Untrusted DNF replay package directory".into()); }
    }
    let installed_by_name = installed.iter().map(|package| (package.nevra(), package)).collect::<BTreeMap<_, _>>();
    let mut inbound = BTreeSet::new();
    let mut outbound = BTreeSet::new();
    let mut result = Vec::new();
    let rows = documents(&payload)?;
    let mut counter = ui.counter("Checking transaction", rows.len());
    for (action, nevra, repository, relative) in rows {
        if !synchronize && action == Action::Downgrade { return Err(format!("An update would downgrade {nevra}; use channel sync explicitly for version synchronization")); }
        let (rpm, archive_bytes, install_bytes) = if let Some(relative) = relative {
            let rpm = path.join(relative);
            let file = safe_file(&rpm)?;
            let header = inspect(&rpm)?;
            let headers = Package::parse(&header)?;
            let [package] = headers.as_slice() else { return Err("Incomplete stored RPM identity".into()); };
            if package.nevra() != nevra || solver_policy::private(package.name) || (package.protected() && action != Action::Install
                && !profile_action(proposal, action, &nevra)) {
                return Err(format!("Transaction would replace a protected or unrelated package: {nevra}"));
            }
            if proposal.retained_keys.contains(&package.key()) { return Err(format!("Transaction would alter a retained package: {nevra}")); }
            let target = proposal.targets.get(&package.key());
            if (solver_policy::kernel(package.name) && target.is_none()) || target.is_some_and(|target| target.nevra() != nevra)
                || (proposal.scope.contains(&package.key()) && target.map_or(selected, |target| target.repository) != repository)
            { return Err(format!("Solver selected a package outside its admitted repository or tuple: {nevra}")); }
            inbound.insert(nevra.to_owned());
            (Some(rpm), file.len(), package.size)
        } else {
            let package = installed_by_name.get(&nevra).ok_or_else(|| format!("DNF replay package is not in the locked RPM database: {nevra}"))?;
            if (package.protected() && !profile_action(proposal, action, &nevra)) || proposal.retained_keys.contains(&package.key()) {
                return Err(format!("Transaction would remove or replace a protected package: {nevra}"));
            }
            if action == Action::Remove && !proposal.returns.contains(&nevra) {
                return Err(format!("Transaction would remove {nevra}; refusing"));
            }
            outbound.insert(nevra.to_owned());
            (None, 0, package.size)
        };
        result.push(Change { action, nevra, repository, rpm, archive_bytes, install_bytes });
        counter.advance();
    }
    if let Some((old, new)) = &proposal.profile_change {
        if !outbound.contains(old) || !inbound.contains(new) {
            return Err("DNF omitted a required part of the selected kernel profile upgrade".into());
        }
    }
    for (old, replacement) in &proposal.renames {
        if !outbound.contains(old) || !inbound.contains(replacement) {
            return Err(format!("Solver omitted the complete declared rename: {old}"));
        }
    }
    for target in proposal.targets.values() {
        let nevra = target.nevra();
        let resident = installed_by_name.get(&nevra).is_some_and(|package| package.protected() || package.from_repo == target.repository);
        if !resident && !inbound.contains(&nevra) { return Err(format!("Solver omitted required replacement: {nevra}")); }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_exception_cannot_erase_or_downgrade_kernel_payloads() {
        let old = "senemos-uke-linux-kernel-mainline-dev-singleboot-7.3.9-9.fc46.aarch64";
        let new = "senemos-uke-linux-kernel-mainline-dev-singleboot-7.3.9-44.fc46.aarch64";
        let mut plan = Plan::default();
        assert!(!profile_action(&plan, Action::Replaced, old));
        plan.profile_change = Some((old.into(), new.into()));
        assert!(profile_action(&plan, Action::Replaced, old));
        assert!(profile_action(&plan, Action::Upgrade, new));
        for action in [Action::Remove, Action::Downgrade, Action::Reinstall] {
            assert!(!profile_action(&plan, action, old));
            assert!(!profile_action(&plan, action, new));
        }
        for suffix in ["core", "deploy-control", "modules", "boot"] {
            assert!(!profile_action(&plan, Action::Replaced, &old.replace("singleboot", suffix)));
        }
    }

    #[test]
    fn dnf_transaction_requires_exact_archive_paths_and_outbound_provenance() {
        let valid = br#"{"rpms":[{"nevra":"uke-test-2.22.0-5.fc46.noarch","action":"Downgrade","reason":"External User","repo_id":"@stored_transaction(uke-test-contract)","package_path":"./packages/uke-test-2.22.0-5.fc46.noarch.rpm"},{"nevra":"uke-test-2.22.0-6.fc46.noarch","action":"Replaced","reason":"External User","repo_id":"@System"}],"version":"1.0"}"#;
        let items = documents(valid).unwrap();
        assert_eq!(items[0].0, Action::Downgrade);
        assert_eq!(items[0].2, "uke-test-contract");
        assert_eq!(items[1].0, Action::Replaced);
        assert!(items[1].3.is_none());
        let original = std::str::from_utf8(valid).unwrap();
        for (old, new) in [("./packages/", "../packages/"), ("./packages/", "/packages/"),
            ("@System", "unknown"), ("Downgrade", "Arbitrary"), ("\"version\":\"1.0\"", "\"groups\":[],\"version\":\"1.0\"")] {
            assert!(documents(original.replace(old, new).as_bytes()).is_err());
        }
    }
}
