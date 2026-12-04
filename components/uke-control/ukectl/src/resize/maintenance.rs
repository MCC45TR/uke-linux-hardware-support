// SPDX-License-Identifier: MIT

use super::{geometry, header, observation, Header, Volume};
use crate::{process, state::{decimal, open_private}};
use std::collections::BTreeMap;
use std::ffi::{CStr, CString, OsStr};
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const HELPER: &str = "/usr/libexec/uke-control/resize-system";
const REQUEST: &str = "etc/uke-resize-system.request";
const HOOK: &str = "var/lib/dracut/hooks/shutdown/20-uke-resize-system.sh";
const INITRAMFS: &str = "/run/initramfs";
const TMPFS_MAGIC: libc::c_long = 0x0102_1994;
const MAX_ENVIRONMENT: u64 = 128 * 1024 * 1024;
const MIN_BUDGET: u64 = 512 * 1024 * 1024;
const SHUTDOWN_HOOK: &str = r#"#!/bin/sh
# One attempt only, after original dracut has unmounted oldroot.
/usr/libexec/uke-control/resize-system --offline
result=$?
if [ "$result" -eq 2 ]; then
    warn 'Uke resize needs recovery after a possible write; normal boot is blocked'
    poweroff -f
    while :; do read -r _ </dev/console; done
elif [ "$result" -ne 0 ]; then
    warn 'Uke resize refused before writing; no automatic retry'
fi
"#;

pub(super) enum Failure {
    Refused(String),
    PossibleWrite(String),
}

impl From<String> for Failure {
    fn from(value: String) -> Self { Self::Refused(value) }
}

impl From<&str> for Failure {
    fn from(value: &str) -> Self { Self::Refused(value.into()) }
}

#[derive(Debug, Eq, PartialEq)]
struct Request {
    device: String,
    uuid: String,
    boot: String,
    bytes: u64,
    before: u64,
    prepared: u64,
    confirmed: bool,
}

impl Request {
    fn capture(volume: &Volume) -> Result<Self, String> {
        let mut uuid = String::with_capacity(32);
        for byte in &volume.first[108..124] {
            write!(&mut uuid, "{byte:02x}").expect("writing to a String cannot fail");
        }
        let boot = text(Path::new("/proc/sys/kernel/random/boot_id"), 8192)?;
        Ok(Self {
            device: volume.number.clone(), uuid,
            boot: boot.strip_suffix('\n').unwrap_or(&boot).into(),
            bytes: volume.layout.partition_bytes, before: volume.layout.filesystem_bytes,
            prepared: uptime()?, confirmed: false,
        })
    }

    fn encode(&self) -> String {
        let format = if self.confirmed { 2 } else { 1 };
        format!("format={format}\ndevice={}\nuuid={}\nboot={}\nbytes={}\nbefore={}\nprepared={}\n",
            self.device, self.uuid, self.boot, self.bytes, self.before, self.prepared)
    }

    fn decode(value: &str) -> Result<Self, String> {
        if value.len() > 512 {
            return Err("Resize request exceeds its size bound".into());
        }
        let mut fields = BTreeMap::new();
        for line in value.split_terminator('\n') {
            let (name, value) = line.split_once('=').ok_or("Malformed or duplicate resize request field")?;
            if fields.insert(name, value).is_some() {
                return Err("Malformed or duplicate resize request field".into());
            }
        }
        let confirmed = match (fields.get("format"), fields.len()) {
            (Some(&"1"), 7) => false,
            (Some(&"2"), 7) => true,
            _ => return Err("Unknown resize request format".into()),
        };
        let field = |key| fields.get(key).copied().ok_or("Unknown resize request format");
        let device = field("device")?;
        let (major, minor) = device.split_once(':').ok_or("Invalid device number")?;
        if number(major)? == 0 || number(minor)? == 0 {
            return Err("Physical partition required".into());
        }
        let lowercase_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        let uuid = field("uuid")?;
        if uuid.len() != 32 || !uuid.bytes().all(lowercase_hex) {
            return Err("Invalid filesystem UUID".into());
        }
        let boot = field("boot")?;
        if boot.len() != 36 || !boot.bytes().all(|byte| lowercase_hex(byte) || byte == b'-') {
            return Err("Invalid boot identity".into());
        }
        let bytes = number(field("bytes")?)?;
        let before = number(field("before")?)?;
        if !(MAX_ENVIRONMENT..=bytes).contains(&before) || bytes % 4096 != 0 {
            return Err("Invalid requested geometry".into());
        }
        Ok(Self { device: device.into(), uuid: uuid.into(), boot: boot.into(), bytes, before,
            prepared: number(field("prepared")?)?, confirmed })
    }

    fn read(path: &Path) -> Result<Self, String> {
        let file = open_private(path, 0o777).map_err(|_| "Untrusted resize request")?;
        let size = file.metadata().map_err(|_| "Untrusted resize request")?.len();
        if !(1..=512).contains(&size) {
            return Err("Untrusted resize request".into());
        }
        let mut contents = Vec::new();
        file.take(513).read_to_end(&mut contents).map_err(|_| "Incomplete resize request")?;
        if contents.len() as u64 != size {
            return Err("Incomplete resize request".into());
        }
        Self::decode(std::str::from_utf8(&contents).map_err(|_| "Malformed resize request")?)
    }

    fn matches(&self, actual: &Self, now: u64) -> Result<(), String> {
        if (&self.device, &self.uuid, &self.boot, self.bytes, self.before)
            != (&actual.device, &actual.uuid, &actual.boot, actual.bytes, actual.before)
        {
            return Err("Userdata identity or geometry changed after preparation".into());
        }
        if now.checked_sub(self.prepared).is_none_or(|age| age > 600) {
            return Err("Resize preparation expired; run uke-control resize system immediately before reboot".into());
        }
        Ok(())
    }
}

fn number(value: &str) -> Result<u64, String> {
    if value.len() > 20 {
        return Err("Malformed resize number".into());
    }
    decimal(value).map_err(|_| "Malformed resize number".into())
}

fn text(path: &Path, limit: u64) -> Result<String, String> {
    String::from_utf8(observation(path, limit)?).map_err(|_| "Resize observation is not valid text".into())
}

fn uptime() -> Result<u64, String> {
    let entry = text(Path::new("/proc/uptime"), 8192)?;
    number(entry.split_once('.').ok_or("Malformed uptime")?.0)
}

fn present(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Cannot inspect resize path".into()),
    }
}

fn save(path: &Path, text: &str, mode: u32) -> Result<(), String> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(mode)
        .custom_flags(libc::O_NOFOLLOW).open(path).map_err(|_| "Cannot open resize descriptor")?;
    file.set_permissions(Permissions::from_mode(mode)).map_err(|_| "Cannot protect resize file")?;
    file.write_all(text.as_bytes()).map_err(|_| "Resize file write failed")?;
    file.sync_all().map_err(|_| "Cannot synchronize resize file".into())
}

fn trusted_directory(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir)) {
        return Err("Absolute normalized directory required".into());
    }
    for directory in path.ancestors() {
        let attrs = fs::symlink_metadata(directory).map_err(|_| "Untrusted resize directory")?;
        if !attrs.is_dir() || attrs.uid() != 0 || attrs.mode() & 0o022 != 0 {
            return Err("Untrusted resize directory".into());
        }
    }
    Ok(())
}

fn power(supplies: &Path) -> Result<(), String> {
    let mut external = false;
    let mut capacity = None;
    for entry in fs::read_dir(supplies).map_err(|_| "Cannot inspect power supplies")? {
        let node = entry.map_err(|_| "Cannot inspect power supplies")?.path();
        let online = node.join("online");
        if online.exists() && text(&online, 8192)? == "1\n" {
            external = true;
        }
        let kind = node.join("type");
        let reading = node.join("capacity");
        if kind.exists() && text(&kind, 8192)? == "Battery\n" && reading.exists() {
            let input = text(&reading, 8192)?;
            let value = number(input.strip_suffix('\n').unwrap_or(&input))?;
            if value > 100 || capacity.replace(value).is_some() {
                return Err("Invalid or ambiguous battery capacity".into());
            }
        }
    }
    if capacity.is_none_or(|value| value < 50 && (value < 30 || !external)) {
        return Err("Battery must be at least 50%, or 30% with external power".into());
    }
    Ok(())
}

pub(crate) fn run(program: &str, arguments: &[&OsStr], directory: Option<&Path>) -> Result<(), String> {
    let mut command = Command::new(program);
    if let Some(directory) = directory {
        command.current_dir(directory);
    }
    if command.args(arguments).stdin(Stdio::null()).env("LC_ALL", "C")
        .status().is_ok_and(|status| status.success())
    {
        return Ok(());
    }
    Err("Resize tool failed; no automatic retry is performed".into())
}

fn unmounted(mounts: &str, device: &str) -> Result<(), String> {
    if mounts.is_empty() {
        return Err("Mount table unavailable".into());
    }
    for line in mounts.lines() {
        let mounted = line.split_ascii_whitespace().nth(2).ok_or("Malformed mount table")?;
        if mounted == device {
            return Err("Userdata is still mounted; offline resize refused".into());
        }
    }
    Ok(())
}

pub(crate) fn inactive_watchdogs(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    const REFUSAL: &str = "Cannot verify watchdog state; boot a kernel with CONFIG_WATCHDOG_SYSFS=y before offline maintenance";
    for entry in fs::read_dir(path).map_err(|_| REFUSAL)? {
        let state = text(&entry.map_err(|_| REFUSAL)?.path().join("state"), 128).map_err(|_| REFUSAL)?;
        let mut fields = state.split_ascii_whitespace();
        let value = fields.next().ok_or(REFUSAL)?;
        if fields.next().is_some() {
            return Err(REFUSAL.into());
        }
        if value != "inactive" {
            return Err("Watchdog is active or unknown; offline maintenance requires an inactive watchdog".into());
        }
    }
    Ok(())
}

pub(crate) fn lock(path: &Path, inherit: bool) -> Result<File, String> {
    const REFUSAL: &str = "Maintenance is busy or its reservation is untrusted";
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).map_err(|_| REFUSAL)?;
    let attrs = file.metadata().map_err(|_| REFUSAL)?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.nlink() != 1 || attrs.mode() & 0o777 != 0o600
        || unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0
    {
        return Err(REFUSAL.into());
    }
    // Native maintenance tools must keep the reservation if this process exits.
    if inherit && unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) } != 0 {
        return Err(REFUSAL.into());
    }
    Ok(file)
}

pub(crate) fn statfs(path: &str) -> Result<libc::statfs, String> {
    let path = CString::new(path).map_err(|_| "Cannot inspect the maintenance filesystem")?;
    let mut stats = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return Err("Cannot inspect the maintenance filesystem".into());
    }
    Ok(unsafe { stats.assume_init() })
}

pub(crate) fn runtime_space() -> Result<libc::statvfs, String> {
    let mut stats = MaybeUninit::<libc::statvfs>::uninit();
    if unsafe { libc::statvfs(b"/run\0".as_ptr().cast(), stats.as_mut_ptr()) } != 0 {
        return Err("Cannot inspect the maintenance filesystem".into());
    }
    Ok(unsafe { stats.assume_init() })
}

pub(crate) fn staging_budget(runtime: &libc::statvfs) -> Result<(), String> {
    let mem = text(Path::new("/proc/meminfo"), 1024 * 1024)?;
    let mut fields = mem.lines().filter(|line| line.starts_with("MemAvailable:"));
    let values: Vec<_> = fields.next().unwrap_or_default().split_ascii_whitespace().collect();
    let ["MemAvailable:", available, "kB"] = values.as_slice() else {
        return Err("Invalid RAM staging budget".into());
    };
    if fields.next().is_some() || number(available)? < MIN_BUDGET / 1024
        || (runtime.f_bavail as u64).saturating_mul(runtime.f_frsize as u64) < MIN_BUDGET
    {
        return Err("Offline staging requires at least 512 MiB available RAM and tmpfs space".into());
    }
    Ok(())
}

pub(super) fn offline(volume: &Volume) -> Result<(), Failure> {
    let _maintenance = lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    if statfs("/")?.f_type != TMPFS_MAGIC || !Path::new("/usr/lib/initrd-release").exists() {
        return Err("Offline resize requires the shutdown RAM environment".into());
    }
    let request = Request::read(&Path::new("/").join(REQUEST))?;
    if !request.confirmed {
        return Err("Offline F2FS confirmation is missing; prepare the resize again from an interactive terminal".into());
    }
    request.matches(&Request::capture(volume)?, uptime()?)?;
    unmounted(&text(Path::new("/proc/self/mountinfo"), 1024 * 1024)?, &volume.number)?;
    power(Path::new("/sys/class/power_supply"))?;
    inactive_watchdogs(Path::new("/sys/class/watchdog"))?;
    // Release the exclusive probe before f2fs-tools takes its own reservation.
    let probe = OpenOptions::new().read(true).write(true).custom_flags(libc::O_EXCL | libc::O_NOFOLLOW)
        .open(&volume.device).map_err(|_| "Cannot exclusively open userdata")?;
    if probe.metadata().map_err(|_| "Cannot exclusively open userdata")?.rdev()
        != volume.file.metadata().map_err(|_| "Cannot inspect userdata")?.rdev()
    {
        return Err("Userdata identity changed after preparation".into());
    }
    drop(probe);
    expand(&volume.file, volume.device.as_os_str(), volume.layout.partition_bytes, &volume.first)
}

fn has_noninteractive_resize_option() -> Result<bool, String> {
    let report = process::bounded_report(
        Command::new("/usr/sbin/resize.f2fs").env("LC_ALL", "C"),
        Duration::from_secs(5), 8192,
    );
    let help = String::from_utf8_lossy(&report.output);
    if !matches!(report.status, 0 | 1) || !help.contains("Usage: resize.f2fs") {
        return Err("Cannot verify the Fedora F2FS resize tool before writing".into());
    }
    Ok(help.lines().any(|line| line.trim_start().starts_with("-F ")))
}

fn expand(file: &File, device: &OsStr, partition_bytes: u64, admitted: &Header) -> Result<(), Failure> {
    let first = header(file, 1024)?;
    let copy = header(file, 5120)?;
    let before = geometry(&first, &copy, partition_bytes)?;
    if &first != admitted || !before.growth_required {
        return Err("Userdata geometry changed or the filesystem already fills the partition".into());
    }
    let noninteractive = has_noninteractive_resize_option()?;
    println!("UKE_RESIZE_SYSTEM: offline F2FS expansion starting; keep power connected");
    io::stdout().flush().map_err(|_| "Cannot display resize status")?;
    let write_phase = || -> Result<u64, String> {
        run("/usr/sbin/fsck.f2fs", &[OsStr::new("-f"), device], None)?;
        if header(file, 1024)? != first || header(file, 5120)? != first {
            return Err("Superblock changed during preflight; resize stopped".into());
        }
        // Upstream -F carries the explicit, journaled confirmation into the
        // shutdown environment. It does not select the ignore-errors option.
        let mut arguments = Vec::with_capacity(2);
        if noninteractive {
            arguments.push(OsStr::new("-F"));
        }
        arguments.push(device);
        run("/usr/sbin/resize.f2fs", &arguments, None)?;
        run("/usr/sbin/fsck.f2fs", &[OsStr::new("-f"), device], None)?;
        let after = header(file, 1024)?;
        let copy = header(file, 5120)?;
        let result = geometry(&after, &copy, partition_bytes)?;
        if result.growth_required || result.filesystem_bytes <= before.filesystem_bytes {
            return Err("Filesystem did not expand to partition capacity".into());
        }
        if first[108..] != after[108..] {
            return Err("Filesystem identity changed".into());
        }
        file.sync_all().map_err(|_| "Cannot synchronize expansion")?;
        Ok(result.filesystem_bytes)
    };
    let after = write_phase().map_err(Failure::PossibleWrite)?;
    println!("UKE_RESIZE_SYSTEM: verified expansion from {} to {after} bytes; partition table unchanged", before.filesystem_bytes);
    Ok(())
}

fn confirm(input: &mut impl BufRead, terminal: bool) -> Result<bool, String> {
    if !terminal {
        return Err("Interactive terminal required; run sudo uke-control resize system in a terminal. Nothing was prepared".into());
    }
    print!("Close applications and keep a backup and power connected.\nFedora's F2FS resize tool is experimental.\nPrepare offline expansion and reboot now? Type yes to continue: ");
    io::stdout().flush().map_err(|_| "Cannot display resize confirmation")?;
    let mut answer = String::new();
    input.take(5).read_line(&mut answer).map_err(|_| "Cannot read resize confirmation")?;
    Ok(matches!(answer.as_str(), "yes\n" | "yes"))
}

pub(super) fn interactive(volume: &Volume) -> Result<(), String> {
    let supplies = Path::new("/sys/class/power_supply");
    power(supplies)?;
    let terminal = io::stdin().is_terminal();
    if !confirm(&mut io::stdin().lock(), terminal)? {
        println!("Cancelled; no new maintenance or reboot was requested.");
        return Ok(());
    }
    let request = Request::capture(volume)?;
    run("/usr/bin/systemd-inhibit", &[
        OsStr::new("--what=shutdown:sleep"), OsStr::new("--mode=block"), OsStr::new("--who=uke-control"),
        OsStr::new("--why=Prepare offline userdata filesystem expansion"), OsStr::new(HELPER),
        OsStr::new("--prepare"), OsStr::new("--confirmed-offline-f2fs"),
    ], None)?;
    let saved = Request::read(&Path::new(INITRAMFS).join(REQUEST))?;
    saved.matches(&request, uptime()?)?;
    if !saved.confirmed {
        return Err("The staged resize does not record the offline F2FS confirmation".into());
    }
    power(supplies)?;
    println!("Preparation verified. Requesting normal reboot; keep power connected until checking and expansion finish.");
    io::stdout().flush().map_err(|_| "Cannot display resize status")?;
    let result = run("/usr/bin/systemctl", &[OsStr::new("--check-inhibitors=yes"), OsStr::new("reboot")], None);
    if result.is_err() {
        eprintln!("Reboot was not accepted; it was not forced. RAM maintenance remains pending for ten minutes after preparation.\nResolve the reboot blocker and rerun sudo uke-control resize system.");
    }
    result
}

struct Scratch { path: PathBuf, preserve: bool }

impl Scratch {
    fn create() -> Result<Self, String> {
        let mut pattern = b"/run/uke-control-resize-XXXXXX\0".to_vec();
        let directory = unsafe { libc::mkdtemp(pattern.as_mut_ptr().cast()) };
        if directory.is_null() {
            return Err("Cannot create private RAM staging directory".into());
        }
        let path = OsStr::from_bytes(unsafe { CStr::from_ptr(directory) }.to_bytes()).into();
        Ok(Self { path, preserve: false })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.preserve {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn allowed_special(path: &Path, attrs: &fs::Metadata) -> bool {
    if !attrs.file_type().is_char_device() || attrs.uid() != 0 || attrs.nlink() != 1 {
        return false;
    }
    [("dev/null", 1, 3), ("dev/random", 1, 8), ("dev/urandom", 1, 9), ("dev/kmsg", 1, 11),
        ("dev/console", 5, 1)].iter().any(|(name, major, minor)|
            path == Path::new(name) && attrs.rdev() == libc::makedev(*major, *minor))
}

fn audit_directory(root: &Path, path: &Path, total: &mut u64) -> Result<(), String> {
    for entry in fs::read_dir(path).map_err(|_| "Cannot audit the shutdown RAM environment")? {
        let entry = entry.map_err(|_| "Cannot audit the shutdown RAM environment")?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.contains("python") || name.contains("pypy") || name.ends_with(".py") || name.ends_with(".pyc") {
            return Err("Python is not admitted in resize RAM environment".into());
        }
        let attrs = fs::symlink_metadata(&path).map_err(|_| "Cannot audit the shutdown RAM environment")?;
        if attrs.is_dir() {
            audit_directory(root, &path, total)?;
        } else if attrs.is_file() {
            *total = total.checked_add(attrs.len()).ok_or("Resize RAM environment exceeds 128 MiB")?;
            if *total > MAX_ENVIRONMENT {
                return Err("Resize RAM environment exceeds 128 MiB".into());
            }
        } else if !attrs.file_type().is_symlink()
            && !allowed_special(path.strip_prefix(root).map_err(|_| "Unexpected resize output")?, &attrs)
        {
            return Err("Unexpected special file in resize RAM environment".into());
        }
    }
    Ok(())
}

pub(crate) fn audit_ram(root: &Path, executables: &[&str]) -> Result<(), String> {
    audit_directory(root, root, &mut 0)?;
    for path in ["shutdown", "bin/sh"].into_iter().chain(executables.iter().copied()) {
        let path = CString::new(root.join(path).as_os_str().as_bytes()).map_err(|_| "Incomplete resize RAM environment")?;
        if unsafe { libc::access(path.as_ptr(), libc::X_OK) } != 0 {
            return Err("Incomplete resize RAM environment".into());
        }
    }
    if !root.join("usr/lib/initrd-release").is_file() || present(&root.join("etc/shadow"))? {
        return Err("Missing shutdown initrd identity or private account data in resize RAM environment".into());
    }
    Ok(())
}

fn audit(root: &Path) -> Result<(), String> {
    audit_ram(root, &["usr/libexec/uke-control/resize-system", "usr/sbin/fsck.f2fs", "usr/sbin/resize.f2fs"])
}

fn environment(stage: &Path, request: &Request) -> Result<(), String> {
    let empty = stage.join("empty");
    let tree = stage.join("tree");
    fs::create_dir(&empty).and_then(|_| fs::create_dir(&tree)).map_err(|_| "Cannot create resize staging directories")?;
    let saved = stage.join("request");
    let hook = stage.join("hook");
    let archive = stage.join("resize.cpio");
    save(&saved, &request.encode(), 0o600)?;
    save(&hook, SHUTDOWN_HOOK, 0o755)?;
    run("/usr/bin/dracut", &[
        OsStr::new("--conf"), OsStr::new("/dev/null"), OsStr::new("--confdir"), empty.as_os_str(),
        OsStr::new("--tmpdir"), stage.as_os_str(), OsStr::new("--no-kernel"), OsStr::new("--no-hostonly"),
        OsStr::new("--no-hostonly-cmdline"), OsStr::new("--no-hostonly-default-device"), OsStr::new("--no-early-microcode"),
        OsStr::new("--no-compress"), OsStr::new("--modules"), OsStr::new("base shutdown"), OsStr::new("--install"),
        OsStr::new("/usr/libexec/uke-control/resize-system /usr/sbin/fsck.f2fs /usr/sbin/resize.f2fs"),
        OsStr::new("--include"), saved.as_os_str(), OsStr::new("/etc/uke-resize-system.request"), OsStr::new("--include"),
        hook.as_os_str(), OsStr::new("/var/lib/dracut/hooks/shutdown/20-uke-resize-system.sh"), archive.as_os_str(),
    ], None)?;
    if fs::metadata(&archive).map_err(|_| "Missing resize archive")?.len() > MAX_ENVIRONMENT {
        return Err("Resize archive exceeds its RAM budget".into());
    }
    run("/usr/bin/lsinitrd", &[OsStr::new("--unpack"), archive.as_os_str()], Some(&tree))?;
    audit(&tree)
}

pub(crate) fn label(root: &Path) -> Result<(), String> {
    if !Path::new("/sys/fs/selinux/enforce").exists() {
        return Ok(());
    }
    let config = text(Path::new("/etc/selinux/config"), 8192)?;
    let mut types = config.lines().filter_map(|line| line.strip_prefix("SELINUXTYPE="));
    let policy = types.next().ok_or("Unknown SELinux policy type")?;
    let policy = policy.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(policy);
    if types.next().is_some() || policy.is_empty() || policy.len() >= 64
        || !policy.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err("Unknown SELinux policy type".into());
    }
    let contexts = format!("/etc/selinux/{policy}/contexts/files/file_contexts");
    run("/usr/sbin/setfiles", &[OsStr::new("-F"), OsStr::new("-r"), root.as_os_str(),
        OsStr::new(&contexts), root.as_os_str()], None)
}

pub(crate) fn publish(from: &Path, to: &Path) -> Result<(), String> {
    const REFUSAL: &str = "Maintenance publication refused; an existing destination is preserved";
    let from = CString::new(from.as_os_str().as_bytes()).map_err(|_| REFUSAL)?;
    let to = CString::new(to.as_os_str().as_bytes()).map_err(|_| REFUSAL)?;
    if unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) } != 0 {
        return Err(REFUSAL.into());
    }
    Ok(())
}

fn empty_target(path: &Path) -> Result<(), String> {
    for name in ["shutdown", "bin/sh", ".need_shutdown"] {
        if present(&path.join(name))? {
            return Err("An existing shutdown RAM environment is preserved; manual review is required".into());
        }
    }
    Ok(())
}

fn activate(stage: &mut Scratch, target: &Path, replace_legacy_resize: bool) -> Result<(), String> {
    if replace_legacy_resize {
        if text(&target.join(HOOK), 8192)? != SHUTDOWN_HOOK || present(&target.join("etc/uke-layout/request.json"))? {
            return Err("Existing shutdown RAM environment has unrecognized maintenance; it was preserved".into());
        }
        audit(target)?;
    } else {
        empty_target(target)?;
    }
    let previous = stage.path.join("previous");
    publish(target, &previous)?;
    stage.preserve = true;
    if let Err(error) = publish(&stage.path.join("tree"), target) {
        // If restoration also fails, keep the old environment in private staging.
        publish(&previous, target)?;
        stage.preserve = false;
        return Err(error);
    }
    Ok(())
}

pub(super) fn prepare(volume: &Volume) -> Result<(), String> {
    let supplies = Path::new("/sys/class/power_supply");
    power(supplies)?;
    trusted_directory(Path::new("/run"))?;
    let _maintenance = lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    let runtime = runtime_space()?;
    if statfs("/run")?.f_type != TMPFS_MAGIC || runtime.f_flag & libc::ST_NOEXEC != 0 {
        return Err("Executable tmpfs at /run is required for offline maintenance".into());
    }
    let _resize = lock(Path::new("/run/uke-control-resize.lock"), false)?;
    let target = Path::new(INITRAMFS);
    if !present(target)? {
        DirBuilder::new().mode(0o700).create(target).map_err(|_| "Cannot prepare shutdown directory")?;
    }
    trusted_directory(target)?;
    let path = target.join(REQUEST);
    let mut requested = Request::capture(volume)?;
    requested.confirmed = true;
    let replace_legacy_resize = if present(&path)? {
        let pending = Request::read(&path)?;
        pending.matches(&requested, pending.prepared)?;
        if pending.confirmed {
            requested.prepared = uptime()?;
            let temporary = target.join("etc/uke-resize-system.request.new");
            save(&temporary, &requested.encode(), 0o600)?;
            fs::rename(&temporary, &path).map_err(|_| "Cannot renew the resize request")?;
            println!("Resize preparation renewed after the power check. Reboot normally within ten minutes.");
            return Ok(());
        }
        true
    } else {
        empty_target(target)?;
        false
    };
    staging_budget(&runtime)?;
    let mut stage = Scratch::create()?;
    environment(&stage.path, &requested)?;
    power(supplies)?;
    requested.prepared = uptime()?;
    let tree = stage.path.join("tree");
    let request = tree.join(REQUEST);
    fs::remove_file(&request).map_err(|_| "Cannot replace the staged resize request")?;
    save(&request, &requested.encode(), 0o600)?;
    label(&tree)?;
    activate(&mut stage, target, replace_legacy_resize)?;
    println!("Offline resize prepared in RAM. No filesystem, GPT or boot partition was changed.\nA normal reboot within ten minutes will run checking and expansion before the next boot.\nDo not interrupt power during fsck/resize. After boot, verify with: sudo uke-control resize system --check");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_the_matching_bounded_resize_request() {
        let raw = "format=1\ndevice=8:42\nuuid=00112233445566778899aabbccddeeff\nboot=01234567-89ab-cdef-0123-456789abcdef\nbytes=1073741824\nbefore=536870912\nprepared=100\n";
        let request = Request::decode(raw).unwrap();
        assert_eq!(request.encode(), raw);
        assert!(!request.confirmed);
        let confirmed = Request::decode(&raw.replace("format=1", "format=2")).unwrap();
        assert!(confirmed.confirmed);
        assert!(confirmed.matches(&request, 100).is_ok());
        assert!(Request::decode(&format!("{raw}bytes=1\n")).is_err());
        assert!(request.matches(&request, 700).is_ok());
        assert!(request.matches(&request, 99).is_err());
        assert!(request.matches(&request, 701).is_err());
        let other = Request::decode(&raw.replace("8:42", "8:41")).unwrap();
        assert!(request.matches(&other, 100).is_err());
        assert!(unmounted("20 1 8:42 / / rw - f2fs /dev/test rw\n", "8:42").is_err());
        assert!(unmounted("20 1 0:1 / / rw - tmpfs tmpfs rw\n", "8:42").is_ok());
    }

    #[test]
    fn requires_explicit_terminal_confirmation() {
        assert!(confirm(&mut b"yes\n".as_slice(), true).unwrap());
        assert!(!confirm(&mut b"yes please\n".as_slice(), true).unwrap());
        assert!(confirm(&mut b"yes\n".as_slice(), false).is_err());
    }

    #[test]
    fn grows_only_a_matching_disposable_f2fs_image() {
        if std::env::var_os("UKE_RESIZE_TEST_F2FS").is_none() {
            return;
        }
        let path = std::env::temp_dir().join(format!("uke-f2fs-resize-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        let fixture = Scratch { path, preserve: false };
        let path = fixture.path.join("userdata.f2fs");
        let image = OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path).unwrap();
        image.set_len(256 << 20).unwrap();
        run("/usr/sbin/mkfs.f2fs", &[
            OsStr::new("-f"), OsStr::new("-t"), OsStr::new("0"), OsStr::new("-l"),
            OsStr::new("UKE_LINUX"), path.as_os_str(),
        ], None).unwrap();
        let first = header(&image, 1024).unwrap();
        let mut changed_identity = first;
        changed_identity[108] ^= 1;
        let grown = 384 << 20;
        image.set_len(grown).unwrap();
        assert!(matches!(expand(&image, path.as_os_str(), grown, &changed_identity), Err(Failure::Refused(_))));
        assert_eq!(header(&image, 1024).unwrap(), first);
        assert!(expand(&image, path.as_os_str(), grown, &first).is_ok());
        let after = header(&image, 1024).unwrap();
        let other = header(&image, 5120).unwrap();
        assert!(!geometry(&after, &other, grown).unwrap().growth_required);
        assert_eq!(after[108..], first[108..]);
        println!("PASS: Rust resize grew a disposable F2FS image and retained its identity");
    }
}
