// SPDX-License-Identifier: MIT

use super::{capabilities, executor, fastboot, native_tool, records, storage, wizard, worker};
use crate::{resize::maintenance, state};
use serde_json::{json, Value};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::{ffi::OsStrExt, fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt}};
use std::path::{Component, Path, PathBuf};

const ROOT: &str = "/run/initramfs";
const REQUEST: &str = "etc/uke-layout";
const TOOL: &str = "/usr/libexec/uke-control/layout-manager";
const SCHEMA: &str = "org.uke.control.layout.shutdown.v2";
const MAX_RAM: u64 = 128 << 20;
const OFFLINE_MOUNT: &CStr = c"/run/uke-layout-journal";
const HOOK: &[u8] = b"#!/bin/sh\n/usr/libexec/uke-control/layout-manager --offline\nwarn 'Uke layout maintenance stopped; no automatic retry'\npoweroff -f\nwhile :; do read -r _ </dev/console; done\n";

fn require(condition: bool, reason: &str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(reason.to_owned()) }
}

struct Scratch { path: PathBuf, published: bool }
impl Drop for Scratch { fn drop(&mut self) { if !self.published { let _ = fs::remove_dir_all(&self.path); } } }

impl Scratch {
    fn create() -> Result<Self, String> {
        let mut template = b"/run/uke-layout-stage-XXXXXX\0".to_vec();
        let dir = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
        require(!dir.is_null(), "Cannot allocate private RAM staging")?;
        let name = unsafe { CStr::from_ptr(dir) }.to_bytes();
        Ok(Self { path: PathBuf::from(OsStr::from_bytes(name)), published: false })
    }
}

fn ready(root: &Path) -> Result<Value, String> {
    let request_dir = records::trusted(&root.join(REQUEST))?;
    let data = records::load_sealed(&request_dir, "request.json")?;
    let now = worker::boot_ms()?;
    require(data["schema"] == SCHEMA && data["boot_id_sha256"] == worker::boot_id()?
        && data["expires_ms"].as_u64().is_some_and(|expiry| expiry >= now && expiry - now <= worker::MAX_AGE),
        "Shutdown request is stale or belongs to another boot")?;
    Ok(data)
}

pub(super) fn matches_pending(plan: &Value) -> Result<(), String> {
    let request = ready(Path::new(ROOT))?;
    require(request["plan_sha256"] == plan["sha256"], "The prepared shutdown task differs from the approved layout")
}

fn setup(stage: &Path, request: &Path) -> Result<PathBuf, String> {
    let empty = stage.join("empty");
    let tree = stage.join("tree");
    let hook = stage.join("hook");
    let archive = stage.join("layout.cpio");
    fs::create_dir(&empty).and_then(|_| fs::create_dir(&tree)).map_err(|_| "Cannot create private maintenance staging directories")?;
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o755).custom_flags(libc::O_NOFOLLOW)
        .open(&hook).map_err(|_| "Cannot create shutdown maintenance hook")?;
    file.write_all(HOOK).and_then(|()| file.sync_all()).map_err(|_| "Cannot synchronize shutdown maintenance hook")?;
    let mut files = vec![OsString::from(TOOL)];
    for tool in ["dmsetup", "wipefs", "resize2fs", "resize.f2fs", "xfs_growfs", "blkid"] {
        if let Some(path) = native_tool(tool) { files.push(path.into_os_string()); }
    }
    for formatter in capabilities().iter().filter(|row| row["available"] == true) {
        for key in ["formatter", "checker"] {
            let name = formatter[key].as_str().and_then(|name| Path::new(name).file_name()?.to_str()).ok_or("Invalid native layout tool")?;
            let path = native_tool(name).ok_or("Filesystem tool disappeared while staging")?;
            files.push(path.into_os_string());
        }
    }
    files.sort_unstable();
    files.dedup();
    let files = files.join(OsStr::new(" "));
    let args: Vec<_> = ["--conf", "/dev/null", "--confdir"].iter().map(OsStr::new).chain([empty.as_os_str(), OsStr::new("--tmpdir"), stage.as_os_str()])
        .chain(["--no-kernel", "--no-hostonly", "--no-hostonly-cmdline", "--no-hostonly-default-device", "--no-early-microcode", "--no-compress",
            "--modules", "base shutdown", "--install"].iter().map(OsStr::new))
        .chain([files.as_os_str(), OsStr::new("--include"), request.as_os_str(), OsStr::new("/etc/uke-layout/request.json"),
            OsStr::new("--include"), hook.as_os_str(), OsStr::new("/var/lib/dracut/hooks/shutdown/90-uke-layout.sh"), archive.as_os_str()]).collect();
    maintenance::run("/usr/bin/dracut", &args, None)?;
    require(fs::metadata(&archive).map_err(|_| "Missing layout maintenance archive")?.len() <= MAX_RAM, "Layout maintenance archive exceeds 128 MiB")?;
    maintenance::run("/usr/bin/lsinitrd", &[OsStr::new("--unpack"), archive.as_os_str()], Some(&tree))?;
    fs::set_permissions(tree.join(REQUEST), Permissions::from_mode(0o700)).map_err(|_| "Cannot protect RAM request directory")?;
    maintenance::audit_ram(&tree, &["usr/libexec/uke-control/layout-manager"])?;
    Ok(tree)
}

fn request(consent: &Value, stage: &Path) -> Value {
    json!({"schema": SCHEMA, "plan_sha256": consent["plan_sha256"], "boot_id_sha256": consent["boot_id_sha256"],
        "expires_ms": consent["expires_ms"], "journal": consent["journal"], "consent_sha256": consent["sha256"], "stage": stage})
}

pub(super) fn prepare(job: &Path, digest: &str) -> Result<(), String> {
    state::require_root()?;
    let _maintenance = maintenance::lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    let _layout = maintenance::lock(Path::new("/run/uke-control-layout.lock"), true)?;
    let directory = records::trusted(job)?;
    let plan = records::load_sealed(&directory, "plan.json")?;
    let mut consent = records::load_sealed(&directory, "consent.json")?;
    worker::authorization(&plan, &consent, digest, &worker::boot_id()?, worker::boot_ms()?)?;
    require(plan["route"] == "shutdown" && plan["finish"] == "fastboot" && !records::present(&directory, "state.json")?,
        "Shutdown layout is unapproved or already started")?;
    let storage = storage::open()?;
    let actual = storage::external_journal(job, &directory, &storage.identity)?;
    require(actual == consent["journal"] && storage.identity["unit_identity_sha256"] == plan["target_identity"]["unit_identity_sha256"],
        "External journal or UFS target identity changed")?;
    wizard::power()?;
    maintenance::inactive_watchdogs(Path::new("/sys/class/watchdog"))?;
    require(fastboot(), "Bound bootloader restart support is required")?;
    let ram = maintenance::runtime_space()?;
    require(maintenance::statfs("/run")?.f_type == libc::TMPFS_MAGIC && ram.f_flag & libc::ST_NOEXEC == 0,
        "Executable native tmpfs at /run is required")?;
    maintenance::staging_budget(&ram)?;
    let target = Path::new(ROOT);
    match fs::symlink_metadata(target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            DirBuilder::new().mode(0o700).create(target).map_err(|_| "Cannot prepare shutdown directory")?;
        }
        Err(_) => return Err("Cannot inspect existing shutdown directory".into()),
        Ok(_) => {}
    }
    let metadata = fs::symlink_metadata(target).map_err(|_| "Cannot inspect existing shutdown directory")?;
    require(metadata.is_dir() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0, "Untrusted existing shutdown directory")?;
    for name in ["shutdown", "bin/sh", ".need_shutdown", "etc/uke-layout/request.json", "etc/uke-resize-system.request"] {
        match fs::symlink_metadata(target.join(name)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            _ => return Err("An existing shutdown environment is preserved".into()),
        }
    }
    executor::utility("modprobe", &[OsStr::new("dm_mod")], None)?;
    if plan["preserve_userdata"] == true {
        let fs = plan["userdata_filesystem"].as_str().filter(|name| matches!(*name, "ext4" | "f2fs" | "btrfs" | "xfs"))
            .ok_or("Invalid preservation filesystem module")?;
        executor::utility("modprobe", &[OsStr::new(fs)], None)?;
    }
    let mut stage = Scratch::create()?;
    let stage_fd = records::trusted(&stage.path)?;
    records::save_sealed(&stage_fd, "request.json", request(&consent, &stage.path))?;
    let tree = setup(&stage.path, &stage.path.join("request.json"))?;
    wizard::power()?;
    worker::authorization(&plan, &consent, digest, &worker::boot_id()?, worker::boot_ms()?)?;
    consent["expires_ms"] = worker::boot_ms()?.checked_add(worker::MAX_AGE).ok_or("Layout lease overflow")?.into();
    consent = records::replace_sealed(&directory, "consent.json", consent)?;
    let request_dir = records::trusted(&tree.join(REQUEST))?;
    records::replace_sealed(&request_dir, "request.json", request(&consent, &stage.path))?;
    maintenance::label(&tree)?;
    require(ready(&tree)?["plan_sha256"] == plan["sha256"], "Prepared shutdown layout failed readback")?;
    let previous = stage.path.join("previous");
    maintenance::publish(target, &previous)?;
    stage.published = true;
    if let Err(error) = maintenance::publish(&tree, target) {
        maintenance::publish(&previous, target)?;
        stage.published = false;
        return Err(error);
    }
    println!("One shutdown layout operation is ready.");
    Ok(())
}

pub(super) fn withdraw(plan: &Value) -> Result<(), String> {
    let _maintenance = maintenance::lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    let target = Path::new(ROOT);
    let request = ready(target)?;
    require(request["plan_sha256"] == plan["sha256"], "A different shutdown operation is preserved")?;
    let stage = request["stage"].as_str().map(Path::new).ok_or("Invalid RAM staging locator")?;
    require(stage.parent() == Some(Path::new("/run")) && stage.file_name().and_then(OsStr::to_str).is_some_and(|name| name.starts_with("uke-layout-stage-")),
        "Invalid RAM staging locator")?;
    records::trusted(stage)?;
    let withdrawn = stage.join("withdrawn");
    maintenance::publish(target, &withdrawn)?;
    if let Err(error) = maintenance::publish(&stage.join("previous"), target) {
        maintenance::publish(&withdrawn, target)?;
        return Err(error);
    }
    Ok(())
}

fn safe_relative(value: &Value) -> Result<&Path, String> {
    let path = value.as_str().map(Path::new).ok_or("Invalid external journal locator")?;
    require(!path.as_os_str().is_empty() && path.as_os_str().as_bytes().len() <= 4096
        && path.components().all(|component| matches!(component, Component::Normal(_))), "Invalid external journal locator")?;
    Ok(path)
}

fn run_offline() -> Result<(), String> {
    let request = ready(Path::new("/"))?;
    maintenance::inactive_watchdogs(Path::new("/sys/class/watchdog"))?;
    wizard::power()?;
    let storage = storage::open()?;
    let locator = &request["journal"];
    let relative = safe_relative(&locator["relative"])?;
    let source = storage::offline_journal(locator, &storage.identity)?;
    let source = CString::new(source.as_os_str().as_bytes()).map_err(|_| "Invalid approved journal device path")?;
    let kind = CString::new(locator["filesystem"].as_str().ok_or("Missing approved external journal format")?)
        .map_err(|_| "Invalid external journal format")?;
    let mount = Path::new(OsStr::from_bytes(OFFLINE_MOUNT.to_bytes()));
    state::private_directory(mount)?;
    require(unsafe { libc::mount(source.as_ptr(), OFFLINE_MOUNT.as_ptr(), kind.as_ptr(), libc::MS_NODEV | libc::MS_NOSUID | libc::MS_NOEXEC,
        std::ptr::null()) } == 0, "Cannot mount durable journal after oldroot unmount")?;
    let result = (|| {
        let job = mount.join(relative);
        let directory = records::trusted(&job)?;
        let consent = records::load_sealed(&directory, "consent.json")?;
        require(consent["plan_sha256"] == request["plan_sha256"], "Durable and RAM confirmations differ")?;
        let digest = request["consent_sha256"].as_str().ok_or("Missing sealed consent digest")?;
        worker::run(&job, digest, true)
    })();
    unsafe { libc::sync(); }
    require(unsafe { libc::umount(OFFLINE_MOUNT.as_ptr()) } == 0, "Cannot release durable journal")?;
    result
}

pub(super) fn offline() -> Result<(), String> {
    state::require_root()?;
    require(maintenance::statfs("/")?.f_type == libc::TMPFS_MAGIC && Path::new("/usr/lib/initrd-release").is_file(),
        "Layout work requires the shutdown RAM root")?;
    let result = run_offline();
    if let Err(error) = &result { eprintln!("Uke layout stopped: {error}\nRetain the external journal. No automatic retry."); }
    unsafe { libc::sync(); }
    if fastboot() {
        const RESTART2: libc::c_int = 0xa1b2_c3d4u32 as libc::c_int;
        unsafe { libc::syscall(libc::SYS_reboot, 0xfee1_deadu32, 672_274_793u32, RESTART2, c"bootloader".as_ptr()); }
    }
    unsafe { libc::reboot(libc::RB_POWER_OFF); }
    result.and(Err("Bootloader restart returned unexpectedly".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_request_paths_are_relative_and_cannot_escape_the_mounted_journal() {
        assert_eq!(safe_relative(&json!("jobs/layout-123")).unwrap(), Path::new("jobs/layout-123"));
        for path in ["", "/private/jobs", "..", "jobs/../other", "."] {
            assert!(safe_relative(&json!(path)).is_err());
        }
    }
}
