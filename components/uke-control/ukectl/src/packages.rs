// SPDX-License-Identifier: MIT

mod repository_selection;
mod journal;
mod progress;
mod solver_policy;
mod solver_session;
mod stored_transaction;
mod transaction;

use crate::{output, process, state};
use serde_json::json;
use std::collections::BTreeSet;
use std::ffi::CStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const REPOSITORY_PREFIX: &str = "copr:copr.fedorainfracloud.org:mcc45tr:";
const DOWNLOAD_ROOT: &str = "https://download.copr.fedorainfracloud.org/results/mcc45tr/";
const CHANNELS: [(&str, &str); 2] = [
    ("stable", "uke-linux"), ("dev", "uke-linux-dev"),
];

fn stored_name(value: &str) -> &str {
    if value == "unstable" { "dev" } else { value }
}

fn legacy_project(name: &str) -> bool {
    matches!(name, "uke-linux-test" | "uke-linux-unstable" | "uke-dev")
}

fn managed_repository_id(id: &str) -> bool {
    if legacy_project(id.strip_prefix(REPOSITORY_PREFIX).unwrap_or(id)) { return true; }
    if let Some(id) = id.strip_prefix(REPOSITORY_PREFIX) {
        CHANNELS.iter().any(|(_, project)| id == *project || id.strip_prefix(project).is_some_and(|part| part.starts_with(":custom:")))
    } else {
        CHANNELS.iter().any(|(_, project)| id == *project)
    }
}

fn dnf_configuration(option: &str) -> Result<String, String> {
    let mut command = Command::new("/usr/bin/dnf5");
    command.arg("--cacheonly").arg(option).env("LC_ALL", "C");
    let (status, bytes) = process::capture(&mut command, Duration::from_secs(10), 8 << 20)
        .map_err(|_| "Cannot read the Fedora DNF repository configuration")?;
    if !status.success() {
        return Err("Cannot read the Fedora DNF repository configuration".into());
    }
    String::from_utf8(bytes).map_err(|_| "Invalid DNF repository configuration".into())
}

fn entries(value: &str) -> impl Iterator<Item = &str> {
    value.split(|character: char| character == ',' || character.is_ascii_whitespace())
        .filter(|item| !item.is_empty())
}

fn unique_ids(main: &str) -> Result<(), String> {
    let directories = main.lines().filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| (key.trim() == "reposdir").then_some(value))
        .ok_or("DNF repository directories are unavailable")?;
    let mut seen = BTreeSet::new();
    for directory in entries(directories) {
        let Ok(files) = fs::read_dir(directory) else { continue };
        for file in files {
            let Ok(file) = file else { break };
            let path = file.path();
            if path.extension().is_none_or(|extension| extension != "repo") {
                continue;
            }
            let bytes = state::read_bounded(&path, (8 << 20) + 1).map_err(|_| "Cannot read repository definitions")?;
            if bytes.len() > 8 << 20 {
                return Err("Repository definitions exceed the read limit".into());
            }
            let text = std::str::from_utf8(&bytes).map_err(|_| "Invalid repository definitions")?;
            for line in text.lines() {
                if let Some(section) = line.trim_start_matches([' ', '\t']).strip_prefix('[') {
                    let (id, _) = section.split_once(']').ok_or("Malformed repository section")?;
                    if !seen.insert(id.to_owned()) {
                        return Err(format!("Duplicate repository ID: {id}; repair its definitions before switching channels"));
                    }
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone)]
struct Repository<'a> {
    id: &'a str,
    enabled: bool,
    baseurl: &'a str,
    excludes: &'a str,
    gpgcheck: bool,
    sslverify: bool,
    key: &'a str,
    redirected: bool,
}

impl Repository<'_> {
    fn identified_channel(&self) -> Option<&'static str> {
        let id = self.id.strip_prefix(REPOSITORY_PREFIX).unwrap_or(self.id);
        CHANNELS.iter().find_map(|(channel, project)| (id == *project).then_some(*channel))
    }

    fn managed(&self) -> bool {
        if self.id.strip_prefix(REPOSITORY_PREFIX).is_some_and(|id| {
            id.split_once(":custom:").is_some_and(|(project, _)|
                CHANNELS.iter().any(|(_, expected)| project == *expected))
        }) {
            return false;
        }
        legacy_project(self.id.strip_prefix(REPOSITORY_PREFIX).unwrap_or(self.id))
            || self.identified_channel().is_some() || entries(self.baseurl).any(|url| {
            url.strip_prefix(DOWNLOAD_ROOT).and_then(|path| path.split_once('/'))
                .is_some_and(|(project, _)| legacy_project(project) || CHANNELS.iter().any(|(_, expected)| project == *expected))
        })
    }

    fn channel(&self) -> Option<&'static str> {
        let id = self.id.strip_prefix(REPOSITORY_PREFIX).unwrap_or(self.id);
        if id == "uke-linux-test" || id.contains(":custom:") || self.redirected { return None; }
        if self.baseurl.is_empty() { return self.identified_channel(); }
        let mut selected = self.identified_channel();
        for url in entries(self.baseurl) {
            let (project, path) = url.strip_prefix(DOWNLOAD_ROOT)?.split_once('/')?;
            let chroot = path.strip_suffix('/').unwrap_or(path);
            if !chroot.starts_with("fedora-") || chroot.contains('/') { return None; }
            let channel = match project {
                // These aliases only identify the previous channel. Never use
                // their URL or key as the source for the new transaction.
                "uke-linux-unstable" | "uke-dev" if self.gpgcheck && self.sslverify
                    && matches!(id, "uke-selected" | "uke-linux-unstable" | "uke-dev" | "uke-linux-dev")
                    && matches!(chroot, "fedora-rawhide-aarch64" | "fedora-rawhide-$basearch"
                        | "fedora-$releasever-$basearch" | "fedora-$releasever-aarch64") => "dev",
                _ => CHANNELS.iter().find_map(|(channel, expected)| (project == *expected).then_some(*channel))?,
            };
            if selected.is_some_and(|previous| previous != channel) { return None; }
            selected = Some(channel);
        }
        selected
    }
}

// An enabled but ambiguous selection must never fall back to an older saved
// preference. The saved record is authoritative only without enabled sources.
fn current_channel<'a>(repos: &[Repository<'_>], saved: Option<&'a str>) -> Option<&'a str> {
    let mut enabled = repos.iter().filter(|repo| repo.enabled);
    let Some(first) = enabled.next() else { return saved };
    let channel = first.channel()?;
    enabled.all(|repo| repo.channel() == Some(channel)).then_some(channel)
}

const CHANNEL_HINT: &str = "Cannot determine the Uke channel. Run uke-control channel status, then sudo uke-control channel select stable or dev";

fn repositories(config: &str) -> Result<Vec<Repository<'_>>, String> {
    let mut result = Vec::new();
    for section in config.split("======== \"").skip(1) {
        let (id, values) = section.split_once("\" repository configuration: ========\n")
            .ok_or("Invalid DNF repository configuration")?;
        let mut enabled = None;
        let mut baseurl = "";
        let mut excludes = "";
        let mut gpgcheck = false;
        let mut sslverify = false;
        let mut signing_key = "";
        let mut redirected = false;
        for line in values.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            match key.trim() {
                "enabled" => match value.trim() {
                    "1" => enabled = Some(true),
                    "0" => enabled = Some(false),
                    _ => return Err("Invalid DNF repository enablement".into()),
                },
                "gpgkey" => signing_key = value.trim(),
                "metalink" | "mirrorlist" => redirected |= !value.trim().is_empty(),
                "baseurl" => baseurl = value.trim(),
                "excludepkgs" => excludes = value.trim(),
                "pkg_gpgcheck" => gpgcheck = value.trim() == "1",
                "sslverify" => sslverify = value.trim() == "1",
                _ => {}
            }
        }
        let repo = Repository { id, enabled: enabled.ok_or("Missing DNF repository enablement")?, baseurl, excludes, gpgcheck, sslverify, key: signing_key, redirected };
        if repo.managed() {
            result.push(repo);
        }
    }
    Ok(result)
}

fn saved_channel(path: &Path) -> Result<Option<String>, String> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Cannot read channel record".into()),
    };
    let attrs = file.metadata().map_err(|_| "Untrusted channel record")?;
    let parent = fs::symlink_metadata(path.parent().ok_or("Untrusted channel record")?)
        .map_err(|_| "Untrusted channel record")?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.nlink() != 1 || attrs.mode() & 0o022 != 0
        || !parent.is_dir() || parent.uid() != 0 || parent.mode() & 0o022 != 0
    {
        return Err("Untrusted channel record".into());
    }
    let mut value = String::new();
    file.take(65).read_to_string(&mut value).map_err(|_| "Unreadable channel record")?;
    if value.len() > 64 {
        return Err("Unreadable or oversized channel record".into());
    }
    if value.ends_with('\n') { value.pop(); }
    let value = stored_name(&value).to_owned();
    if !CHANNELS.iter().any(|(name, _)| *name == value) {
        return Err("Invalid channel record".into());
    }
    Ok(Some(value))
}

pub fn channel_status(as_json: bool) -> Result<String, String> {
    let saved = saved_channel(Path::new("/etc/uke-control/channel"))?;
    let root = unsafe { libc::geteuid() } == 0;
    let pending = if root {
        Some(saved_channel(Path::new(state::DIRECTORY).join("channel-pending").as_path())?.unwrap_or_default())
    } else { None };
    unique_ids(&dnf_configuration("--dump-main-config")?)?;
    let configuration = dnf_configuration("--dump-repo-config=*")?;
    let repos = repositories(&configuration)?;
    let selected = current_channel(&repos, saved.as_deref());
    let inferred = repos.iter().any(|repo| repo.enabled) && selected.is_some() && selected != saved.as_deref();
    let mut uts = MaybeUninit::<libc::utsname>::uninit();
    if unsafe { libc::uname(uts.as_mut_ptr()) } != 0 {
        return Err("Cannot read running kernel identity".into());
    }
    let uts = unsafe { uts.assume_init() };
    let kernel = unsafe { CStr::from_ptr(uts.release.as_ptr()) }.to_string_lossy();
    let journal = if root { journal::Record::read(&Path::new(state::DIRECTORY).join("channel-operation"))?
        .map(|record| record.report()) } else { None };
    let payload = json!({
        "schema": "org.uke.control.channel.v1", "selected": selected,
        "inferred": inferred, "pending": pending,
        "pending_readable": root, "running_kernel": kernel, "operation": journal,
        "repositories": repos.iter().map(|repo| json!({"id": repo.id, "enabled": repo.enabled})).collect::<Vec<_>>(),
    });
    let result = output::result(payload.to_string().as_bytes(), as_json)?;
    Ok(if as_json { result } else { format!("Package channel\n{result}") })
}

pub use repository_selection::select as select_repository;
pub use journal::resume_sync;
pub use transaction::run as run_transaction;

#[cfg(test)]
mod tests {
    #[test]
    fn repair_uses_one_channel_and_preserves_active_alias_exclusions() {
        let old = Repository { id: "uke-dev", enabled: true, excludes: "local-a,local-b",
            baseurl: "https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-dev/fedora-$releasever-$basearch/",
            gpgcheck: true, sslverify: true, key: "", redirected: false };
        let current = Repository { id: "uke-linux-dev", baseurl: "", excludes: "local-b local-c", ..old };
        let stable = Repository { id: "uke-linux", baseurl: "", ..old };
        let testing = Repository { id: "uke-linux-test", baseurl: "", ..old };
        assert_eq!(current_channel(&[], Some("stable")), Some("stable"));
        assert_eq!(current_channel(&[], None), None);
        assert_eq!(current_channel(&[Repository {enabled:false, ..old}], Some("stable")), Some("stable"));
        assert_eq!(current_channel(&[old.clone(), stable], Some("dev")), None);
        assert_eq!(current_channel(&[testing], Some("dev")), None);
        let active = [old, current];
        assert_eq!(current_channel(&active, None), Some("dev"));
        let plan = repository_selection::plan(&active, "dev", "rawhide").unwrap();
        assert!(plan.overrides.contains("excludepkgs=,local-a local-b local-c"));
        assert!(plan.overrides.contains("[uke-dev]\nenabled=0"));
        assert!(!plan.overrides.contains("/uke-dev/"));
        assert_eq!(plan.overrides.matches("enabled=1").count(), 1);
    }

    #[test]
    fn migrate_only_the_known_unstable_rawhide_source() {
        let legacy = Repository { id: "uke-selected", enabled: true,
            baseurl: "https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-unstable/fedora-rawhide-aarch64/",
            excludes: "", gpgcheck: true, sslverify: true, key: "", redirected: false };
        assert_eq!(legacy.channel(), Some("dev"));
        assert_eq!(Repository { id: "copr:copr.fedorainfracloud.org:mcc45tr:uke-linux-unstable", ..legacy }.channel(), Some("dev"));
        assert_eq!(Repository { id: "uke-linux", ..legacy }.channel(), None);
        assert_eq!(Repository { sslverify: false, ..legacy }.channel(), None);
        assert_eq!(Repository { gpgcheck: false, ..legacy }.channel(), None);
        for url in [legacy.baseurl.replace("rawhide", "45"), legacy.baseurl.replace("unstable", "test"),
            legacy.baseurl.replace("unstable", "unstable:custom:one"), legacy.baseurl.replace("mcc45tr", "other")] {
            assert_eq!(Repository { baseurl: &url, ..legacy }.channel(), None);
        }
        let plan = repository_selection::plan(&[legacy], "dev", "rawhide").unwrap();
        assert!(plan.overrides.contains("[uke-selected]\nenabled=0"));
        assert!(plan.overrides.contains("uke-linux-dev/fedora-rawhide-$basearch/"));
        assert!(!plan.overrides.contains("uke-linux-unstable/"));
    }

    use super::*;

    #[test]
    fn recognizes_main_aliases_without_adopting_custom_build_repositories() {
        let current = Repository { id: "uke-selected", enabled: true,
            baseurl: "https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-dev/fedora-rawhide-$basearch/",
            excludes: "", gpgcheck: true, sslverify: true, key: "", redirected: false };
        assert!(current.managed());
        assert_eq!(current.channel(), Some("dev"));
        let custom = Repository { baseurl: "https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-dev:custom:fixture/fedora-rawhide-aarch64/", ..current };
        assert!(!custom.managed());
        assert_eq!(custom.channel(), None);
        let custom_id = Repository { id: "copr:copr.fedorainfracloud.org:mcc45tr:uke-linux-dev:custom:fixture",
            ..current };
        assert!(!custom_id.managed());
    }

    #[test]
    fn reads_effective_dnf_repo_enablement_without_other_config_values() {
        let input = "======== \"uke-selected\" repository configuration: ========\nbaseurl = https://download.copr.fedorainfracloud.org/results/mcc45tr/uke-linux-dev/fedora-rawhide-aarch64/\nenabled = 1\npassword\n======== \"fedora\" repository configuration: ========\nbaseurl =\nenabled = 0\n";
        let result = repositories(input).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].id, "uke-selected");
        assert!(result[0].enabled);
        assert_eq!(result[0].channel(), Some("dev"));
        assert!(repositories(&input.replace("enabled = 1", "enabled = maybe")).is_err());
    }

    #[test]
    fn reads_legacy_package_receipts_and_refuses_automatic_replay() {
        let text = "format=1\nid=0123456789abcdef0123456789abcdef\nchannel=unstable\nphase=rpm_started\nkernel=7.3.6-35-unstable\nboot_required=1\n";
        let decoded = journal::Record::decode(text).unwrap();
        assert_eq!(decoded.channel(), "dev");
        let record = decoded.report();
        assert_eq!(record["mode"], "sync");
        assert_eq!(record["phase"], "rpm_started");
        assert_eq!(record["needs_recovery"], true);
        assert_eq!(record["resume_action"], "inspect_rpm_history_no_automatic_retry");
        assert!(journal::Record::decode(&text.replace("rpm_started", "unknown")).is_err());
        assert!(journal::Record::decode(&format!("{text}phase=complete\n")).is_err());
    }
}
