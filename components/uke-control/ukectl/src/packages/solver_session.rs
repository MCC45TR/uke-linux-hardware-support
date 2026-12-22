// SPDX-License-Identifier: MIT

use super::{progress::Progress, repositories, solver_policy::{self, Package, Plan}, stored_transaction::{self, Change},
    CHANNELS, DOWNLOAD_ROOT, REPOSITORY_PREFIX};
use crate::process;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CString, OsString};
use std::fs::{self, DirBuilder};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const DNF: &str = "/usr/bin/dnf5";
const QUERY: &str = "%{name}\x1f%{epoch}\x1f%{version}\x1f%{release}\x1f%{arch}\x1f%{repoid}\x1f%{from_repo}\x1f%{vendor}\x1f%{source_name}\x1f%{provides}\x1f%{obsoletes}\x1f%{downloadsize}\x1f%{installsize}\x1f%{requires}\x1e";
const KEYS: [&str; CHANNELS.len()] = ["30DFB81A724CE0762F9DF77F844A293E5068FAFE",
    "67F63EFD4602A9FC1D506C9F323C18871901F98C"];

fn check(condition: bool, detail: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(detail.into()) }
}

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C").stdin(Stdio::null());
    command
}

fn read(command: &mut Command, timeout: Duration, size: usize) -> Result<String, String> {
    let (status, bytes) = process::capture(command, timeout, size).map_err(|_| "Cannot complete Fedora package metadata check")?;
    let output = String::from_utf8(bytes).map_err(|_| "Invalid Fedora package manager output")?;
    if !status.success() { return Err(format!("Fedora package manager failed:\n{}", output.trim())); }
    Ok(output)
}

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(state_dir: &Path) -> Result<Self, String> {
        let mut random = [0u8; 12];
        fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut random))
            .map_err(|_| "Cannot allocate private package directory")?;
        let name = random.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().concat();
        let directory = state_dir.join(format!(".package-plan-{name}"));
        DirBuilder::new().mode(0o700).create(&directory).map_err(|_| "Cannot create private package directory")?;
        Ok(Self(directory))
    }

    pub(super) fn path(&self) -> &Path { &self.0 }
}

impl Drop for Scratch { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

pub(super) struct Session {
    common: Vec<OsString>,
    switches: Vec<OsString>,
    enabled: BTreeSet<String>,
    pub repository: String,
    pub dist: String,
    pub key: PathBuf,
    pub fingerprint: &'static str,
    pub cache: PathBuf,
}

fn filesystem(path: &Path) -> Result<(u64, u64, u64), String> {
    let existing = path.ancestors().find(|entry| entry.exists()).ok_or("Cannot identify package storage filesystem")?;
    let id = fs::metadata(existing).map_err(|_| "Cannot inspect package storage filesystem")?.dev();
    let name = CString::new(existing.as_os_str().as_bytes()).map_err(|_| "Invalid package storage path")?;
    let mut information = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    check(unsafe { libc::statvfs(name.as_ptr(), information.as_mut_ptr()) } == 0, "Cannot inspect package storage capacity")?;
    let information = unsafe { information.assume_init() };
    let available = information.f_bavail.checked_mul(information.f_frsize).ok_or("Invalid package storage capacity")?;
    Ok((id, available, information.f_favail))
}

pub(super) fn space(path: &Path) -> serde_json::Value {
    match filesystem(path) {
        Ok((id, bytes, inodes)) => serde_json::json!({"path": path, "filesystem_device": format!("{}:{}", libc::major(id), libc::minor(id)),
            "available_bytes": bytes, "available_inodes": inodes}),
        Err(_) => serde_json::json!({"path": path, "available_bytes": null}),
    }
}

fn upper_size(text: &str) -> Result<u64, String> {
    let (amount, unit) = text.trim().split_once(' ').ok_or("Unknown DNF storage estimate")?;
    let amount = amount.parse::<f64>().map_err(|_| "Invalid DNF storage estimate")?;
    let shift = match unit { "B" => 0, "KiB" => 10, "MiB" => 20, "GiB" => 30, "TiB" => 40, _ => return Err("Unknown DNF storage unit".into()) };
    let bytes = (amount + if shift == 0 { 0.0 } else { 1.0 }) * ((1u64 << shift) as f64);
    check(amount.is_finite() && amount >= 0.0 && bytes < u64::MAX as f64, "Invalid DNF storage estimate")?;
    Ok(bytes.ceil() as u64)
}

fn admit_storage(text: &str, scratch: &Path, cache: &Path) -> Result<u64, String> {
    let total = text.lines().find_map(|line| line.trim().strip_prefix("Total size of inbound packages is "))
        .and_then(|line| line.split_once(". Need to download ")).map(|(total, _)| total)
        .ok_or("DNF did not provide a transaction download bound")?;
    let installed = text.lines().find_map(|line| line.split_once("(install ")).and_then(|(_, sizes)| sizes.split_once(", remove "))
        .map(|(installed, _)| installed).ok_or("DNF did not provide an inbound RPM payload bound")?;
    let mut volumes: BTreeMap<u64, (u64, u64, u64)> = BTreeMap::new();
    let download = upper_size(total)?;
    let payload = upper_size(installed)?;
    for (path, growth) in [(scratch, download), (cache, download), (Path::new("/"), payload)] {
        let (device, bytes, inodes) = filesystem(path)?;
        let entry = volumes.entry(device).or_insert((bytes, inodes, 0));
        entry.2 = entry.2.checked_add(growth).ok_or("Package storage estimate overflow")?;
    }
    // Keep the same minimum recovery reserve used for guarded Uke maintenance.
    for (available, inodes, growth) in volumes.into_values() {
        check(available.checked_sub(growth).is_some_and(|left| left >= 512 << 20) && inodes > 4096,
            "Package download or RPM payload could exhaust the recovery reserve. Check df -h and df -i for / and /var")?;
    }
    Ok(download)
}

// Only DNF queries, the solver preview and --store are eligible. No key import,
// journal update, repository publication or RPM replay belongs in this closure.
fn recoverable_download(error: &str) -> bool {
    let Some(detail) = error.strip_prefix("Fedora package manager failed:\n")
        .or_else(|| error.strip_prefix("DNF could not prepare the reviewed transaction:\n"))
        else { return false };
    let text = detail.to_ascii_lowercase();
    if ["gpg", "signature", "certificate", "checksum", "digest", "unauthorized", "forbidden",
        "status code: 401", "status code: 403", "permission denied", "no space left", "read-only file system", "disk quota",
        "conflicting requests", "nothing provides", "curl error (60)", "ssl error"]
        .iter().any(|marker| text.contains(marker)) { return false; }
    text.contains("cache-only enabled but no cache for repository")
        || [6, 7, 18, 28, 52, 55, 56, 92].iter().any(|code| text.contains(&format!("curl error ({code})")))
        || ["status code: 404", "status code: 502", "status code: 503", "status code: 504"].iter().any(|code| text.contains(code))
        || (text.contains("failed to download packages") && text.contains("librepo error: cannot download ")
            && text.contains(".rpm: all mirrors were tried"))
}

pub(super) fn prepare_with_recovery<T>(mut prepare: impl FnMut(bool) -> Result<T, String>) -> Result<(T, bool), String> {
    match prepare(false) {
        Err(error) if recoverable_download(&error) => {
            std::thread::sleep(Duration::from_millis(500));
            prepare(true).map(|plan| (plan, true)).map_err(|last| {
                let hint = if recoverable_download(&last) { " Check network and repository availability." } else { "" };
                format!("Package preparation failed after one fresh-cache retry.{hint} No RPM transaction started.\n{last}")
            })
        }
        result => result.map(|plan| (plan, false)),
    }
}

fn signature_line(line: &str) -> bool {
    line.split_ascii_whitespace().any(|word| word.trim_end_matches(',').eq_ignore_ascii_case("signature"))
}

impl Session {
    pub(super) fn open(main: &str, config: &str, release: super::repository_selection::FedoraRelease, channel: &str, scratch: &Scratch) -> Result<Self, String> {
        let get = |name| main.lines().filter_map(|line| line.split_once('=')).find_map(|(key, value)| (key.trim() == name).then(|| value.trim()));
        let cache = PathBuf::from(get("cachedir").ok_or("DNF cache directory unavailable")?);
        check(cache.is_absolute(), "Invalid DNF cache directory")?;
        let super::repository_selection::FedoraRelease { target: release, dist } = release;
        let index = CHANNELS.iter().position(|(name, _)| *name == channel).ok_or("Unknown COPR signing identity")?;
        let project = CHANNELS[index].1;
        let repository = format!("{REPOSITORY_PREFIX}{project}");
        let root = format!("{DOWNLOAD_ROOT}{project}/");
        let url = format!("{root}fedora-{release}-$basearch/");
        let mut common = Vec::new();
        let mut switches = Vec::new();
        let mut all = BTreeSet::new();
        let mut enabled = BTreeSet::new();
        for section in config.split("======== \"").skip(1) {
            let (id, options) = section.split_once("\" repository configuration: ========\n").ok_or("Invalid DNF repository configuration")?;
            check(!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte)), "Invalid DNF repository identifier")?;
            check(all.insert(id), "Duplicate effective DNF repository")?;
            if options.lines().any(|line| line == "enabled = 1") { enabled.insert(id.to_owned()); }
        }
        let repos = repositories(config)?;
        for repo in &repos {
            enabled.remove(repo.id);
            if repo.id != repository { switches.push(format!("--disable-repo={}", repo.id).into()); }
        }
        enabled.insert(repository.clone());
        if all.contains(repository.as_str()) { switches.push(format!("--enable-repo={repository}").into()); }
        else { common.push(format!("--repofrompath={repository},{url}").into()); }
        let key = scratch.path().join("selected-key.gpg");
        let key_url = format!("{root}pubkey.gpg");
        read(command("/usr/bin/curl").args(["-qfsSL", "--proto", "=https", "--max-time", "20",
            "--retry", "1", "--retry-delay", "1", "--retry-max-time", "22", "--retry-connrefused", "--max-filesize", "65536", "-o"])
            .arg(&key).arg(key_url), Duration::from_secs(48), 32_768)?;
        let home = scratch.path().join("keyring");
        DirBuilder::new().mode(0o700).create(&home).map_err(|_| "Cannot create private signing-key inspection directory")?;
        let identities = read(command("/usr/bin/gpg").args(["--no-options", "--batch", "--homedir"]).arg(home)
            .args(["--with-colons", "--show-keys", "--fingerprint"]).arg(&key), Duration::from_secs(10), 128 << 10)?;
        let fingerprint = KEYS[index];
        let mut fingerprints = identities.lines().filter(|line| line.starts_with("fpr:")).filter_map(|line| line.split(':').nth(9));
        check(identities.lines().filter(|line| line.starts_with("pub:")).count() == 1
            && fingerprints.next() == Some(fingerprint), "COPR key changed; review its fingerprint before importing")?;
        for (option, value) in [("baseurl", url.as_str()), ("metalink", ""), ("mirrorlist", ""), ("priority", "1"),
            ("sslverify", "1"), ("skip_if_unavailable", "0"), ("metadata_expire", "0"), ("pkg_gpgcheck", "1")] {
            common.push(format!("--setopt={repository}.{option}={value}").into());
        }
        common.push(format!("--setopt={repository}.gpgkey=file://{}", key.display()).into());
        let excludes = super::repository_selection::exclusions(&repos, channel, &repository)?;
        common.push(format!("--setopt={repository}.excludepkgs=,{}", excludes.join(",")).into());
        for value in ["--setopt=*.pkg_gpgcheck=1", "--setopt=best=1", "--setopt=skip_unavailable=0",
            "--setopt=installonly_limit=0", "--setopt=protect_running_kernel=1", "--setopt=clean_requirements_on_remove=0",
            "--setopt=localpkg_gpgcheck=1", "--skip-file-locks"] { common.push(value.into()); }
        common.push(format!("--setopt=installonlypkgs={}", solver_policy::KERNEL).into());
        Ok(Self { common, switches, enabled, repository, dist, key, fingerprint, cache })
    }

    fn dnf(&self, only: Option<&str>) -> Command {
        let mut command = command(DNF);
        command.args(&self.common);
        // DNF5 rejects --repo combined with either explicit enable/disable switch.
        if let Some(ids) = only { command.arg(format!("--repo={ids}")); }
        else { command.args(&self.switches); }
        command
    }

    pub(super) fn installed(&self) -> Result<String, String> {
        read(self.dnf(None).args(["-q", "repoquery", "--installed", "--queryformat", QUERY]), Duration::from_secs(60), 48 << 20)
    }

    // DNF5 uses system_cachedir for root. Start with an empty private cache
    // for all queries and keep it through --store so the preview stays pinned.
    pub(super) fn use_private_cache(&mut self, attempt: &Scratch) -> Result<(), String> {
        let (_, bytes, inodes) = filesystem(attempt.path())?;
        check(bytes >= 1536 << 20 && inodes > 8192,
            "Insufficient room to refresh metadata safely. Check free space and inodes under /var/lib/uke-control")?;
        self.cache = attempt.path().join("cache");
        DirBuilder::new().mode(0o700).create(&self.cache).map_err(|_| "Cannot create private DNF cache")?;
        for option in ["cachedir", "system_cachedir"] {
            self.common.push(format!("--setopt={option}={}", self.cache.display()).into());
        }
        Ok(())
    }

    pub(super) fn available(&self) -> Result<String, String> {
        let query = |ids: &str, official: bool| {
            let mut command = self.dnf(Some(ids));
            command.args(["-q", "repoquery", "--available", "--queryformat", QUERY]);
            if official { command.args(solver_policy::fedora_replacement_names()); }
            read(&mut command, Duration::from_secs(180), if official { 32 << 20 } else { 64 << 20 })
        };
        let mut result = query(&self.repository, false)?;
        let official: Vec<_> = self.enabled.iter().filter(|id| matches!(id.as_str(), "fedora" | "updates" | "rawhide")).cloned().collect();
        if !official.is_empty() { result.push_str(&query(&official.join(","), true)?); }
        Ok(result)
    }

    fn exact_jobs(&self, installed: &[Package<'_>], proposal: &Plan<'_>, update: bool) -> Vec<OsString> {
        let mut jobs = vec![OsString::from("--type=package")];
        if update { jobs.extend(["--action=upgrade".into(), "*".into()]); }
        for old in &proposal.returns { jobs.extend(["--action=remove".into(), old.into()]); }
        for target in proposal.targets.values() {
            let nevra = target.nevra();
            let same = installed.iter().find(|old| old.nevra() == nevra);
            if same.is_some_and(|old| old.protected() || old.from_repo == target.repository) { continue; }
            let action = if same.is_some() { "reinstall" }
            else if solver_policy::kernel(target.name) { "install" }
            else if let Some(old) = installed.iter().find(|old| old.key() == target.key()) {
                if target.version_order(old) == Ordering::Less { "downgrade" } else { "upgrade" }
            } else { "install" };
            jobs.extend([format!("--action={action}").into(), format!("--from-repo={}", target.repository).into(),
                format!("--from-vendor={}", target.vendor.replace(' ', "\\ ")).into(), nevra.into()]);
        }
        jobs
    }

    pub(super) fn store<'a>(&self, path: &Path, installed: &[Package<'a>], available: &[Package<'a>], proposal: &Plan<'a>,
        update: bool, synchronize: bool, ui: Progress) -> Result<Vec<Change>, String> {
        let jobs = self.exact_jobs(installed, proposal, update);
        if jobs.len() == 1 { return Ok(Vec::new()); }
        let mut blocked: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for package in available {
            if proposal.exclude(package, &self.repository) { blocked.entry(package.repository).or_default().insert(package.nevra()); }
        }
        for id in &self.enabled {
            let repo = blocked.entry(id).or_default();
            for (name, arch) in &proposal.scope {
                if proposal.targets.get(&(*name, *arch)).map_or(self.repository.as_str(), |target| target.repository) != id {
                    repo.insert(format!("{name}.{arch}"));
                }
            }
            for name in ["uke-local-touch-data", "uke-video-firmware-local"] { repo.insert(name.into()); }
            if id != &self.repository { repo.insert("senemos-uke-linux-kernel-*".into()); }
        }
        let mut exclusions = Vec::new();
        for (repo, packages) in blocked {
            // Append exclusions and preserve administrator policy. Each CLI argument has a bounded size.
            for small in packages.into_iter().collect::<Vec<_>>().chunks(256) {
                exclusions.push(format!("--setopt={repo}.excludepkgs={}", small.join(",")));
            }
        }
        let options = if synchronize { "--allow-downgrade" } else { "--no-allow-downgrade" };
        let mut preview = self.dnf(None);
        preview.args(&exclusions).args(["--assumeno", "do", options]).args(&jobs);
        let (status, text) = ui.busy("Resolving dependencies", || {
            process::capture(&mut preview, Duration::from_secs(180), 8 << 20)
                .map_err(|_| "Cannot budget reviewed DNF package changes".to_owned())
        })?;
        let text = String::from_utf8(text).map_err(|_| "Invalid DNF preview")?;
        let all_resident = || proposal.renames.is_empty() && proposal.targets.values().all(|target| {
            installed.iter().any(|old| old.nevra() == target.nevra() && (old.protected() || old.from_repo == target.repository))
        });
        if status.success() && text.lines().any(|line| line.trim() == "Nothing to do.") {
            return if all_resident() { Ok(Vec::new()) } else { Err("Solver omitted a required package change".into()) };
        }
        if status.code() != Some(1) || !text.lines().any(|line| line.trim() == "Operation aborted by the user.") {
            return Err(format!("DNF could not prepare the reviewed transaction:\n{}", text.trim()));
        }
        let bound = admit_storage(&text, path, &self.cache)?;
        let mut command = self.dnf(None);
        command.args(exclusions).args(["--setopt=cacheonly=metadata", "-y", "do", options]).args(jobs).arg(format!("--store={}", path.display()));
        let output = ui.download(path, bound, || read(&mut command, Duration::from_secs(900), 8 << 20))?;
        if let Ok(metadata) = fs::symlink_metadata(path.join("transaction.json")) {
            check(metadata.is_file(), "Untrusted DNF replay output")?;
            return stored_transaction::validate(path, proposal, installed, &self.repository, synchronize, ui);
        }
        if output.lines().any(|line| line.trim() == "Nothing to do.") {
            return if all_resident() { Ok(Vec::new()) } else { Err("Solver omitted a required package change".into()) };
        }
        Err("DNF produced no reviewed RPM transaction".into())
    }

    pub(super) fn signatures(&self, scratch: &Scratch, changes: &[Change], ui: Progress) -> Result<(), String> {
        let db = scratch.path().join("verify-rpmdb");
        DirBuilder::new().mode(0o700).create(&db).map_err(|_| "Cannot prepare private RPM signature verification")?;
        read(command("/usr/bin/rpmkeys").arg("--dbpath").arg(&db).arg("--import").arg(&self.key), Duration::from_secs(15), 128 << 10)?;
        let mut counter = ui.counter("Checking signatures", changes.iter().filter(|change| change.rpm.is_some()).count());
        for change in changes {
            let Some(path) = &change.rpm else { continue };
            let mut keys = command("/usr/bin/rpmkeys");
            if change.repository == self.repository { keys.arg("--dbpath").arg(&db); }
            let result = read(keys.args(["--checksig", "-v"]).arg(path), Duration::from_secs(180), 128 << 10)?;
            if change.repository == self.repository {
                let identity = self.fingerprint.to_ascii_lowercase() + ": OK";
                check(result.lines().any(|line| signature_line(line) && line.ends_with(&identity)),
                    "RPM signature differs from the selected COPR signing identity")?;
            } else {
                check(result.lines().any(|line| signature_line(line) && line.ends_with(": OK")), "Missing verified repository RPM signature")?;
            }
            counter.advance();
        }
        Ok(())
    }

    pub(super) fn import_key(&self, changes: &[Change]) -> Result<(), String> {
        if changes.iter().any(|change| change.repository == self.repository && change.rpm.is_some()) {
            read(command("/usr/bin/rpmkeys").arg("--import").arg(&self.key), Duration::from_secs(15), 128 << 10)?;
        }
        Ok(())
    }

    pub(super) fn replay(&self, path: &Path, as_json: bool, description: &str) -> Result<(), String> {
        let mut command = command(DNF);
        command.args(["--skip-file-locks", "--disable-repo=*", "--setopt=localpkg_gpgcheck=1", "--setopt=*.pkg_gpgcheck=1",
            "--setopt=installonly_limit=0", "--setopt=protect_running_kernel=1", "--setopt=clean_requirements_on_remove=0",
            "--assumeyes"]).arg(format!("--setopt=installonlypkgs={}", solver_policy::KERNEL))
            .arg(format!("--comment={description}")).arg("replay").arg(path);
        if as_json {
            use std::os::fd::AsFd;
            command.stdout(Stdio::from(std::io::stderr().as_fd().try_clone_to_owned().map_err(|_| "Cannot redirect package manager output")?));
        }
        if !command.status().is_ok_and(|status| status.success()) {
            return Err("RPM transaction incomplete. Automatic replay is blocked. Inspect DNF history and the private operation record".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_is_limited_to_one_retry_for_transient_metadata_errors() {
        for reason in ["Curl error (28): timeout", "Curl error (18): partial transfer", "Status code: 404",
            "Cache-only enabled but no cache for repository uke-selected",
            "Failed to download packages\n Librepo error: Cannot download x.rpm: All mirrors were tried"] {
            let mut calls = Vec::new();
            let response = prepare_with_recovery(|fresh| {
                calls.push(fresh);
                if fresh { Ok("ok") } else { Err(format!("Fedora package manager failed:\n{reason}")) }
            });
            assert_eq!(response.unwrap(), ("ok", true));
            assert_eq!(calls, [false, true]);
        }
        let mut attempts = 0;
        let failure = prepare_with_recovery::<()>(|_| {
            attempts += 1;
            Err("DNF could not prepare the reviewed transaction:\nCurl error (7)".into())
        });
        assert!(failure.unwrap_err().contains("one fresh-cache retry"));
        assert_eq!(attempts, 2);
    }

    #[test]
    fn never_retry_trust_storage_policy_or_replay_errors() {
        assert_eq!(prepare_with_recovery(|fresh| Ok(fresh)).unwrap(), (false, false));
        assert!(!recoverable_download("RPM replay failed: Curl error (7)"));
        for reason in ["GPG signature failed", "Curl error (60)", "certificate error", "conflicting requests",
            "checksum mismatch", "Status code: 403", "No space left on device", "permission denied"] {
            let error = format!("Fedora package manager failed:\nCurl error (6)\n{reason}");
            assert_eq!(prepare_with_recovery::<()>(|fresh| { assert!(!fresh); Err(error.clone()) }), Err(error));
        }
    }

    #[test]
    fn dnf5_queries_and_transactions_use_exclusive_repository_options() {
        let session = Session {
            common: vec!["--setopt=*.pkg_gpgcheck=1".into()],
            switches: vec!["--disable-repo=uke-selected".into(), "--enable-repo=uke-linux-dev".into()],
            enabled: BTreeSet::new(), repository: "uke-linux-dev".into(), dist: ".fc46".into(),
            key: PathBuf::new(), fingerprint: KEYS[1], cache: PathBuf::new(),
        };
        for ids in ["uke-linux-dev", "fedora,updates", "rawhide"] {
            let query = session.dnf(Some(ids));
            assert_eq!(query.get_args().collect::<Vec<_>>(), ["--setopt=*.pkg_gpgcheck=1", &format!("--repo={ids}")]);
        }
        assert_eq!(session.dnf(None).get_args().collect::<Vec<_>>(),
            ["--setopt=*.pkg_gpgcheck=1", "--disable-repo=uke-selected", "--enable-repo=uke-linux-dev"]);
    }

    #[test]
    fn rpmkeys_recognizes_signature_records_but_not_digests() {
        assert!(signature_line("Header OpenPGP V4 RSA/SHA256 signature, key fingerprint: abc: OK"));
        assert!(signature_line("Header V4 RSA/SHA256 Signature, key ID abc: OK"));
        assert!(!signature_line("Payload SHA256 digest: OK"));
        assert!(!signature_line("Unsigned package: OK"));
    }
}
