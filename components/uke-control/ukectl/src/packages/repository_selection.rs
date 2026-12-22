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

fn fedora_release(input: &str, variables: &str) -> Result<FedoraRelease, String> {
    // VERSION is a display label. Fedora spins can replace "Rawhide" with
    // the edition name while retaining the same release and RPM identity.
    let keys = ["ID", "VERSION_ID", "VERSION", "RELEASE_TYPE", "REDHAT_BUGZILLA_PRODUCT_VERSION"];
    let mut fields = [None; 5];
    for (key, value) in input.lines().filter_map(|line| line.split_once('=')) {
        if let Some(index) = keys.iter().position(|&name| name == key) {
            let value = value.strip_prefix('"').and_then(|value| value.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|value| value.strip_suffix('\''))).unwrap_or(value);
            require(fields[index].replace(value).is_none(), "Duplicate Fedora release field in /etc/os-release")?;
        }
    }
    let [id, version, name, kind, product] = fields.map(Option::unwrap_or_default);
    require(id == "fedora", "Uke updates require Fedora")?;
    let mut versions = variables.lines().filter_map(|line| line.split_once('='))
        .filter_map(|(key, value)| (key.trim() == "releasever").then(|| value.trim()));
    let detected = versions.next().ok_or("Cannot resolve Fedora releasever")?;
    require(versions.next().is_none(), "Ambiguous DNF releasever")?;
    let digits = |v: &str| !v.is_empty() && v.len() <= 10 && v.bytes().all(|byte| byte.is_ascii_digit());
    let rawhide_label = name == "Rawhide" || name == format!("{version} (Rawhide)")
        || name == format!("{version} (Rawhide Prerelease)");
    let rawhide_spin = kind == "development" && product == "rawhide" && detected == "rawhide";
    let target = match version {
        "rawhide" => "rawhide",
        v if digits(v) && (rawhide_label || rawhide_spin) => "rawhide",
        "44" => "44",
        "45" => "45",
        _ => return Err("Unsupported Fedora identity. Check /etc/os-release and dnf5 --dump-variables before updating".into()),
    };
    let number = if detected == "rawhide" && target == "rawhide" { version } else { detected };
    require(digits(number), "Cannot resolve the Fedora RPM dist tag")?;
    require(version == "rawhide" || number == version, "Installed Fedora release disagrees with DNF releasever")?;
    Ok(FedoraRelease { target, dist: format!(".fc{number}") })
}

pub(super) fn installed_release() -> Result<FedoraRelease, String> {
    let os = state::read_bounded(Path::new("/etc/os-release"), (1 << 20) + 1).map_err(|_| "Cannot read Fedora release")?;
    require(os.len() <= 1 << 20, "Oversized Fedora release configuration")?;
    let input = std::str::from_utf8(&os).map_err(|_| "Invalid Fedora release configuration")?;
    fedora_release(input, &dnf_configuration("--dump-variables")?)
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
    require(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &lock) } == 0,
        "Another package manager holds the system repository lock")?;
    Ok(file)
}

pub(super) struct Plan { pub ids: BTreeSet<String>, pub definitions: String, pub overrides: String }

pub(super) fn plan(existing: &[Repository<'_>], selected: &str, release: &str) -> Result<Plan, String> {
    require(CHANNELS.iter().any(|(name, _)| *name == selected), "Unknown channel")?;
    require(selected != "dev" || release == "rawhide", "The Dev channel is available only on Fedora Rawhide")?;
    let mut plan = Plan { ids: BTreeSet::new(), definitions: String::new(), overrides: String::new() };
    for (channel, project) in CHANNELS {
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
        for exclude in entries(saved.map_or("", |repo| repo.excludes)).filter(|expression| !PRERELEASE.contains(expression)) {
            require(!exclude.bytes().any(|byte| byte.is_ascii_control()), "Invalid DNF package exclusion")?;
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
    let repos = repositories(&config)?;
    let id = format!("{REPOSITORY_PREFIX}{project}");
    for expected in &plan.ids {
        let repo = repos.iter().find(|repo| repo.id == expected).ok_or_else(|| format!("Persisted repository is missing or ambiguous: {expected}"))?;
        require(repo.enabled == (*expected == id), "A repository override conflicts with the selected channel")?;
        if repo.enabled {
            require(repo.gpgcheck && repo.sslverify && repo.channel() == Some(selected), "Repository admission policy changed")?;
        }
    }
    Ok(())
}

pub(super) fn publish(plan: &Plan, selected: &str, project: &str) -> Result<(), String> {
    let definitions = Path::new(DEFINITIONS);
    let overrides = Path::new(OVERRIDES);
    let definitions_dir = trusted_directory(definitions.parent().ok_or("Invalid repository directory")?)?;
    let overrides_dir = trusted_directory(overrides.parent().ok_or("Invalid override directory")?)?;
    let previous = root_read(overrides)?;
    if !plan.definitions.is_empty() {
        let contents = root_read(definitions)?.unwrap_or_default() + &plan.definitions;
        commit(definitions, &definitions_dir, &contents, 0o644)?;
    }
    commit(overrides, &overrides_dir, &plan.overrides, 0o644)?;
    if let Err(error) = verify(plan, selected, project) {
        if let Some(previous) = previous { commit(overrides, &overrides_dir, &previous, 0o644)?; }
        else { fs::remove_file(overrides).and_then(|_| overrides_dir.sync_all()).map_err(|_| "Cannot restore previous repository policy")?; }
        return Err(error);
    }
    Ok(())
}

pub fn select(arguments: &[OsString], as_json: bool) -> Result<String, (String, u8)> {
    let usage = |text: &str| (text.into(), 2);
    let [target, flags @ ..] = arguments else { return Err(usage("Channel selection requires stable or dev")) };
    let (selected, project) = CHANNELS.iter().find(|(channel, _)| target == *channel).copied()
        .ok_or_else(|| usage("Channel selection requires stable or dev"))?;
    let (mut dry, mut yes) = (false, false);
    for flag in flags {
        match flag.to_str() {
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
        let config = dnf_configuration("--dump-main-config")?;
        let _dnf = lock_dnf(&config)?;
        unique_ids(&config)?;
        let definitions = dnf_configuration("--dump-repo-config=*")?;
        let plan = plan(&repositories(&definitions)?, selected, installed_release()?.target)?;
        if !dry {
            if !yes {
                print!("Switch the active Uke software repository? [y/N] ");
                io::stdout().flush().map_err(|_| "Cannot show repository confirmation")?;
                let mut answer = String::new();
                io::stdin().lock().take(8).read_line(&mut answer).map_err(|_| "Cancelled")?;
                require(matches!(answer.as_str(), "y\n" | "Y\n" | "y" | "Y"), "Cancelled")?;
            }
            let _signals = CriticalSignals::block()?;
            publish(&plan, selected, project)?;
        }
        let report = json!({"schema": "org.uke.control.packages.v1", "channel": selected, "copr": project,
            "mode": "repositories", "packages": [], "reboot_requested": false, "preview_only": dry, "operation_completed": !dry});
        let value = output::result(report.to_string().as_bytes(), as_json)?;
        if as_json { Ok(value) } else { Ok(format!("{}\n{value}", if dry { "Repository selection" } else { "Update channel changed" })) }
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
    fn repository_only_selection_preserves_local_exclusions_and_normal_copr_policy() {
        let rawhide = "ID=fedora\nVERSION_ID=46\nVERSION=\"46 (Rawhide Prerelease)\"\n";
        assert_eq!(fedora_release(rawhide, "releasever=46").unwrap().target, "rawhide");
        let repo = Repository { id: "uke-selected", enabled: true, baseurl: "",
            excludes: "", gpgcheck: true, sslverify: true };
        assert!(plan(&[], "test", "rawhide").is_err());
        let options = plan(&[repo], "stable", "rawhide").unwrap();
        assert!(options.overrides.contains("[uke-selected]\nenabled=0"));
        assert!(!options.definitions.contains("uke-linux-test"));
        assert!(options.overrides.contains("fedora-rawhide-$basearch/"));
        assert!(options.overrides.contains(PRERELEASE[0]));
        assert_eq!(options.overrides.matches("enabled=1").count(), 1);
        let repo = Repository { id: "copr:copr.fedorainfracloud.org:mcc45tr:uke-linux-dev", enabled: true,
            baseurl: "", excludes: "local-package,senemos-uke-linux-kernel-*-*rc[0-9]*.*", gpgcheck: true, sslverify: true };
        let options = plan(&[repo], "dev", "rawhide").unwrap();
        assert!(options.overrides.contains("local-package"));
        assert!(!options.overrides.contains(PRERELEASE[0]));
        assert!(plan(&[], "dev", "45").is_err());
    }
}
