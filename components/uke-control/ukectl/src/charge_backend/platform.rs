// SPDX-License-Identifier: MIT

use std::ffi::{CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::battery_provider::verified_provider;
use crate::monotonic_ns;
use crate::sha256::sha256;

use super::records::{Context, State};
use super::session::{Io, IoResult};
use super::Stamp;

const RUNTIME: &str = "/run/uke-charge-control";
const NIGHT_HOLD: &CStr = c"night-hold.json";
const NIGHT_FAST: &CStr = c"night-wired-recharge.json";
const NIGHT_HISTORY: &CStr = c"history.json";
const NIGHT_HISTORY_DIRECTORY: &str = "/var/lib/uke-charge-night";

pub(super) const PROFILE: &str = "/etc/uke-battery/control-profile.json";
pub(super) const IDENTITY: &str = "/run/uke-battery/control-identity.json";

// Global 3.0.304.0 on O82, used by the verified OEM paired SOC command.
const MANUAL_PAIR_FIRMWARE: [(&str, u64, &str); 6] = [
    ("adsp.mdt", 8044, "d8bf5e1f1c7795f766f22046c2d77f81f334d0035a9a494ae9d9c281bd2a6a59"),
    ("adsp.b17", 4074660, "40c935b528e1d4a5df11ee3f889b6395f96004bc69e7dbc6bb66589dd61c9563"),
    ("adsp_dtb.mdt", 4044, "893ae87ac9b208ecd9aa4e3f7c6ee0c660487fe89e3a3d383cc2caa2e2812e04"),
    ("adsp_dtb.b00", 148, "d40b10067ecbfc6b05c63083da74a0942c3b2ddabffdefb94c55b9533aebe8b3"),
    ("adsp_dtb.b01", 109280, "ad20a9d5b1f070ad6ea813ce4722d9e617c6157d6c6fd2f63b555d0fbea5510d"),
    ("adsp_dtb.b02", 3896, "5ae252027607478dd9e9e86088c6fd1b01f941ac8a460cbf44de6d05cb4ec849"),
];

pub(super) fn verify_o82_charging_firmware() -> IoResult<()> {
    let loader_override = Path::new("/sys/module/firmware_class/parameters/path");
    if !String::from_utf8_lossy(&read_file(loader_override)?).trim().is_empty() {
        return Err("charging_firmware_search_path_overridden".into());
    }
    let processors = fs::read_dir("/sys/class/remoteproc").map_err(|_| "charging_adsp_unavailable")?;
    let mut running_adsp = false;
    for (index, processor) in processors.enumerate() {
        if index >= 32 { return Err("charging_adsp_unavailable".into()); }
        let path = processor.map_err(|_| "charging_adsp_unavailable")?.path();
        if read_file(&path.join("firmware")).as_deref() != Ok(b"adsp.mdt\n".as_slice()) { continue; }
        if running_adsp || read_file(&path.join("state"))?.as_slice() != b"running\n" {
            return Err("charging_adsp_unavailable".into());
        }
        running_adsp = true;
    }
    if !running_adsp { return Err("charging_adsp_unavailable".into()); }

    let root = Path::new("/usr/lib/firmware");
    for (name, length, expected) in MANUAL_PAIR_FIRMWARE {
        let path = root.join(name).canonicalize().map_err(|_| "charging_firmware_unavailable")?;
        if !path.starts_with(root) { return Err("charging_firmware_untrusted".into()); }
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
            .map_err(|_| "charging_firmware_unavailable")?;
        let attrs = file.metadata().map_err(|_| "charging_firmware_unavailable")?;
        if !attrs.is_file() || attrs.uid() != 0 || attrs.mode() & 0o022 != 0 || attrs.len() != length {
            return Err("charging_firmware_untrusted".into());
        }
        let mut bytes = Vec::with_capacity(length as usize);
        file.take(length + 1).read_to_end(&mut bytes).map_err(|_| "charging_firmware_unavailable")?;
        if bytes.len() as u64 != length || sha256(&bytes)? != expected {
            return Err("charging_firmware_unmatched".into());
        }
    }
    Ok(())
}

fn errno(error: io::Error) -> i32 {
    error.raw_os_error().unwrap_or(libc::EIO)
}

fn open_at(directory: &File, name: &CStr, flags: libc::c_int, mode: libc::mode_t) -> io::Result<File> {
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW, mode) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn directory(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)
}

fn read_bounded(file: File, field: &str, limit: u64) -> IoResult<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)
        .map_err(|error| format!("control_metadata_read_failed_{field}_errno_{}", errno(error)))?;
    if bytes.len() as u64 > limit { return Err("control_metadata_too_large".into()); }
    Ok(bytes)
}

fn read(file: File, field: &str) -> IoResult<Vec<u8>> {
    read_bounded(file, field, 4096)
}


pub(super) fn read_file(path: &Path) -> IoResult<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
        .map_err(|error| format!("control_metadata_unavailable_errno_{}", errno(error)))?;
    read(file, "file")
}

pub(super) fn now() -> IoResult<u64> {
    monotonic_ns(libc::CLOCK_BOOTTIME).map_err(|_| "control_clock_unavailable".into())
}

fn store_once(bytes: &[u8], write: impl FnOnce(&[u8]) -> io::Result<usize>) -> IoResult<()> {
    match write(bytes) {
        Ok(length) if length == bytes.len() => Ok(()),
        Ok(length) => Err(format!("control_store_short_no_retry_bytes_{length}")),
        Err(error) => Err(format!("control_store_failed_no_retry_errno_{}", errno(error))),
    }
}

pub(super) struct Sysfs(File);

impl Sysfs {
    pub(super) fn open() -> IoResult<Self> {
        Self::open_at_root(Path::new("/sys"))
    }

    fn open_at_root(root: &Path) -> IoResult<Self> {
        let supplies = root.join("class/power_supply");
        let provider = verified_provider(&supplies.join("qcom-battmgr-bat"), root)
            .filter(|path| path.starts_with(root.join("devices")) && path != &root.join("devices"))
            .ok_or("control_provider_unverified")?;
        if verified_provider(&supplies.join("qcom-battmgr-usb"), root).as_ref() != Some(&provider) {
            return Err("control_provider_unverified".into());
        }
        let compatible = read_file(&root.join("firmware/devicetree/base/compatible"))?;
        if !compatible.split(|byte| *byte == 0).any(|token| token == b"xiaomi,uke") {
            return Err("control_device_mismatch".into());
        }
        directory(&provider).map(Self).map_err(|_| "control_provider_unavailable".into())
    }

    pub(super) fn optional(&self, name: &CStr) -> IoResult<Option<String>> {
        let field = name.to_string_lossy();
        let file = match open_at(&self.0, name, libc::O_RDONLY, 0) {
            Ok(file) => file,
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
            Err(error) => return Err(format!("control_backend_unavailable_{field}_errno_{}", errno(error))),
        };
        let bytes = read(file, &field)?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub(super) fn screen_event_file(&self) -> IoResult<File> {
        open_at(&self.0, c"uke_charge_screen", libc::O_RDONLY, 0)
            .map_err(|_| "night_screen_observation_unavailable".into())
    }

    pub(super) fn attribute(&self, name: &CStr) -> IoResult<String> {
        self.optional(name)?.ok_or_else(|| format!("control_backend_unavailable_{}_errno_{}", name.to_string_lossy(), libc::ENOENT))
    }

    pub(super) fn has_attribute(&self, name: &CStr) -> bool {
        open_at(&self.0, name, libc::O_PATH, 0)
            .and_then(|file| file.metadata()).is_ok_and(|metadata| metadata.is_file())
    }

    pub(super) fn input_disconnected(&self) -> bool {
        self.attribute(c"power_supply/qcom-battmgr-usb/online")
            .is_ok_and(|online| online == "0\n")
    }

    pub(super) fn context(&mut self) -> IoResult<Context> {
        let state = self.state()?;
        let boottime_ns = now()?;
        let transport = self.attribute(c"uke_battmgr_state")?;
        if !transport_admitted(&transport, state.stamp) {
            return Err("control_transport_not_admitted".into());
        }
        let mut kernel = MaybeUninit::<libc::utsname>::uninit();
        if unsafe { libc::uname(kernel.as_mut_ptr()) } != 0 {
            return Err("control_kernel_identity_unavailable".into());
        }
        let kernel = unsafe { kernel.assume_init() };
        let kernel_release = unsafe { CStr::from_ptr(kernel.release.as_ptr()) }.to_string_lossy().into_owned();
        let boot_id = read_file(Path::new("/proc/sys/kernel/random/boot_id"))?;
        let boot_id = String::from_utf8_lossy(&boot_id).trim_end_matches(['\n', '\r']).to_owned();
        Ok(Context { provider_verified: true, state, boottime_ns, kernel_release, boot_id })
    }
}

fn transport_admitted(input: &str, stamp: Stamp) -> bool {
    let mut fields = input.split_ascii_whitespace();
    let mut header = [0u32; 8];
    for number in &mut header {
        let Some(value) = fields.next().and_then(|field| field.parse().ok()) else { return false; };
        *number = value;
    }
    if header != [1, stamp.generation, stamp.firmware, stamp.source, 1, 0, 0, 0] || stamp.instance == 0 {
        return false;
    }
    fields.next().and_then(|field| field.parse::<i32>().ok()).is_some()
        && fields.next().and_then(|field| field.parse::<u32>().ok()).is_some()
        && fields.next().and_then(|field| field.parse::<u64>().ok()).is_some()
        && fields.next().and_then(|field| field.parse::<u64>().ok()) == Some(stamp.instance)
        && fields.next().is_none()
}

impl Io for Sysfs {
    fn state(&mut self) -> IoResult<State> {
        State::parse(&self.attribute(c"uke_charge_state")?).map_err(str::to_owned)
    }

    fn write(&mut self, name: &'static str, value: &str) -> IoResult<()> {
        let attribute = match name {
            "uke_charge_lease" => c"uke_charge_lease",
            "uke_charge_thresholds" => c"uke_charge_thresholds",
            "uke_charge_manual_pair" => c"uke_charge_manual_pair",
            "uke_charge_night_mode" => c"uke_charge_night_mode",
            "uke_charge_refresh" => c"uke_charge_refresh",
            "uke_charge_enable_existing_cap" => c"uke_charge_enable_existing_cap",
            "uke_charge_apply_existing_cap" => c"uke_charge_apply_existing_cap",
            "uke_charge_apply_existing_cap_online" => c"uke_charge_apply_existing_cap_online",
            "uke_charge_current_profile" => c"uke_charge_current_profile",
            "uke_charge_current_ua" => c"uke_charge_current_ua",
            "uke_charge_moisture_enable" => c"uke_charge_moisture_enable",
            "uke_charge_wet_guard" => c"uke_charge_wet_guard",
            _ => return Err("control_attribute_forbidden".into()),
        };
        let mut file = open_at(&self.0, attribute, libc::O_WRONLY, 0)
            .map_err(|error| format!("control_attribute_not_writable_errno_{}", errno(error)))?;
        // A sysfs store can reach firmware even when write returns an error.
        store_once(value.as_bytes(), |data| file.write(data))
    }
}

fn trusted_directory(path: &Path, kind: &str) -> IoResult<File> {
    let file = directory(path).map_err(|_| format!("{kind}_directory_untrusted"))?;
    let attrs = file.metadata().map_err(|_| format!("{kind}_directory_untrusted"))?;
    if attrs.uid() != 0 || attrs.mode() & 0o022 != 0 {
        return Err(format!("{kind}_directory_untrusted"));
    }
    Ok(file)
}

fn create_directory(path: &Path, error: &str) -> IoResult<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(error.into()),
    }
}

fn runtime_directory() -> IoResult<File> {
    let path = Path::new(RUNTIME);
    create_directory(path, "control_lock_directory_failed")?;
    trusted_directory(path, "control_lock")
}

fn read_private(dir: &File, name: &CStr, label: &str, limit: u64) -> IoResult<Option<Vec<u8>>> {
    let untrusted = || format!("{label}_file_untrusted");
    let file = match open_at(dir, name, libc::O_RDONLY | libc::O_NONBLOCK, 0) {
        Ok(file) => file,
        Err(error) if error.raw_os_error() == Some(libc::ENOENT) => return Ok(None),
        Err(_) => return Err(untrusted()),
    };
    let attrs = file.metadata().map_err(|_| untrusted())?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.mode() & 0o077 != 0 {
        return Err(untrusted());
    }
    read_bounded(file, label, limit).map(Some)
}

pub(super) fn night_hold() -> IoResult<Option<Vec<u8>>> {
    read_private(&runtime_directory()?, NIGHT_HOLD, "night_hold", 4096)
}

pub(super) fn night_fast() -> IoResult<Option<Vec<u8>>> {
    read_private(&runtime_directory()?, NIGHT_FAST, "night_wired_recharge", 1024)
}

pub(super) fn set_night_fast(bytes: &[u8]) -> IoResult<()> {
    let dir = runtime_directory()?;
    let temporary = CString::new(format!(".night-wired-recharge.json-{}", std::process::id())).unwrap();
    publish(&dir, NIGHT_FAST, &temporary, bytes)
        .map_err(|_| "night_wired_recharge_commit_failed".into())
}

fn night_history_directory() -> IoResult<File> {
    trusted_directory(Path::new(NIGHT_HISTORY_DIRECTORY), "night_history")
}

pub(super) fn night_history() -> IoResult<Option<Vec<u8>>> {
    read_private(&night_history_directory()?, NIGHT_HISTORY, "night_history", 8192)
}

pub(super) fn set_night_history(bytes: &[u8]) -> IoResult<()> {
    let temporary = CString::new(format!(".history.json-{}", std::process::id())).unwrap();
    publish(&night_history_directory()?, NIGHT_HISTORY, &temporary, bytes)
        .map_err(|_| "night_history_commit_failed".into())
}

pub(super) fn set_night_hold(bytes: &[u8]) -> IoResult<()> {
    let dir = runtime_directory()?;
    let temporary = CString::new(format!(".night-hold.json-{}", std::process::id())).unwrap();
    publish(&dir, NIGHT_HOLD, &temporary, bytes).map_err(|_| "night_hold_commit_failed".into())
}

pub(super) fn remove_night_hold() -> IoResult<()> {
    remove_night_record(NIGHT_HOLD, "night_hold_remove_failed")
}

pub(super) fn remove_night_fast() -> IoResult<()> {
    remove_night_record(NIGHT_FAST, "night_wired_recharge_remove_failed")
}

fn remove_night_record(name: &CStr, failure: &'static str) -> IoResult<()> {
    let dir = runtime_directory()?;
    if unsafe { libc::unlinkat(dir.as_raw_fd(), name.as_ptr(), 0) } == 0
        || io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT)
    {
        return Ok(());
    }
    Err(failure.into())
}

pub(super) fn lock(policy: bool) -> IoResult<File> {
    let dir = runtime_directory()?;
    let name = if policy { c"policy.lock" } else { c"owner.lock" };
    let file = open_at(&dir, name, libc::O_RDWR | libc::O_CREAT, 0o600).map_err(|_| "control_lock_file_untrusted")?;
    let attrs = file.metadata().map_err(|_| "control_lock_file_untrusted")?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.mode() & 0o077 != 0 {
        return Err("control_lock_file_untrusted".into());
    }
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err("control_operation_busy".into());
    }
    Ok(file)
}

pub(super) fn write_identity(bytes: &[u8]) -> IoResult<()> {
    if !(2..=32768).contains(&bytes.len()) || bytes.contains(&0) {
        return Err("identity_output_invalid".into());
    }
    let path = Path::new("/run/uke-battery");
    create_directory(path, "identity_directory_create_failed")?;
    let dir = trusted_directory(path, "identity")?;
    let temporary = CString::new(format!(".control-identity.json-{}", std::process::id())).unwrap();
    publish(&dir, c"control-identity.json", &temporary, bytes)
}

fn publish(dir: &File, name: &CStr, temporary: &CStr, bytes: &[u8]) -> IoResult<()> {
    let fd = dir.as_raw_fd();
    let mut file = open_at(dir, temporary, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)
        .map_err(|_| "identity_create_failed")?;
    let commit = || -> IoResult<()> {
        file.write_all(bytes).map_err(|_| "identity_write_failed")?;
        file.sync_all().map_err(|_| "identity_sync_failed")?;
        let raw = file.into_raw_fd();
        if unsafe { libc::close(raw) } != 0 { return Err("identity_close_failed".into()); }
        if unsafe { libc::renameat(fd, temporary.as_ptr(), fd, name.as_ptr()) } != 0 || dir.sync_all().is_err() {
            return Err("identity_commit_failed".into());
        }
        Ok(())
    };
    let result = commit();
    if result.is_err() { unsafe { libc::unlinkat(fd, temporary.as_ptr(), 0); } }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charge_backend::profile::tests::Scratch;
    use std::os::unix::fs::symlink;

    #[test]
    fn transport_needs_quiescent_bound_epochs_and_a_complete_record() {
        let stamp = Stamp { instance: 9, generation: 4, firmware: 8, source: 7 };
        assert!(transport_admitted("1 4 8 7 1 0 0 0 -22 6 50 9\n", stamp));
        for invalid in [
            "1 4 8 7 0 0 0 0 -22 6 50 9", "1 4 8 7 1 1 0 0 -22 6 50 9",
            "1 4 8 7 1 0 1 0 -22 6 50 9", "1 4 8 7 1 0 0 1 -22 6 50 9",
            "1 4 9 7 1 0 0 0 -22 6 50 9", "1 4 8 7 1 0 0 0 -22 6 50 10",
            "1 4 8 7 1 0 0 0 -22 6 50", "1 4 8 7 1 0 0 0 -22 6 50 9 1",
        ] {
            assert!(!transport_admitted(invalid, stamp), "{invalid}");
        }
    }

    #[test]
    fn pins_one_bound_provider_for_battery_usb_and_exact_device_identity() {
        let scratch = Scratch::new();
        let root = &scratch.0;
        let provider = root.join("devices/expected-provider");
        let foreign = root.join("devices/foreign-provider");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let battery = root.join("class/power_supply/qcom-battmgr-bat");
        let usb = root.join("class/power_supply/qcom-battmgr-usb");
        let board = root.join("firmware/devicetree/base");
        for path in [&provider, &foreign, &driver, &battery, &usb, &board] {
            fs::create_dir_all(path).unwrap();
        }
        symlink(&driver, provider.join("driver")).unwrap();
        symlink(&driver, foreign.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&foreign, usb.join("device")).unwrap();
        assert_eq!(Sysfs::open_at_root(root).err().as_deref(), Some("control_provider_unverified"));
        fs::remove_file(usb.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        fs::write(board.join("compatible"), b"xiaomi,ukec\0qcom,sm7675\0").unwrap();
        assert_eq!(Sysfs::open_at_root(root).err().as_deref(), Some("control_device_mismatch"));
        fs::write(board.join("compatible"), b"qcom,sm7675\0xiaomi,uke\0").unwrap();
        let mut sysfs = Sysfs::open_at_root(root).unwrap();
        assert!(sysfs.optional(c"missing").unwrap().is_none());
        fs::write(provider.join("fixture"), b"sample\n").unwrap();
        symlink(provider.join("fixture"), provider.join("outside")).unwrap();
        assert_eq!(sysfs.attribute(c"fixture").unwrap(), "sample\n");
        assert!(sysfs.attribute(c"outside").unwrap_err().contains("errno_"));
        assert_eq!(sysfs.write("fixture", "unexpected").err().as_deref(), Some("control_attribute_forbidden"));

        let input = provider.join("power_supply/qcom-battmgr-usb");
        assert!(!sysfs.input_disconnected());
        fs::create_dir_all(&input).unwrap();
        for (record, disconnected) in [(b"0\n".as_slice(), true), (b"1\n", false), (b"invalid\n", false)] {
            fs::write(input.join("online"), record).unwrap();
            assert_eq!(sysfs.input_disconnected(), disconnected);
        }
    }

    #[test]
    fn short_or_interrupted_firmware_store_is_issued_only_once() {
        let mut calls = 0;
        let error = store_once(b"1\n", |_| { calls += 1; Err(io::Error::from_raw_os_error(libc::EINTR)) });
        assert_eq!(calls, 1);
        assert_eq!(error.err().as_deref(), Some("control_store_failed_no_retry_errno_4"));
        assert_eq!(store_once(b"1\n", |_| Ok(1)).err().as_deref(), Some("control_store_short_no_retry_bytes_1"));
        assert!(store_once(b"1\n", |data| Ok(data.len())).is_ok());
    }
}
