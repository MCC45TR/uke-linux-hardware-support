// SPDX-License-Identifier: MIT

use crate::{boot, collection, display, drm, firmware, hardware, login, overview, process, state, usb, wake};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod compare;
mod graphics;

const MIB: usize = collection::MIB;
const DATA_LIMIT: usize = 63 * MIB;
const RETENTION_LIMIT: u64 = 512 * MIB as u64;
const REPORT_DIRECTORY: &str = "/var/lib/uke-control/reports";
const KDE: &str = "journal-kde";
const GRAPHICS: &str = "graphics-stack.json";
const UFS: &str = "ufs-health";
const WAKE: &str = "wake.json";
const PROC_FILES: &[&str] = &["meminfo", "swaps", "vmstat", "interrupts", "softirqs", "uptime",
    "loadavg", "stat", "schedstat", "diskstats", "buddyinfo", "pressure/cpu", "pressure/memory", "pressure/io"];
const THP_FILES: &[&str] = &["enabled", "defrag", "shmem_enabled"];

fn component_names() -> impl Iterator<Item = String> {
    COMMANDS.iter().map(|&(name, _)| name.to_owned())
        .chain([KDE, GRAPHICS, UFS, WAKE].map(str::to_owned))
        .chain(SNAPSHOTS.iter().map(|&(name, _)| name.to_owned()))
        .chain(PROC_FILES.iter().map(|name| format!("proc-{}.log", name.replace('/', "-"))))
        .chain(THP_FILES.iter().map(|name| format!("thp-{name}.log")))
}

fn check_retention(root: &Path) -> Result<(), String> {
    let mut retained = 0;
    let mut count = 0;
    let mut directories = vec![root.to_path_buf()];
    while let Some(directory) = directories.pop() {
        let entries = fs::read_dir(directory).map_err(|_| "Cannot inspect the private report store")?;
        for entry in entries {
            let entry = entry.map_err(|_| "Cannot inspect the private report store")?;
            let kind = entry.file_type().map_err(|_| "Cannot inspect the private report store")?;
            count += 1;
            if count > 8192 || kind.is_symlink() {
                return Err("Report retention requires review before another collection".into());
            }
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                let length = entry.metadata().map_err(|_| "Cannot inspect the private report store")?.len();
                if length > RETENTION_LIMIT - retained {
                    return Err("Report store is full; preserve or archive selected old reports before collecting again".into());
                }
                retained += length;
            }
        }
    }
    if retained > 448 * MIB as u64 {
        return Err("Report store has less than one collection budget remaining; preserve or archive selected old reports".into());
    }
    Ok(())
}

struct Bundle {
    path: PathBuf,
    directory: File,
    deadline: Instant,
    used: usize,
    receipt: String,
    partial: bool,
}

impl Bundle {
    fn allowance(&self, requested: usize) -> Result<usize, String> {
        if self.deadline.saturating_duration_since(Instant::now()).as_secs() == 0 {
            return Ok(0);
        }
        let available = collection::available(&self.directory)?.saturating_sub(collection::DISK_RESERVE);
        Ok(requested.min(DATA_LIMIT - self.used).min(available as usize))
    }

    fn bounded(&mut self, name: &str) {
        let _ = writeln!(self.receipt, "{name} bounded=total_time_bytes_or_free_space");
        self.partial = true;
    }

    fn store(&mut self, name: &str, data: &[u8]) -> Result<bool, String> {
        let allowance = self.allowance(data.len().max(1))?;
        if allowance == 0 || allowance < data.len() {
            self.bounded(name);
            return Ok(false);
        }
        state::atomic_write(&self.path.join(name), data)?;
        self.used += data.len();
        Ok(true)
    }

    fn command(&mut self, name: &str, args: &[&str]) -> Result<(), String> {
        let allowance = self.allowance(4 * MIB)?;
        if allowance == 0 {
            self.bounded(name);
            return Ok(());
        }
        let [program, arguments @ ..] = args else { return Err("No report collector program".into()) };
        let start = Instant::now();
        let time = self.deadline.saturating_duration_since(start).min(Duration::from_secs(25));
        let report = process::bounded_report(Command::new(program).args(arguments), time, allowance);
        let _ = writeln!(self.receipt, "{name} exit={} elapsed_ms={}{}",
            report.status, start.elapsed().as_millis(), if report.truncated { " truncated=true" } else { "" });
        self.partial |= report.status != 0;
        self.store(&format!("{name}.log"), &report.output)?;
        Ok(())
    }

    fn file(&mut self, name: &str, path: &Path) -> Result<(), String> {
        let allowance = self.allowance(MIB)?;
        if allowance == 0 {
            self.bounded(name);
            return Ok(());
        }
        let (data, complete) = match state::read_bounded(path, allowance as u64 + 1) {
            Ok(mut bytes) => {
                let complete = bytes.len() <= allowance;
                if !complete {
                    let _ = writeln!(self.receipt, "{name} truncated=true");
                    self.partial = true;
                    bytes.truncate(allowance);
                }
                (bytes, complete)
            }
            Err(_) => {
                let _ = writeln!(self.receipt, "{name} unavailable=true");
                self.partial = true;
                (b"unavailable\n".to_vec(), false)
            }
        };
        if self.store(name, &data)? && complete {
            let _ = writeln!(self.receipt, "{name} exit=0");
        }
        Ok(())
    }

    fn snapshot(&mut self, name: &str, query: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<(), String> {
        if self.allowance(1)? == 0 {
            self.bounded(name);
            return Ok(());
        }
        match query() {
            Ok(data) => {
                if self.store(name, &data)? { let _ = writeln!(self.receipt, "{name} exit=0"); }
            }
            Err(error) => {
                let body = format!("Collection unavailable: {error}\n");
                self.store(&format!("{name}.error"), body.as_bytes())?;
                self.partial = true;
                let _ = writeln!(self.receipt, "{name} exit=1");
            }
        }
        Ok(())
    }
}

fn encode(value: Value) -> Vec<u8> {
    format!("{value}\n").into_bytes()
}

type Snapshot = fn(&Path) -> Result<Vec<u8>, String>;

const SNAPSHOTS: &[(&str, Snapshot)] = &[
    ("partitions.json", |_| boot::inventory(false)),
    ("device-status.log", |_| overview::device_status().map(encode)),
    ("firmware.json", |root| firmware::snapshot(root).map(encode)),
    ("hardware.json", |root| hardware::snapshot(root).map(encode)),
    ("hardware-variant.json", |root| hardware::variant::snapshot(root).map(encode)),
    ("usb-topology.json", |root| usb::snapshot(root).map(encode)),
    ("display-profiles.json", |root| display::profiles(root).map(encode)),
    ("display-compression.json", |root| display::compression_status(root).map(encode)),
    ("display-kms.json", |_| {
        let mut bytes = 0;
        let cards = drm::usb_kms_snapshot(Path::new("/dev/dri"), |connector| {
            bytes += connector.to_string().len();
            if bytes > MIB { return Err("KMS metadata exceeds 1 MiB".into()); }
            Ok(())
        })?;
        if cards.is_empty() { return Err("No readable MSM DRM card".into()); }
        Ok(encode(json!({"cards":cards})))
    }),
];

pub fn show(path: &Path) -> Result<Value, String> {
    compare::show(path)
}

pub fn compare(before: &Path, after: &Path) -> Result<Value, String> {
    compare::compare(before, after)
}

pub fn collect() -> Result<PathBuf, String> {
    let state_directory = Path::new(state::DIRECTORY);
    let _lock = state::named_lock(state_directory, "report.lock", false)?;
    let reports = Path::new(REPORT_DIRECTORY);
    let store = state::private_directory(reports)?;
    check_retention(reports)?;
    if collection::available(&store)? <= collection::DISK_RESERVE {
        return Err("Insufficient space or inodes for a report and the filesystem reserve".into());
    }
    let started = Instant::now();
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_| "UTC clock unavailable")?.as_secs();
    let path = reports.join(timestamp.to_string());
    DirBuilder::new().mode(0o700).create(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists { "Report already exists; retry in the next second".into() }
        else { format!("Cannot create report directory: {error}") }
    })?;
    let directory = state::private_directory(&path)?;
    let receipt_path = path.join("collection-state.json");
    state::atomic_write(&receipt_path, b"{\"complete\":false,\"partial\":true}\n")?;
    let mut bundle = Bundle { path, directory, deadline: started + Duration::from_secs(300),
        used: 0, receipt: String::new(), partial: false };
    let uid = login::graphical_uid();
    let selection = if uid.is_some() { "unique_active_graphical_session" } else { "unknown_or_ambiguous" };
    state::atomic_write(&bundle.path.join("journal-session.json"), &encode(json!({"uid": uid, "selection": selection})))?;
    if uid.is_none() {
        let _ = writeln!(bundle.receipt, "{KDE} unavailable=unknown_or_ambiguous_graphical_session");
        bundle.partial = true;
    }
    for &(name, args) in COMMANDS {
        bundle.command(name, args)?;
    }
    if let Some(uid) = uid {
        bundle.command(KDE, &["/usr/bin/journalctl", "-b", &format!("_UID={uid}"), "--no-pager", "-n", "30000"])?;
    }
    let graphics_time = bundle.deadline.saturating_duration_since(Instant::now());
    bundle.snapshot(GRAPHICS, || Ok(encode(graphics::snapshot(graphics_time))))?;
    for &name in PROC_FILES {
        bundle.file(&format!("proc-{}.log", name.replace('/', "-")), &Path::new("/proc").join(name))?;
    }
    for &name in THP_FILES {
        bundle.file(&format!("thp-{name}.log"), &Path::new("/sys/kernel/mm/transparent_hugepage").join(name))?;
    }
    let root = Path::new("/");
    for &(name, collect) in SNAPSHOTS {
        bundle.snapshot(name, || collect(root))?;
    }
    bundle.command(UFS, &["/usr/bin/ukectl", "hardware", "ufs-health", "--json"])?;
    bundle.snapshot(WAKE, || wake::status(Path::new("/sys"), None).map(encode))?;
    state::atomic_write(&bundle.path.join("collection.log"), bundle.receipt.as_bytes())?;

    let (status, output) = process::report(Command::new("/usr/bin/uname").arg("-r"), Duration::from_secs(5), 256);
    let release = if status == 0 { String::from_utf8_lossy(&output) } else { "unavailable".into() };
    let release = release.trim_end_matches('\n');
    let content = summary(&collection::utc_now()?, release)?;
    state::atomic_write(&bundle.path.join("github-summary.md"), content.as_bytes())?;
    state::atomic_write(&receipt_path, &encode(json!({
        "complete": true,
        "partial": bundle.partial,
        "data_bytes": bundle.used,
        "collection_started_unix_seconds": timestamp,
        "collection_elapsed_ms": started.elapsed().as_millis(),
        "kernel_release": (release != "unavailable").then_some(release),
    })))?;
    Ok(bundle.path)
}

fn valid_kernel_release(release: &str) -> bool {
    !release.is_empty() && release.len() <= 255 && release.bytes().all(|byte|
        byte.is_ascii_alphanumeric() || b".-+_".contains(&byte))
}

fn summary(date: &str, release: &str) -> Result<String, String> {
    if !valid_kernel_release(release) {
        return Err("Unexpected kernel release; refusing public summary".into());
    }
    Ok(format!("Date: {date}\nDevice family: Uke / SM7675\nApplication: uke-control {}\nKernel: {release}\n\
        A private local diagnostic bundle was collected. Raw logs, addresses, identifiers and partition inventories are not attached.\n\n\
        Observed problem and reproduction steps: to be supplied by the reporter.\n\
        Hardware acceptance is not inferred from collection success.\n", env!("CARGO_PKG_VERSION")))
}

fn repository(value: &str) -> bool {
    value.len() < 128 && value.split_once('/').is_some_and(|(owner, repo)| [owner, repo].iter()
        .all(|segment| !segment.is_empty() && !matches!(*segment, "." | "..")
            && segment.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))))
}

pub fn submit(directory: &OsStr, target: &str) -> Result<Vec<u8>, String> {
    if !repository(target) {
        return Err("Expected OWNER/REPO".into());
    }
    let path = Path::new(directory).canonicalize().map_err(|_| "Only generated report directories are accepted")?;
    if path.parent() != Some(Path::new(REPORT_DIRECTORY)) {
        return Err("Only generated report directories are accepted".into());
    }
    let summary = path.join("github-summary.md");
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&summary).map_err(|_| "Untrusted report summary")?;
    if !file.metadata().is_ok_and(|info| info.is_file() && info.uid() == 0 && info.mode() & 0o022 == 0 && info.len() < 4096) {
        return Err("Untrusted report summary".into());
    }
    let mut checked = Vec::new();
    (&mut file).take(4096).read_to_end(&mut checked).map_err(|_| "Untrusted report summary")?;
    if checked.is_empty() || checked.len() >= 4096 {
        return Err("Untrusted report summary".into());
    }
    if !Path::new("/usr/bin/gh").is_file() {
        return Err("Install the original gh package and authenticate for issue submission; private raw logs remain local".into());
    }
    file.rewind().map_err(|_| "Untrusted report summary")?;
    let descriptor = file.as_raw_fd();
    let mut gh = Command::new("/usr/bin/gh");
    gh.args(["issue", "create", "--repo", target, "--title", "Uke device diagnostic report", "--body-file"])
        .arg(format!("/proc/self/fd/{descriptor}"));
    // Pass only the already checked file and keep the descriptor closed across other execs.
    unsafe {
        gh.pre_exec(move || {
            if libc::fcntl(descriptor, libc::F_SETFD, 0) < 0 { return Err(io::Error::last_os_error()); }
            Ok(())
        });
    }
    let (status, data) = process::report(&mut gh, Duration::from_secs(45), MIB);
    if status != 0 {
        return Err(format!("GitHub submission failed: {}", String::from_utf8_lossy(&data)));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_kernel_identity_and_messages_with_separate_commands() {
        let command = |name| COMMANDS.iter().find(|(topic, _)| *topic == name).unwrap().1;
        assert_eq!(command("kernel"), ["/usr/bin/uname", "-a"]);
        assert_eq!(command("kernel-messages"), ["/usr/bin/dmesg", "--color=never"]);
    }

    #[test]
    fn public_report_uses_only_fixed_metadata_and_validates_repository_syntax() {
        assert!(repository("Uke-project/uke_linux"));
        for bad in ["", "owner", "a/b/c", "/repo", "owner/", "a/../b", "a/b --help", "a/b\n"] {
            assert!(!repository(bad));
        }
        let text = summary("2026-11-29T14:00:00Z", "7.3.6-39-unstable").unwrap();
        assert!(text.contains("Kernel: 7.3.6-39-unstable\n"));
        assert!(!text.contains("/var/lib"));
        assert!(summary("2026-11-29T14:00:00Z", "7.3.6\nprivate").is_err());
    }

    #[test]
    fn report_storage_rejects_links_and_stops_at_the_byte_budget() {
        use std::os::unix::fs::symlink;
        let path = std::env::temp_dir().join(format!("ukectl-report-storage-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let cleanup = Cleanup(path.clone());
        assert!(check_retention(&path).is_ok());
        symlink("/etc/os-release", path.join("linked-report")).unwrap();
        assert!(check_retention(&path).is_err());
        let directory = File::open(&path).unwrap();
        let mut bundle = Bundle { path, directory, deadline: Instant::now() + Duration::from_secs(5),
            used: DATA_LIMIT, receipt: String::new(), partial: false };
        assert!(!bundle.store("extra", b"data").unwrap());
        assert!(bundle.partial);
        assert!(!cleanup.0.join("extra").exists());
    }

    #[test]
    fn records_file_success_only_after_storage() {
        let path = std::env::temp_dir().join(format!("ukectl-report-member-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let cleanup = Cleanup(path.clone());
        let source = path.join("source");
        fs::write(&source, b"local sample\n").unwrap();
        let directory = File::open(&path).unwrap();
        let mut bundle = Bundle { path, directory, deadline: Instant::now() + Duration::from_secs(5),
            used: 0, receipt: String::new(), partial: false };
        bundle.file("proc-meminfo.log", &source).unwrap();
        bundle.file("proc-swaps.log", &cleanup.0.join("missing")).unwrap();
        bundle.deadline = Instant::now();
        bundle.file("proc-vmstat.log", &source).unwrap();
        assert_eq!(bundle.receipt, "proc-meminfo.log exit=0\nproc-swaps.log unavailable=true\nproc-vmstat.log bounded=total_time_bytes_or_free_space\n");
        assert!(bundle.partial);
        assert_eq!(fs::read(cleanup.0.join("proc-meminfo.log")).unwrap(), b"local sample\n");
        assert!(!cleanup.0.join("proc-vmstat.log").exists());
    }
}

const COMMANDS: &[(&str, &[&str])] = &[
    ("kernel", &["/usr/bin/uname", "-a"]),
    ("kernel-messages", &["/usr/bin/dmesg", "--color=never"]),
    ("journal-boot",
        &["/usr/bin/journalctl", "-b", "--no-pager", "-o", "short-monotonic", "-n", "60000"]),
    ("journal-previous",
        &["/usr/bin/journalctl", "-b", "-1", "--no-pager", "-o", "short-monotonic", "-n", "20000"]),
    ("failed-units",
        &["/usr/bin/systemctl", "--failed", "--no-pager"]),
    ("services",
        &["/usr/bin/systemctl", "list-units", "--all", "--no-pager"]),
    ("processes",
        &["/usr/bin/ps", "-e", "-o", "pid,ppid,comm,stat,etimes,pcpu,pmem,rss,wchan:32", "--sort=-rss"]),
    ("proportional-memory",
        &["/usr/bin/ps", "-e", "-o", "pid,ppid,comm,pss,rss,pmem", "--sort=-pss"]),
    ("gpu-time-before",
        &["/usr/bin/cat", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/gpu_engine_ns", "/proc/uptime"]),
    ("resource-sample",
        &["/usr/bin/vmstat", "-w", "1", "5"]),
    ("cpu-sample",
        &["/usr/bin/mpstat", "-P", "ALL", "1", "5"]),
    ("process-sample",
        &["/usr/bin/pidstat", "-h", "-u", "-r", "-d", "-t", "-p", "ALL", "1", "5"]),
    ("gpu-time-after",
        &["/usr/bin/cat", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/gpu_engine_ns", "/proc/uptime"]),
    ("gpu-frequency",
        &["/usr/bin/cat", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/cur_freq", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/min_freq", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/max_freq", "/sys/class/devfreq/3d00000.qcom,kgsl-3d0/governor"]),
    ("cpu-frequencies",
        &["/usr/bin/cat", "/sys/devices/system/cpu/cpufreq/policy0/scaling_cur_freq", "/sys/devices/system/cpu/cpufreq/policy3/scaling_cur_freq", "/sys/devices/system/cpu/cpufreq/policy7/scaling_cur_freq"]),
    ("cgroup-memory",
        &["/usr/bin/systemd-cgtop", "--batch", "--iterations=1", "--depth=3", "--order=memory"]),
    ("boot-time",
        &["/usr/bin/systemd-analyze", "time"]),
    ("boot-critical-chain",
        &["/usr/bin/systemd-analyze", "critical-chain", "--no-pager"]),
    ("boot-history",
        &["/usr/bin/journalctl", "--list-boots", "--no-pager"]),
    ("unit-overrides",
        &["/usr/bin/systemd-delta", "--no-pager"]),
    ("packages",
        &["/usr/bin/rpm", "-qa", "--qf", "%{NAME}-%{VERSION}-%{RELEASE}.%{ARCH}\n"]),
    ("battery-snapshot",
        &["/usr/bin/uke-battery"]),
    ("desktop-interfaces",
        &["/proc/self/exe", "--json", "desktop", "status"]),
    ("battery-control",
        &["/usr/libexec/uke-charge-control", "status"]),
    ("battery-admission",
        &["/usr/libexec/uke-charge-control", "admission"]),
    ("battery-protocols",
        &["/usr/libexec/uke-charge-control", "protocols"]),
    ("battery-protection",
        &["/usr/libexec/uke-charge-control", "protection-status"]),
    ("mounts",
        &["/usr/bin/findmnt", "--json"]),
    ("fstab-verify",
        &["/usr/bin/findmnt", "--verify", "--verbose"]),
    ("display",
        &["/usr/bin/modetest", "-M", "msm-kms", "-c", "-p"]),
];
