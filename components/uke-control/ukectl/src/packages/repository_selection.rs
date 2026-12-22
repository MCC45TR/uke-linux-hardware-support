// SPDX-License-Identifier: MIT

use super::{dnf_configuration, entries, journal::{Phase, Record}, repositories, saved_channel, unique_ids, Repository,
    CHANNELS, DOWNLOAD_ROOT, REPOSITORY_PREFIX};
use crate::{boot, output, state};
use serde_json::json;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

const DEFINITIONS: &str = "/etc/yum.repos.d/uke-control-channels.repo";
pub(super) const OVERRIDES: &str = "/etc/dnf/repos.override.d/zz-uke-control.repo";
pub(super) const PRERELEASE: [&str; 3] = ["senemos-uke-linux-kernel-*-*rc[0-9]*.*",
    "senemos-uke-linux-kernel-*-*alpha*.*", "senemos-uke-linux-kernel-*-*beta*.*"];

fn require(condition: bool, message: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message.into()) }
}

pub(super) struct FedoraRelease {
    pub target: &'static str,
    pub dist: String,
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn rawhide_provider(report: &str) -> Result<&str, String> {
    let error = "Cannot verify a single Fedora Rawhide release provider. Check rpm -q fedora-release-common";
    let mut lines = report.lines();
    let mut header = lines.next().ok_or(error)?.split('\t');
    require(header.next() == Some("fedora-release-common"), error)?;
    let number = header.next().filter(|v| digits(v)).ok_or(error)?;
    require(header.next() == Some("Fedora Project") && header.next().is_none(), error)?;
    let mut capabilities = lines.filter(|line| line.starts_with("system-release(releasever)\t"));
    require(capabilities.next() == Some("system-release(releasever)\trawhide") && capabilities.next().is_none(), error)?;
    Ok(number)
}

fn rpm_release() -> Result<String, String> {
    use std::process::Command;
    use std::time::Duration;
    let mut rpm = Command::new("/usr/bin/rpm");
    rpm.args(["-q", "--whatprovides", "system-release(releasever)", "--qf",
        "%{NAME}\t%{VERSION}\t%{VENDOR}\n[%{PROVIDENAME}\t%{PROVIDEVERSION}\n]"]);
    let (status, bytes) = crate::process::capture(&mut rpm, Duration::from_secs(10), 65536)
        .map_err(|_| "Cannot query the Fedora release RPM")?;
    require(status.success(), "Cannot identify the installed Fedora release RPM")?;
    String::from_utf8(bytes).map_err(|_| "Invalid Fedora release RPM metadata".into())
}

fn fedora_release(input: &str, variables: &str, provider: impl FnOnce() -> Result<String, String>) -> Result<FedoraRelease, String> {
    let keys = ["ID", "VERSION_ID", "VERSION", "RELEASE_TYPE",
        "REDHAT_BUGZILLA_PRODUCT_VERSION", "REDHAT_SUPPORT_PRODUCT_VERSION"];
    let mut fields = [None; 6];
    for (key, value) in input.lines().filter_map(|line| line.split_once('=')) {
        if let Some(index) = keys.iter().position(|&name| name == key) {
            let value = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\''))).unwrap_or(value);
            require(fields[index].replace(value).is_none(), "Duplicate Fedora release field in os-release")?;
        }
    }
    let [id, version, name, kind, bugs, support] = fields.map(Option::unwrap_or_default);
    require(id == "fedora", "Uke updates require Fedora")?;
    let mut versions = variables.lines().filter_map(|line| line.split_once('='))
        .filter_map(|(key, value)| (key.trim() == "releasever").then(|| value.trim()));
    let detected = versions.next().ok_or("Cannot resolve Fedora releasever")?;
    require(versions.next().is_none(), "Ambiguous DNF releasever")?;
    require(digits(detected) || detected == "rawhide", "Invalid DNF releasever")?;
    require(digits(version) || version == "rawhide" || fields[1].is_none(), "Invalid Fedora VERSION_ID")?;
    let mismatch = "Fedora release data disagrees with DNF. Check /etc/os-release and dnf5 --dump-variables";
    if digits(version) && digits(detected) { require(version == detected, mismatch)?; }
    let label = name == "Rawhide" || name == format!("{version} (Rawhide)")
        || name == format!("{version} (Rawhide Prerelease)");
    let marker = bugs == "rawhide" || support == "rawhide";
    if detected == "rawhide" || version == "rawhide" || label || marker {
        require(matches!(kind, "" | "development") && matches!(bugs, "" | "rawhide")
            && matches!(support, "" | "rawhide"), mismatch)?;
        // Prefer the numeric spin identity. On minimal images corroborate the
        // exact Rawhide releasever and dist number with the installed provider.
        let number = if digits(version) && (label || (kind == "development" && marker && detected == "rawhide")) {
            version.to_owned()
        } else if version == "rawhide" && digits(detected) {
            detected.to_owned()
        } else {
            require(detected == "rawhide" && (version == "rawhide" || kind == "development" || marker), mismatch)?;
            let report = provider()?;
            let rpm = rawhide_provider(&report)?;
            require(!digits(version) || version == rpm, mismatch)?;
            rpm.to_owned()
        };
        return Ok(FedoraRelease { target: "rawhide", dist: format!(".fc{number}") });
    }
    let target = match version {
        "44" => "44",
        "45" => "45",
        _ => return Err("Unsupported Fedora identity. Supported Uke targets are Fedora 44, 45 and Rawhide".into()),
    };
    Ok(FedoraRelease { target, dist: format!(".fc{version}") })
}

fn read_identity(system: &Path, vendor: &Path) -> Result<String, String> {
    let read = |path: &Path| state::read_bounded(path, (1 << 20) + 1);
    let os = read(system).or_else(|err| {
        if err.kind() == io::ErrorKind::NotFound { read(vendor) } else { Err(err) }
    }).map_err(|_| "Cannot read Fedora release")?;
    require(os.len() <= 1 << 20, "Oversized Fedora release configuration")?;
    String::from_utf8(os).map_err(|_| "Invalid Fedora release configuration".into())
}

pub(super) fn installed_release() -> Result<FedoraRelease, String> {
    let input = read_identity(Path::new("/etc/os-release"), Path::new("/usr/lib/os-release"))?;
    fedora_release(&input, &dnf_configuration("--dump-variables")?, rpm_release)
}

pub(super) fn trusted_directory(path: &Path) -> Result<File, String> {
    let mut current = PathBuf::from("/");
    require(path.is_absolute(), "Untrusted repository directory")?;
    for item in path.components().skip(1) {
        let Component::Normal(part) = item else { return Err("Untrusted repository directory".into()) };
        current.push(part);
        if let Err(error) = DirBuilder::new().mode(0o755).create(&current) {
            if error.kind() != io::ErrorKind::AlreadyExists { return Err("Cannot create trusted directory".into()); }
        }
        let info = fs::symlink_metadata(&current).map_err(|_| "Cannot inspect repository directory")?;
        require(info.is_dir() && info.uid() == 0 && info.mode() & 0o022 == 0, "Untrusted repository directory")?;
    }
    OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)
        .map_err(|_| "Cannot open trusted repository directory".into())
}

pub(super) fn root_read(path: &Path) -> Result<Option<String>, String> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("Untrusted repository configuration".into()),
    };
    let info = file.metadata().map_err(|_| "Cannot inspect repository configuration")?;
    require(info.is_file() && info.uid() == 0 && info.nlink() == 1 && info.mode() & 0o022 == 0,
        "Untrusted repository configuration")?;
    let mut contents = String::new();
    file.take((1 << 20) + 1).read_to_string(&mut contents).map_err(|_| "Cannot read repository configuration")?;
    require(contents.len() <= 1 << 20, "Oversized repository configuration")?;
    Ok(Some(contents))
}

pub(super) fn commit(path: &Path, directory: &File, text: &str, mode: u32) -> Result<(), String> {
    let _ = root_read(path)?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = Path::new(&temporary);
    let mut output = OpenOptions::new().write(true).create_new(true).mode(mode)
        .custom_flags(libc::O_NOFOLLOW).open(temporary)
        .map_err(|_| format!("Interrupted or concurrent write at {}; inspect before retrying", temporary.display()))?;
    output.set_permissions(Permissions::from_mode(mode)).and_then(|()| output.write_all(text.as_bytes()))
        .and_then(|()| output.sync_all()).and_then(|()| fs::rename(temporary, path)).and_then(|()| directory.sync_all())
        .map_err(|_| "Cannot durably commit repository configuration".into())
}

pub(super) fn lock_dnf(main: &str) -> Result<File, String> {
    let get = |name| main.lines().filter_map(|line| line.split_once('=')).find_map(|(key, value)| (key.trim() == name).then(|| value.trim()));
    require(get("installroot") == Some("/"), "Unsupported DNF installroot for channel selection")?;
    let persist = Path::new(get("persistdir").ok_or("DNF persistence directory unavailable")?);
    trusted_directory(persist)?;
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o644)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(persist.join("system-repo.lock"))
        .map_err(|_| "Cannot open DNF system repository lock")?;
    let info = file.metadata().map_err(|_| "Cannot inspect DNF system repository lock")?;
    require(info.is_file() && info.uid() == 0 && info.nlink() == 1 && info.mode() & 0o022 == 0, "Untrusted DNF system repository lock")?;
    // libdnf5 holds a POSIX whole-file lock on this inode. Keep it open for the publication.
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = libc::F_WRLCK as i16;
    lock.l_whence = libc::SEEK_SET as i16;
    // Give a short-lived metadata refresh a chance to release its lock.
    // Never unlink the lock file or wait indefinitely on a running transaction.
    for attempt in 0..=20 {
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) } == 0 { return Ok(file); }
        let error = io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(libc::EAGAIN | libc::EACCES)) {
            return Err(format!("Cannot acquire DNF system repository lock: {error}"));
        }
        if attempt < 20 { std::thread::sleep(std::time::Duration::from_millis(250)); }
    }
    Err("Another package manager still holds the system repository lock. Wait for it to finish and retry".into())
}

pub(super) struct Plan { pub ids: BTreeSet<String>, pub definitions: String, pub overrides: String, release: String }

// Use the same administrator exclusions in the preview, solver and published
// configuration, including when consolidating multiple aliases of one channel.
pub(super) fn exclusions<'a>(existing: &[Repository<'a>], channel: &str, id: &str) -> Result<Vec<&'a str>, String> {
    let mut result = BTreeSet::new();
    for repo in existing.iter().filter(|repo| repo.id == id || (repo.enabled && repo.channel() == Some(channel))) {
        for value in entries(repo.excludes).filter(|item| !PRERELEASE.contains(item)) {
            require(!value.bytes().any(|b| b.is_ascii_control()), "Invalid DNF package exclusion")?;
            result.insert(value);
        }
    }
    Ok(result.into_iter().collect())
}

pub(super) fn plan(existing: &[Repository<'_>], selected: &str, release: &str) -> Result<Plan, String> {
    require(CHANNELS.iter().any(|(name, _)| *name == selected), "Unknown channel")?;
    require(selected != "dev" || release == "rawhide", "The Dev channel is available only on Fedora Rawhide")?;
    let mut plan = Plan { ids: BTreeSet::new(), definitions: String::new(), overrides: String::new(), release: release.into() };
    for (channel, project) in CHANNELS {
        if channel == "dev" && release != "rawhide" { continue; }
        let id = format!("{REPOSITORY_PREFIX}{project}");
        let prefix = format!("{DOWNLOAD_ROOT}{project}/");
        let url = format!("{prefix}fedora-{release}-$basearch/");
        let saved = existing.iter().find(|repo| repo.id == id);
        if saved.is_none() {
            let _ = write!(plan.definitions, "[{id}]\nname=Uke {project}\nbaseurl={url}\nenabled=0\ngpgcheck=1\n\n");
        }
        let enabled = u8::from(channel == selected);
        let _ = write!(plan.overrides, "[{id}]\nenabled={enabled}\nbaseurl={url}\nmetalink=\nmirrorlist=\n\
            gpgkey={prefix}pubkey.gpg\ngpgcheck=1\npkg_gpgcheck=1\nsslverify=1\npriority=1\nskip_if_unavailable=0\nexcludepkgs=,");
        for exclude in exclusions(existing, channel, &id)? {
            let _ = write!(plan.overrides, "{exclude} ");
        }
        if selected != "dev" {
            for exclude in PRERELEASE { let _ = write!(plan.overrides, "{exclude} "); }
        }
        plan.overrides.push_str("\n\n");
        plan.ids.insert(id);
    }
    for repo in existing {
        require(!repo.id.is_empty() && repo.id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte)),
            "Invalid DNF repository identifier")?;
        if plan.ids.insert(repo.id.into()) { let _ = write!(plan.overrides, "[{}]\nenabled=0\n\n", repo.id); }
    }
    Ok(plan)
}

pub(super) fn verify(plan: &Plan, selected: &str, project: &str) -> Result<(), String> {
    unique_ids(&dnf_configuration("--dump-main-config")?)?;
    let config = dnf_configuration("--dump-repo-config=*")?;
    verify_config(plan, selected, project, &config)
}

fn verify_config(plan: &Plan, selected: &str, project: &str, config: &str) -> Result<(), String> {
    let repos = repositories(config)?;
    let id = format!("{REPOSITORY_PREFIX}{project}");
    require(repos.iter().filter(|repo| repo.enabled).count() == 1, "Expected one enabled Uke repository")?;
    for expected in &plan.ids {
        let repo = repos.iter().find(|repo| repo.id == expected).ok_or_else(|| format!("Persisted repository is missing or ambiguous: {expected}"))?;
        require(repo.enabled == (*expected == id), "A repository override conflicts with the selected channel")?;
        if repo.enabled {
            let url = format!("{DOWNLOAD_ROOT}{project}/fedora-{}-aarch64/", plan.release);
            let key = format!("{DOWNLOAD_ROOT}{project}/pubkey.gpg");
            require(repo.gpgcheck && repo.sslverify && repo.channel() == Some(selected)
                && repo.baseurl == url && repo.key == key && !repo.redirected,
                "The effective Uke repository URL, key or verification policy conflicts with the selected channel")?;
        }
    }
    Ok(())
}

fn restore(path: &Path, directory: &File, before: Option<&str>, written: &str) -> Result<(), String> {
    let current = root_read(path)?;
    if current.as_deref() == before { return Ok(()); }
    require(current.as_deref() == Some(written), "Repository configuration changed concurrently")?;
    if let Some(before) = before { commit(path, directory, before, 0o644) }
    else { fs::remove_file(path).and_then(|_| directory.sync_all()).map_err(|_| "Cannot restore repository file".into()) }
}

pub(super) fn publish(plan: &Plan, selected: &str, project: &str) -> Result<(), String> {
    let definitions = Path::new(DEFINITIONS);
    let overrides = Path::new(OVERRIDES);
    let definitions_dir = trusted_directory(definitions.parent().ok_or("Invalid repository directory")?)?;
    let overrides_dir = trusted_directory(overrides.parent().ok_or("Invalid override directory")?)?;
    let previous = root_read(overrides)?;
    let original = root_read(definitions)?;
    let mut contents = original.clone().unwrap_or_default();
    if !contents.is_empty() && !contents.ends_with('\n') { contents.push('\n'); }
    contents.push_str(&plan.definitions);
    require(contents.len() <= 1 << 20 && plan.overrides.len() <= 1 << 20, "Repository configuration would exceed the read limit")?;
    let apply = || {
        if !plan.definitions.is_empty() { commit(definitions, &definitions_dir, &contents, 0o644)?; }
        if previous.as_ref() != Some(&plan.overrides) { commit(overrides, &overrides_dir, &plan.overrides, 0o644)?; }
        verify(plan, selected, project)
    };
    if let Err(error) = apply() {
        let policy = restore(overrides, &overrides_dir, previous.as_deref(), &plan.overrides);
        let repos = if plan.definitions.is_empty() { Ok(()) }
            else { restore(definitions, &definitions_dir, original.as_deref(), &contents) };
        if policy.is_err() || repos.is_err() {
            return Err(format!("{error}. Could not restore repository configuration. Inspect {DEFINITIONS} and {OVERRIDES}"));
        }
        return Err(error);
    }
    Ok(())
}

pub fn select(arguments: &[OsString], as_json: bool) -> Result<String, (String, u8)> {
    let usage = |text: &str| (text.into(), 2);
    let [target, flags @ ..] = arguments else { return Err(usage("Channel selection requires stable or dev")) };
    let (selected, _) = CHANNELS.iter().find(|(channel, _)| target == *channel).copied()
        .ok_or_else(|| usage("Channel selection requires stable or dev"))?;
    configure(Some(selected), flags, as_json)
}

pub(super) fn configure(requested: Option<&str>, flags: &[OsString], as_json: bool) -> Result<String, (String, u8)> {
    let usage = |text: &str| (text.into(), 2);
    let repair = requested.is_none();
    let (mut dry, mut yes) = (false, false);
    for flag in flags {
        match flag.to_str() {
            Some("--check") if repair && !dry => dry = true,
            Some("--dry-run") if !dry => dry = true,
            Some("--yes") if !yes => yes = true,
            Some("--dry-run") => return Err(usage("Duplicate preview option")),
            Some("--yes") => return Err(usage("Duplicate --yes")),
            _ => return Err((format!("Unknown package option: {}", flag.to_string_lossy()), 2)),
        }
    }
    if as_json && !dry && !yes { return Err(usage("--json package changes require --yes; use --dry-run or --check for a preview")); }
    let run = || -> Result<String, String> {
        state::require_root()?;
        boot::require_board()?;
        let manager = Path::new(state::DIRECTORY);
        let _manager = state::lock(manager, false)?;
        require(saved_channel(&manager.join("channel-pending"))?.is_none(), "An interrupted channel transaction exists; run channel sync")?;
        require(!manager.join("channel-operation.new").try_exists().map_err(|_| "Cannot inspect operation record")?,
            "An interrupted operation-record write exists; inspect it before another mutation")?;
        if let Some(operation) = Record::read(&manager.join("channel-operation"))? {
            require(matches!(operation.phase(), Phase::Prepared | Phase::Repositories | Phase::Complete),
                "A package operation lost its pending marker; inspect RPM history before proceeding")?;
        }
        let ui = super::progress::Progress::new(as_json);
        let (config, _dnf) = ui.busy("Checking repositories", || {
            let config = dnf_configuration("--dump-main-config")?;
            let lock = lock_dnf(&config)?;
            Ok((config, lock))
        })?;
        unique_ids(&config)?;
        let definitions = dnf_configuration("--dump-repo-config=*")?;
        let repos = repositories(&definitions)?;
        let saved = if repair { saved_channel(Path::new("/etc/uke-control/channel"))? } else { None };
        let selected = requested.or_else(|| super::current_channel(&repos, saved.as_deref())).ok_or(super::CHANNEL_HINT)?;
        let project = CHANNELS.iter().find_map(|(name, project)| (*name == selected).then_some(*project)).ok_or("Unknown channel")?;
        let release = installed_release()?;
        let plan = plan(&repos, selected, release.target)?;
        let changes = !plan.definitions.is_empty() || root_read(Path::new(OVERRIDES))?.as_ref() != Some(&plan.overrides);
        if !changes { verify(&plan, selected, project)?; }
        if !dry && changes {
            if !yes {
                if repair { print!("Repair Uke repositories for {selected} (Fedora {}) without installing packages? [y/N] ", release.target); }
                else { print!("Switch the active Uke software repository? [y/N] "); }
                io::stdout().flush().map_err(|_| "Cannot show repository confirmation")?;
                let mut answer = String::new();
                io::stdin().lock().take(8).read_line(&mut answer).map_err(|_| "Cancelled")?;
                require(matches!(answer.as_str(), "y\n" | "Y\n" | "y" | "Y"), "Cancelled")?;
            }
            let _signals = CriticalSignals::block()?;
            ui.note("Applying repository settings...");
            publish(&plan, selected, project)?;
        }
        let report = json!({"schema": "org.uke.control.packages.v1", "channel": selected, "copr": project,
            "mode": if repair { "repair" } else { "repositories" }, "fedora": release.target, "dist": release.dist,
            "repository_changes": changes, "packages": [], "reboot_requested": false, "preview_only": dry, "operation_completed": !dry});
        if ui.enabled {
            let action = if !changes { "Repositories are up to date" } else if dry { "Repository changes available" }
                else if repair { "Repositories repaired" } else { "Channel changed" };
            return Ok(format!("{action}. Fedora {} / {selected} ({project}). No packages changed.\n", release.target));
        }
        let value = output::result(report.to_string().as_bytes(), as_json)?;
        if as_json { Ok(value) } else { Ok(format!("{}\n{value}", if !changes { "Uke repositories are current" }
            else if dry { "Repository selection" } else if repair { "Uke repositories repaired" } else { "Update channel changed" })) }
    };
    run().map_err(|error| (error, 1))
}

pub(super) struct CriticalSignals(libc::sigset_t);
impl CriticalSignals {
    pub(super) fn block() -> Result<Self, String> {
        unsafe {
            let mut set = std::mem::zeroed();
            let mut previous = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] { libc::sigaddset(&mut set, signal); }
            require(libc::sigprocmask(libc::SIG_BLOCK, &set, &mut previous) == 0, "Cannot protect repository publication from terminal loss")?;
            Ok(Self(previous))
        }
    }
}
impl Drop for CriticalSignals {
    fn drop(&mut self) { unsafe { libc::sigprocmask(libc::SIG_SETMASK, &self.0, std::ptr::null_mut()); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fedora_release(os: &str, dnf: &str) -> Result<FedoraRelease, String> {
        super::fedora_release(os, dnf, || Err("No RPM evidence".into()))
    }

    #[test]
    fn minimal_and_branded_rawhide_require_consistent_release_evidence() {
        let provider = "fedora-release-common\t46\tFedora Project\nsystem-release(releasever)\trawhide\n";
        let probe = |identity: &str, report: &str| super::fedora_release(identity, "releasever=rawhide", || Ok(report.into()));
        for os in ["ID=fedora\nVERSION_ID=rawhide", "ID=fedora\nRELEASE_TYPE=development",
            "ID=fedora\nVERSION_ID=46\nRELEASE_TYPE=development\nVERSION=Server",
            "ID=fedora\nVERSION_ID=46\nREDHAT_SUPPORT_PRODUCT_VERSION=rawhide"] {
            assert_eq!(probe(os, provider).unwrap().dist, ".fc46");
            assert!(probe(os, &provider.repeat(2)).is_err());
            assert!(probe(os, &provider.replace("rawhide", "46")).is_err());
            assert!(probe(os, &provider.replace("Fedora Project", "other")).is_err());
        }
        for os in ["ID=fedora\nVERSION_ID=45\nRELEASE_TYPE=development", "ID=fedora\nVERSION_ID=rawhide\nRELEASE_TYPE=stable",
            "ID=fedora\nVERSION_ID=46\nRELEASE_TYPE=development\nREDHAT_SUPPORT_PRODUCT_VERSION=45",
            "ID=fedora\nVERSION_ID=\nRELEASE_TYPE=development", "ID=other\nVERSION_ID=rawhide"] {
            assert!(probe(os, provider).is_err());
        }
        let minimal = "ID=fedora\nVERSION_ID=47\nRELEASE_TYPE=development\nREDHAT_SUPPORT_PRODUCT_VERSION=rawhide";
        assert_eq!(fedora_release(minimal, "releasever=rawhide").unwrap().dist, ".fc47");
        for v in ["44", "45"] {
            let release = fedora_release(&format!("ID=fedora\nVERSION_ID={v}"), &format!("releasever={v}")).unwrap();
            assert_eq!(release.target, v);
            assert_eq!(release.dist, format!(".fc{v}"));
            assert!(plan(&[], "dev", v).is_err());
        }
    }

    #[test]
    fn vendor_identity_is_used_only_when_system_identity_is_missing() {
        let dir = std::env::temp_dir().join(format!("uke-os-release-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let system = dir.join("system");
        let vendor = dir.join("vendor");
        fs::write(&vendor, "ID=fedora").unwrap();
        assert_eq!(read_identity(&system, &vendor).unwrap(), "ID=fedora");
        fs::write(&system, "ID=other").unwrap();
        assert_eq!(read_identity(&system, &vendor).unwrap(), "ID=other");
        fs::write(&system, [0xff]).unwrap();
        assert!(read_identity(&system, &vendor).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn spin_identity_requires_matching_rawhide_metadata() {
        let mobile = "ID=fedora\nVERSION_ID=46\nVERSION=\"46 (KDE Plasma Mobile Prerelease)\"\nRELEASE_TYPE=development\nREDHAT_BUGZILLA_PRODUCT_VERSION=rawhide\n";
        let dnf = "releasever = rawhide\nreleasever_major = \n";
        for os in [mobile.to_owned(), mobile.replace("KDE Plasma Mobile", "KDE Plasma Desktop Edition"),
            mobile.replace("KDE Plasma Mobile", "Workstation Edition")] {
            let release = fedora_release(&os, dnf).unwrap();
            assert_eq!(release.target, "rawhide");
            assert_eq!(release.dist, ".fc46");
        }
        for os in [mobile.replace("fedora", "other"), mobile.replace("development", "stable"),
            mobile.replace("=rawhide", "=46"), mobile.replace("ID=46", "ID=46beta"),
            format!("{mobile}VERSION_ID=45\n"), "ID=fedora\nVERSION_ID=46\nVERSION=\"46 (Beta)\"".into()] {
            assert!(fedora_release(&os, dnf).is_err());
        }
        for vars in ["", "releasever=45", "releasever=46", "releasever=rawhide\nreleasever=46"] {
            assert!(fedora_release(mobile, vars).is_err());
        }
        assert_eq!(fedora_release("ID=fedora\nVERSION_ID=45", "releasever=45").unwrap().target, "45");
        assert!(fedora_release("ID=fedora\nVERSION_ID=45", "releasever=44").is_err());
        assert!(fedora_release("ID=fedora\nVERSION_ID=rawhide", dnf).is_err());
        assert_eq!(fedora_release("ID=fedora\nVERSION_ID=rawhide", "releasever=46").unwrap().dist, ".fc46");
    }

    #[test]
    fn persisted_policy_requires_the_requested_release_and_key() {
        let plan = plan(&[], "dev", "rawhide").unwrap();
        let config = format!("======== \"{REPOSITORY_PREFIX}uke-linux\" repository configuration: ========\nenabled = 0\n\
            ======== \"{REPOSITORY_PREFIX}uke-linux-dev\" repository configuration: ========\nenabled = 1\n\
            baseurl = {DOWNLOAD_ROOT}uke-linux-dev/fedora-rawhide-aarch64/\n\
            gpgkey = {DOWNLOAD_ROOT}uke-linux-dev/pubkey.gpg\npkg_gpgcheck = 1\nsslverify = 1\n");
        let validate = |text: &str| verify_config(&plan, "dev", "uke-linux-dev", text);
        validate(&config).unwrap();
        for broken in [config.replace("fedora-rawhide", "fedora-45"), config.replace("pubkey.gpg", "other.gpg"),
            config.replace("sslverify = 1", "sslverify = 0"), config.replace("pkg_gpgcheck = 1", "pkg_gpgcheck = 0"),
            config.replace("enabled = 0", "enabled = 1"), format!("{config}mirrorlist = https://example.invalid/")] {
            assert!(validate(&broken).is_err());
        }
    }

    #[test]
    fn repair_rejects_unsafe_and_ambiguous_cli_requests_before_accessing_system_state() {
        for flags in [vec!["--yes", "--yes"], vec!["--check", "--dry-run"], vec!["dev"], vec!["--force"]] {
            let flags: Vec<_> = flags.into_iter().map(OsString::from).collect();
            assert_eq!(configure(None, &flags, false).unwrap_err().1, 2);
        }
        assert_eq!(configure(None, &[], true).unwrap_err().1, 2);
    }

    #[test]
    fn repository_only_selection_preserves_local_exclusions_and_normal_copr_policy() {
        let rawhide = "ID=fedora\nVERSION_ID=46\nVERSION=\"46 (Rawhide Prerelease)\"\n";
        assert_eq!(fedora_release(rawhide, "releasever=46").unwrap().target, "rawhide");
        let repo = Repository { id: "uke-selected", enabled: true, baseurl: "",
            excludes: "", gpgcheck: true, sslverify: true, key: "", redirected: false };
        assert!(plan(&[], "test", "rawhide").is_err());
        let options = plan(&[repo], "stable", "rawhide").unwrap();
        assert!(options.overrides.contains("[uke-selected]\nenabled=0"));
        assert!(!options.definitions.contains("uke-linux-test"));
        assert!(options.overrides.contains("fedora-rawhide-$basearch/"));
        assert!(options.overrides.contains(PRERELEASE[0]));
        assert_eq!(options.overrides.matches("enabled=1").count(), 1);
        let repo = Repository { id: "copr:copr.fedorainfracloud.org:mcc45tr:uke-linux-dev", enabled: true,
            baseurl: "", excludes: "local-package,senemos-uke-linux-kernel-*-*rc[0-9]*.*", gpgcheck: true, sslverify: true, key: "", redirected: false };
        let options = plan(&[repo], "dev", "rawhide").unwrap();
        assert!(options.overrides.contains("local-package"));
        assert!(!options.overrides.contains(PRERELEASE[0]));
        assert!(plan(&[], "dev", "45").is_err());
    }
}
