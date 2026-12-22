// SPDX-License-Identifier: MIT

use super::{complete_image, Snapshot, Step, System};
use regex::bytes::Regex;
use serde_json::{json, Value};
use std::ffi::{CStr, OsStr};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;
use crate::process::{capture, capture_stdout_quiet};

const STATE: &str = "/var/lib/uke-waydroid-installer";
const RUNTIME: &str = "/run/uke-waydroid-installer";
const CONTAINER: &str = "waydroid-container.service";
const WAYDROID: &str = "/usr/bin/waydroid";
const PREPARE: &str = "/usr/libexec/uke-waydroid-prepare";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const SINGLEBOOT: &str = "senemos-uke-linux-kernel-mainline-unstable-singleboot";
const KERNEL_CAPABILITY: &str = "uke-kernel-default(waydroid-netd) = ";
const WAYDROID_ROOT: &str = "/var/lib/waydroid";
const MAX_STATUS: usize = 65_536;

const KERNEL_FLAGS: &[&[u8]] = &[
    b"CONFIG_ANDROID_BINDER_IPC=y", b"CONFIG_ANDROID_BINDERFS=y", b"CONFIG_IP_ADVANCED_ROUTER=y",
    b"CONFIG_IP_MULTIPLE_TABLES=y", b"CONFIG_IPV6_MULTIPLE_TABLES=y", b"CONFIG_NETFILTER_XTABLES_LEGACY=y",
    b"CONFIG_IP_NF_IPTABLES_LEGACY=y", b"CONFIG_IP6_NF_IPTABLES_LEGACY=y", b"CONFIG_IP_NF_FILTER=y",
    b"CONFIG_IP6_NF_FILTER=y",
];

fn read(path: impl AsRef<Path>, limit: usize) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

fn kernel_flags(config: &[u8]) -> bool {
    KERNEL_FLAGS.iter().all(|flag| config.split_inclusive(|byte| *byte == b'\n')
        .any(|line| line.strip_suffix(b"\n") == Some(*flag)))
}

pub fn kernel_ready() -> bool {
    let compatible = read("/sys/firmware/devicetree/base/compatible", 4096).unwrap_or_default();
    if !compatible.split(|byte| *byte == 0).any(|part| part == b"xiaomi,uke") {
        return false;
    }
    let mut host = MaybeUninit::<libc::utsname>::uninit();
    // uname initializes the complete buffer on success.
    if unsafe { libc::uname(host.as_mut_ptr()) } != 0 {
        return false;
    }
    let host = unsafe { host.assume_init() };
    let release = unsafe { CStr::from_ptr(host.release.as_ptr()) };
    let module_config = Path::new("/usr/lib/modules").join(OsStr::from_bytes(release.to_bytes())).join("config");
    read(module_config, 1024 * 1024).is_ok_and(|config| kernel_flags(&config))
}

fn capture_quiet(program: &str, arguments: &[&str], milliseconds: u64) -> io::Result<(std::process::ExitStatus, Vec<u8>)> {
    capture_stdout_quiet(Command::new(program).args(arguments), Duration::from_millis(milliseconds), MAX_STATUS)
}

pub fn profile_ready() -> bool {
    let rpm = "/usr/bin/rpm";
    let timeout = Duration::from_secs(5);
    let query = capture(Command::new(rpm).args(["-q", "--quiet", SINGLEBOOT]), timeout, MAX_STATUS);
    match query {
        Ok((status, output)) if status.code() == Some(1) && output.is_empty() => return true,
        Ok((status, _)) if status.success() => (),
        _ => return false,
    }
    capture_quiet(rpm, &["-q", "--provides", SINGLEBOOT], 5000).is_ok_and(|(status, output)| {
        status.success() && std::str::from_utf8(&output).is_ok_and(|text| {
            text.lines().filter_map(|line| line.strip_prefix(KERNEL_CAPABILITY))
                .any(|version| !version.is_empty() && version.bytes().all(|byte| byte.is_ascii_digit())
                    && version.parse::<u32>().is_ok_and(|value| value >= 1))
        })
    })
}

#[derive(Default)]
struct Config<'a> {
    ota: &'a str,
    images: &'a str,
    architecture: &'a str,
}

fn config(text: &str) -> Config<'_> {
    let mut values = Config::default();
    let mut in_waydroid = false;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            in_waydroid = line == "[waydroid]";
        } else if in_waydroid && !line.starts_with(['#', ';']) {
            match line.split_once('=').map(|(key, value)| (key.trim(), value.trim())) {
                Some(("system_ota", value)) => values.ota = value,
                Some(("images_path", value)) => values.images = value,
                Some(("arch", value)) => values.architecture = value,
                _ => (),
            }
        }
    }
    values
}

fn executable(path: &CStr) -> bool {
    fs::metadata(OsStr::from_bytes(path.to_bytes())).is_ok_and(|metadata| metadata.is_file())
        && unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0
}

pub fn inspect() -> Snapshot {
    let mut snapshot = Snapshot {
        installed: executable(c"/usr/bin/waydroid"),
        integration: executable(c"/usr/libexec/uke-waydroid-prepare"),
        ..Snapshot::default()
    };
    match read(Path::new(WAYDROID_ROOT).join("waydroid.cfg"), MAX_STATUS) {
        Ok(ini) => {
            let ini = String::from_utf8_lossy(&ini);
            let values = config(&ini);
            snapshot.variant = if values.ota.ends_with("/GAPPS.json") {
                "GAPPS"
            } else if values.ota.ends_with("/VANILLA.json") {
                "VANILLA"
            } else if !values.architecture.is_empty() {
                "OTHER"
            } else {
                ""
            }.to_owned();
            snapshot.managed = values.images.is_empty() || values.images == "/var/lib/waydroid/images";
            snapshot.initialized = !values.architecture.is_empty() && Path::new(WAYDROID_ROOT).join("rootfs").is_dir();
            let directory = Path::new(values.images);
            snapshot.images_complete = !values.images.is_empty()
                && complete_image(&directory.join("system.img")) && complete_image(&directory.join("vendor.img"));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        // An unreadable or oversized existing configuration is unsafe to modify.
        Err(_) => snapshot.managed = false,
    }
    snapshot.service_enabled = Path::new("/etc/systemd/system/multi-user.target.wants/waydroid-container.service").is_symlink()
        && capture_quiet(SYSTEMCTL, &["is-active", "--quiet", CONTAINER], 1500)
            .is_ok_and(|(status, _)| status.success());
    snapshot
}

fn unit(variant: &str) -> String {
    format!("uke-gtk-waydroid-install@{variant}.service")
}

fn active(variant: &str) -> bool {
    capture_quiet(SYSTEMCTL, &["show", "--property=ActiveState", "--value", &unit(variant)], 1500)
        .is_ok_and(|(status, output)| status.success() && matches!(output.trim_ascii(),
            b"active" | b"activating" | b"reloading" | b"deactivating"))
}

pub fn busy() -> bool {
    active("GAPPS") || active("VANILLA")
}

fn status_document(snapshot: &Snapshot, kernel: bool, busy: bool, job: &Value) -> Value {
    let mut output = json!({
        "schema": "org.uke.waydroid-installer.v1", "installed": snapshot.installed,
        "initialized": snapshot.initialized, "images_complete": snapshot.images_complete,
        "ready": snapshot.ready(), "variant": snapshot.variant, "kernel_ready": kernel,
        "busy": busy, "phase": "idle", "error": "", "progress": -1,
    });
    if busy || job["phase"] == "failed" {
        for field in ["phase", "error", "progress"] {
            if let Some(value) = job.get(field) {
                output[field] = value.clone();
            }
        }
    }
    if busy && output["phase"] == "idle" {
        output["phase"] = "starting".into();
    }
    if !busy && snapshot.ready() {
        output["phase"] = "ready".into();
        output["error"] = "".into();
    } else if !busy && job["phase"] != "failed" && job.as_object().is_some_and(|object| !object.is_empty()) {
        output["phase"] = "failed".into();
        output["error"] = "interrupted".into();
    }
    output
}

pub fn status() -> Value {
    let snapshot = inspect();
    let kernel = kernel_ready();
    let job = read(Path::new(STATE).join("state.json"), MAX_STATUS).ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or_default();
    status_document(&snapshot, kernel, busy(), &job)
}

fn directory(path: &Path, mode: u32) -> Result<File, &'static str> {
    if let Err(err) = DirBuilder::new().mode(mode).create(path) {
        if err.kind() != io::ErrorKind::AlreadyExists {
            return Err("Cannot create installer directory");
        }
    }
    let folder = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path).map_err(|_| "Untrusted installer directory")?;
    let metadata = folder.metadata().map_err(|_| "Untrusted installer directory")?;
    if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err("Untrusted installer directory");
    }
    Ok(folder)
}

pub fn lock(wait: bool) -> Result<File, &'static str> {
    let root = Path::new(RUNTIME);
    let _directory = directory(root, 0o700)?;
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(root.join("lock"))
        .map_err(|_| "Untrusted installer lock")?;
    let metadata = lock.metadata().map_err(|_| "Untrusted installer lock")?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.nlink() != 1 {
        return Err("Untrusted installer lock");
    }
    let operation = libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB };
    while unsafe { libc::flock(lock.as_raw_fd(), operation) } != 0 {
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err("installer-busy");
        }
    }
    Ok(lock)
}

pub fn save(variant: &str, phase: &str, error: &str, progress: f64) -> Result<(), &'static str> {
    let root = Path::new(STATE);
    let folder = directory(root, 0o755)?;
    let temporary = root.join(".state.json.new");
    if let Err(err) = fs::remove_file(&temporary) {
        if err.kind() != io::ErrorKind::NotFound {
            return Err("Cannot open installer status");
        }
    }
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(&temporary).map_err(|_| "Cannot open installer status")?;
    let document = json!({"variant": variant, "phase": phase, "error": error, "progress": progress});
    file.write_all(document.to_string().as_bytes())
        .and_then(|()| file.set_permissions(fs::Permissions::from_mode(0o644)))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, root.join("state.json")))
        .and_then(|()| folder.sync_all())
        .map_err(|_| "Cannot save installer status")
}

pub fn start(variant: &str) -> Result<(), &'static str> {
    save(variant, "starting", "", -1.0)?;
    let service = unit(variant);
    if !capture_quiet(SYSTEMCTL, &["start", "--no-block", &service], 10_000)
        .is_ok_and(|(status, _)| status.success()) {
        return Err("service-start-failed");
    }
    Ok(())
}

pub fn google_id() -> Result<Value, &'static str> {
    if inspect().variant != "GAPPS" {
        return Err("Google registration requires a GAPPS installation");
    }
    let lookup = r#"for db in /data/data/*/*/gservices.db; do [ -f "$db" ] || continue; sqlite3 -readonly "$db" 'select value from main where name = "android_id";'; done"#;
    let (status, bytes) = capture_quiet(WAYDROID, &["shell", "--", "sh", "-c", lookup], 15_000)
        .map_err(|_| "google-id-unavailable")?;
    let id = bytes.trim_ascii();
    if !(status.success() && (1..=20).contains(&id.len()) && id.iter().all(u8::is_ascii_digit)) {
        return Err("google-id-unavailable");
    }
    Ok(json!({"android_id": std::str::from_utf8(id).expect("ASCII digits")}))
}

fn free_space() -> bool {
    let mut info = MaybeUninit::<libc::statvfs>::uninit();
    // statvfs initializes the buffer on success.
    if unsafe { libc::statvfs(c"/var/lib".as_ptr(), info.as_mut_ptr()) } != 0 {
        return false;
    }
    let info = unsafe { info.assume_init() };
    u128::from(info.f_bavail) * u128::from(info.f_frsize) >= 6 * 1024 * 1024 * 1024
}

pub struct RealSystem<'a>(pub &'a str);

impl System for RealSystem<'_> {
    fn inspect(&mut self) -> Snapshot { inspect() }
    fn kernel_ready(&mut self) -> bool { kernel_ready() && profile_ready() }
    fn enough_space(&mut self) -> bool { free_space() }

    fn report(&mut self, phase: &'static str, error: &'static str) -> Result<(), &'static str> {
        save(self.0, phase, error, -1.0)
    }

    fn run(&mut self, step: Step, variant: &str, repair: bool) -> Result<bool, &'static str> {
        let mut task = match step {
            Step::Packages => {
                let mut command = Command::new("/usr/bin/dnf");
                command.args(["-y", "--setopt=install_weak_deps=False", "install", "waydroid", "waydroid-selinux", "uke-waydroid-integration"]);
                command
            }
            Step::Initialize => {
                let mut command = Command::new(WAYDROID);
                command.args(["init", "-c", "https://ota.waydro.id/system", "-v", "https://ota.waydro.id/vendor", "-s", variant]);
                if repair { command.arg("-f"); }
                command
            }
            Step::Prepare => Command::new(PREPARE),
            Step::Enable => {
                let mut command = Command::new(SYSTEMCTL);
                command.args(["enable", "--now", CONTAINER]);
                command
            }
        };
        task.env("LC_ALL", "C").env("PYTHONUNBUFFERED", "1").stdin(Stdio::null());
        if step == Step::Initialize {
            return download(task, |progress| save(variant, "images", "", progress));
        }
        let success = task.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success());
        if !success || step != Step::Enable {
            return Ok(success);
        }
        // A repaired installation must consume its newly packaged properties.
        Ok(capture_quiet(SYSTEMCTL, &["restart", CONTAINER], 180_000)
            .is_ok_and(|(status, _)| status.success()))
    }
}

static DOWNLOAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[Downloading\]\s*([0-9.]+)\s*MB/([0-9.]+)\s*MB").unwrap());

fn download_progress(output: &[u8]) -> Option<f64> {
    let number = |bytes: &[u8]| std::str::from_utf8(bytes).ok()?.parse::<f64>().ok();
    DOWNLOAD.captures_iter(output).filter_map(|capture| {
        let total = number(&capture[2])?;
        let done = number(&capture[1])?;
        (total.is_finite() && total > 0.0 && done.is_finite())
            .then(|| (100.0 * done / total).clamp(0.0, 100.0))
    }).last()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_original_waydroid_configuration_without_treating_other_sections_as_settings() {
        let source = "\u{feff}[waydroid]\r\narch = arm64\r\nimages_path = /var/lib/waydroid/images\n\
            # images_path=/etc/waydroid-extra/images\nsystem_ota = https://ota.waydro.id/system/lineage/arm64/GAPPS.json\n\
            [properties]\narch = x86\nimages_path = /var/lib/other\n";
        let values = config(source);
        assert_eq!(values.architecture, "arm64");
        assert_eq!(values.images, "/var/lib/waydroid/images");
        assert!(values.ota.ends_with("/GAPPS.json"));
        let custom = config("[waydroid]\nimages_path = /usr/share/waydroid-extra/images\n");
        assert_eq!(custom.images, "/usr/share/waydroid-extra/images");
    }

    #[test]
    fn status_preserves_the_existing_phase_precedence() {
        let idle = Snapshot::default();
        let downloading = json!({"phase": "images", "progress": 12.5, "variant": "GAPPS"});
        let active = status_document(&idle, true, true, &downloading);
        assert_eq!(active["phase"], "images");
        assert_eq!(active["progress"], 12.5);
        assert_eq!(active["busy"], true);
        assert_eq!(active["kernel_ready"], true);
        assert_eq!(status_document(&idle, true, false, &downloading)["error"], "interrupted");
        assert_eq!(status_document(&idle, true, true, &Value::Null)["phase"], "starting");
        let failure = json!({"phase": "failed", "error": "images-failed"});
        assert_eq!(status_document(&idle, false, false, &failure)["error"], "images-failed");
        let ready = Snapshot {
            installed: true, initialized: true, images_complete: true, integration: true, service_enabled: true,
            ..Snapshot::default()
        };
        let recovered = status_document(&ready, true, false, &failure);
        assert_eq!(recovered["phase"], "ready");
        assert_eq!(recovered["error"], "");
    }

    #[test]
    fn kernel_admission_requires_each_exact_builtin_setting() {
        let mut accepted = KERNEL_FLAGS.join(&b'\n');
        assert!(!kernel_flags(&accepted));
        accepted.push(b'\n');
        assert!(kernel_flags(&accepted));
        accepted[0] = b'#';
        assert!(!kernel_flags(&accepted));
    }

    #[test]
    fn progress_keeps_the_latest_complete_sample_and_ignores_invalid_values() {
        assert_eq!(download_progress(b"private raw output\n[Downloading] 1MB/8MB\r[Downloading] 3 MB/8 MB\r"), Some(37.5));
        assert_eq!(download_progress(b"[Downloading] 20MB/8MB\r[Downloading] 2MB/"), Some(100.0));
        assert_eq!(download_progress(b"[Downloading] 20MB/0MB\r[Downloading] .MB/5MB\r"), None);
    }
}

fn download(mut command: Command, mut publish: impl FnMut(f64) -> Result<(), &'static str>) -> Result<bool, &'static str> {
    let Ok((mut reader, writer)) = UnixStream::pair() else { return Ok(false); };
    let Ok(stderr) = writer.try_clone() else { return Ok(false); };
    if reader.set_nonblocking(true).is_err() { return Ok(false); }
    command.stdout(Stdio::from(OwnedFd::from(writer))).stderr(Stdio::from(OwnedFd::from(stderr)));
    let Ok(mut child) = command.spawn() else { return Ok(false); };
    // Close the parent writers so only the worker subprocesses can produce data.
    drop(command);
    let result = (|| {
        let mut pending = Vec::with_capacity(8192 + 4096);
        let mut buffer = [0u8; 4096];
        let mut previous = -1.0;
        let mut event = libc::pollfd { fd: reader.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        loop {
            let status = match child.try_wait() { Ok(status) => status, Err(_) => return Ok(false) };
            if unsafe { libc::poll(&mut event, 1, if status.is_some() { 0 } else { 500 }) } < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue; }
                return Ok(false);
            }
            match reader.read(&mut buffer) {
                Ok(0) => return Ok(child.wait().is_ok_and(|status| status.success())),
                Ok(count) => {
                    pending.extend_from_slice(&buffer[..count]);
                    if pending.len() > 8192 { pending.drain(..pending.len() - 8192); }
                    if let Some(progress) = download_progress(&pending).filter(|value| *value != previous) {
                        publish(progress)?;
                        previous = progress;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if let Some(status) = status { return Ok(status.success()); }
                }
                Err(_) => return Ok(false),
            }
        }
    })();
    if !matches!(result, Ok(true)) {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
