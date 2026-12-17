// SPDX-License-Identifier: MIT

use crate::hardware::{factory_icc_valid, internal_connector, profile_readback};
use crate::display_balance::{self, WhiteBalance};
use crate::setting_actions::{Launch, Outcome};
use crate::task_io::{capture, exit_status, OutputLimit, Worker};
use std::ffi::{c_char, CStr, OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;
use tokio::process::Command;

const MAX_ICC: usize = 4 * 1024 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const DESKTOP_TIMEOUT: Duration = Duration::from_secs(15);
const WET_TOUCH_TIMEOUT: Duration = Duration::from_secs(90);

#[no_mangle]
pub extern "C" fn uke_qt_display_white_balance() -> i32 {
    display_balance::fitted().and_then(|()| display_balance::current())
        .map_or(-1, WhiteBalance::frontend_value)
}

/// # Safety
/// The value points to its stated number of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_display_white_balance_start(value: *const u8, size: usize) -> Launch {
    if value.is_null() || size > 16 || uke_qt_display_white_balance() < 0 {
        return Launch::refused();
    }
    let Ok(value) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(value, size) }) else {
        return Launch::refused();
    };
    let Ok(settings) = WhiteBalance::parse(value) else {
        return Launch::refused();
    };
    Launch::start("uke-display-white-balance", async move {
        let mut command = Command::new("/usr/bin/pkexec");
        command.arg("/usr/libexec/uke-control-qt/display-white-balance").arg(settings.argument());
        applied(command, WET_TOUCH_TIMEOUT).await
    })
}

#[derive(Clone, Copy)]
enum Profile {
    Edid = 1,
    Srgb = 2,
    P3 = 4,
}

impl Profile {
    fn parse(name: &[u8]) -> Option<Self> {
        match name {
            b"edid" => Some(Self::Edid),
            b"factory-srgb" => Some(Self::Srgb),
            b"factory-p3" => Some(Self::P3),
            _ => None,
        }
    }

    fn files(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Edid => None,
            Self::Srgb => Some(("factory_icc", "factory-srgb.icc")),
            Self::P3 => Some(("factory_icc_p3_d65", "factory-p3.icc")),
        }
    }
}

fn read(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(limit as u64).read_to_end(&mut data)?;
    Ok(data)
}

fn attribute(path: &Path, expected: &[u8]) -> bool {
    read(path, 64).is_ok_and(|bytes| bytes.trim_ascii() == expected)
}

fn fitted_panel(sys: &Path, connector: &str) -> Option<(PathBuf, u32)> {
    if !internal_connector(connector)
        || !attribute(&sys.join("module/panel_xiaomi_o82/parameters/ambient_white_balance"), b"Y")
    {
        return None;
    }
    let mut fitted = None;
    for entry in fs::read_dir(sys.join("bus/mipi-dsi/devices")).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        if path.is_dir() && path.join("factory_color_profile").exists() {
            if fitted.is_some() {
                return None;
            }
            fitted = Some(path);
        }
    }
    let panel = fitted?;
    let mut offered = Profile::Edid as u32;
    if attribute(&panel.join("factory_color_profile"), b"O82 Factory sRGB D65") {
        offered |= Profile::Srgb as u32;
    }
    if attribute(&panel.join("factory_color_profile_p3_d65"), b"O82 Factory Display P3 D65") {
        offered |= Profile::P3 as u32;
    }
    Some((panel, offered))
}

fn stored_profile(home: &Path, name: &str) -> Option<PathBuf> {
    home.is_absolute().then(|| home.join("display").join(name))
}

fn matches_private_copy(path: &Path, data: &[u8]) -> bool {
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|metadata| {
        metadata.is_file() && metadata.uid() == unsafe { libc::geteuid() }
            && metadata.mode() & 0o777 == 0o600 && metadata.len() == data.len() as u64
    }) {
        return false;
    }
    let mut stored = Vec::new();
    file.take(data.len() as u64 + 1).read_to_end(&mut stored).is_ok() && stored == data
}

fn retain_profile(panel: &Path, home: &Path, profile: Profile) -> io::Result<PathBuf> {
    let (attribute, name) = profile.files().ok_or(io::ErrorKind::InvalidInput)?;
    let path = stored_profile(home, name).ok_or(io::ErrorKind::NotFound)?;
    let data = read(&panel.join(attribute), MAX_ICC + 1)?;
    if !factory_icc_valid(&data) {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    if matches_private_copy(&path, &data) {
        return Ok(path);
    }
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let mut temporary = parent.join(".factory-profile.XXXXXX").as_os_str().as_bytes().to_vec();
    if temporary.contains(&0) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    temporary.push(0);
    // mkostemp chooses a unique file in the destination directory with mode 0600.
    let fd = unsafe { libc::mkostemp(temporary.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let temporary = Path::new(OsStr::from_bytes(&temporary[..temporary.len() - 1]));
    let mut file = unsafe { File::from_raw_fd(fd) };
    let result = file.set_permissions(fs::Permissions::from_mode(0o600))
        .and_then(|()| file.write_all(&data)).and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(temporary, &path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map(|()| path)
}

fn kscreen() -> Command {
    let mut command = Command::new("/usr/bin/kscreen-doctor");
    command.env("QT_QPA_PLATFORM", "wayland").env("LC_ALL", "C");
    command
}

fn profile_command(connector: &str, path: Option<&Path>) -> Command {
    let mut command = kscreen();
    let output = format!("output.{connector}.");
    if let Some(path) = path {
        let mut argument = OsString::from(format!("{output}iccprofile."));
        argument.push(path);
        command.arg(argument).arg(format!("{output}colorProfileSource.ICC"));
    } else {
        command.arg(format!("{output}colorProfileSource.EDID"));
    }
    command
}

pub(crate) async fn applied(command: Command, timeout: Duration) -> Outcome {
    if exit_status(command, Some(timeout)).await.is_ok_and(|status| status.success()) {
        Outcome::Confirmed
    } else {
        Outcome::Failed
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum ProfileResult {
    Pending,
    Unknown,
    Edid,
    Srgb,
    P3,
}

async fn query(command: Command, connector: &str, home: &Path, timeout: Duration) -> ProfileResult {
    let Ok(Ok(reply)) = tokio::time::timeout(timeout, capture(command, OutputLimit::Reject(256 * 1024))).await else {
        return ProfileResult::Unknown;
    };
    if !reply.normal_exit || reply.code != 0 {
        return ProfileResult::Unknown;
    }
    let srgb = stored_profile(home, "factory-srgb.icc").unwrap_or_default();
    let p3 = stored_profile(home, "factory-p3.icc").unwrap_or_default();
    match profile_readback(&String::from_utf8_lossy(&reply.data), connector, &srgb.to_string_lossy(), &p3.to_string_lossy()) {
        1 => ProfileResult::Edid,
        2 => ProfileResult::Srgb,
        3 => ProfileResult::P3,
        _ => ProfileResult::Unknown,
    }
}

unsafe fn connector<'a>(name: *const u8, size: usize) -> Option<&'a str> {
    if name.is_null() || size > 8 {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(name, size) };
    std::str::from_utf8(bytes).ok().filter(|name| internal_connector(name))
}

/// # Safety
/// The name must point to its stated number of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_display_profiles(name: *const u8, name_len: usize) -> u32 {
    unsafe { connector(name, name_len) }.and_then(|name| fitted_panel(Path::new("/sys"), name))
        .map_or(0, |(_, profiles)| profiles)
}

#[no_mangle]
pub extern "C" fn uke_qt_display_live_vrr() -> bool {
    Path::new("/sys/class/misc/uke-keyboard-panel/vrr_floor").is_file()
}

/// # Safety
/// The name and profile must point to their stated lengths. Home is NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_display_apply_profile(
    name: *const u8, name_len: usize, profile: *const u8, profile_len: usize, home: *const c_char,
) -> Launch {
    if profile.is_null() || profile_len > 12 || home.is_null() {
        return Launch::refused();
    }
    let Some(name) = (unsafe { connector(name, name_len) }) else { return Launch::refused() };
    let Some(profile) = Profile::parse(unsafe { std::slice::from_raw_parts(profile, profile_len) }) else {
        return Launch::refused();
    };
    let Some((panel, offered)) = fitted_panel(Path::new("/sys"), name) else { return Launch::refused() };
    if offered & profile as u32 == 0 {
        return Launch::refused();
    }
    let home = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(home) }.to_bytes()));
    let name = name.to_owned();
    Launch::start("uke-display-profile", async move {
        let path = if profile.files().is_some() {
            let Ok(path) = retain_profile(&panel, &home, profile) else { return Outcome::ProfileUnavailable };
            Some(path)
        } else {
            None
        };
        applied(profile_command(&name, path.as_deref()), DESKTOP_TIMEOUT).await
    })
}

fn wet_touch_command(enabled: bool) -> Command {
    let mut command = Command::new("/usr/bin/pkexec");
    command.args(["/usr/libexec/uke-control-qt/wet-touch-filter", if enabled { "1" } else { "0" }]);
    command
}

#[no_mangle]
pub extern "C" fn uke_qt_display_wet_touch_start(enabled: bool) -> Launch {
    Launch::start("uke-wet-touch", applied(wet_touch_command(enabled), WET_TOUCH_TIMEOUT))
}

pub type Probe = Worker<ProfileResult>;

#[no_mangle]
pub extern "C" fn uke_qt_quick_setting_start(kind: u32, value: u32) -> Launch {
    use crate::setting_actions::quick_command;
    let toggle = if value == 1 { "on" } else { "off" };
    let (mut command, argument) = match (kind, value) {
        (0, 0 | 1) => (quick_command("night"), toggle.to_owned()),
        (1, 30..=143) => (quick_command("vrr"), value.to_string()),
        (2, 0 | 1) => (quick_command("wet"), value.to_string()),
        (3, 0 | 1) => (quick_command("automatic"), toggle.to_owned()),
        (5, 0..=1439) => (quick_command("night"), format!("{:02}:{:02}", value / 60, value % 60)),
        (5, 1440) => (quick_command("night"), "alarm".to_owned()),
        (5, 1441) => (quick_command("night"), "learn".to_owned()),
        (6, 0..=200) => (quick_command("warmth"), value.to_string()),
        (4, 0..=6) => (quick_command("strength"), value.to_string()),
        _ => return Launch::refused(),
    };
    command.arg(argument);
    Launch::start("uke-quick-setting", applied(command, Duration::from_secs(150)))
}

/// # Safety
/// The name must point to its stated length. Home is NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_display_probe_start(
    name: *const u8, name_len: usize, home: *const c_char,
) -> *mut Probe {
    let Some(name) = (unsafe { connector(name, name_len) }) else { return ptr::null_mut() };
    if home.is_null() {
        return ptr::null_mut();
    }
    let name = name.to_owned();
    let home = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(home) }.to_bytes()));
    let mut command = kscreen();
    command.arg("--outputs");
    Worker::start("uke-display-profile-probe", async move { query(command, &name, &home, PROBE_TIMEOUT).await })
        .map_or(ptr::null_mut(), |worker| Box::into_raw(Box::new(worker)))
}

#[no_mangle]
pub extern "C" fn uke_qt_display_probe_fd(task: &Probe) -> i32 {
    task.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_display_probe_take(task: &Probe) -> ProfileResult {
    task.take().unwrap_or(ProfileResult::Pending)
}

/// # Safety
/// Drop the returned probe once, after detaching all observers of its descriptor.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_display_probe_drop(task: *mut Probe) {
    if !task.is_null() {
        drop(unsafe { Box::from_raw(task) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("uke-qt-display-{name}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn put(&self, path: &str, content: &[u8]) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn offers_profiles_only_for_the_unique_fitted_panel_and_internal_connector() {
        let root = Fixture::new("panel");
        root.put("module/panel_xiaomi_o82/parameters/ambient_white_balance", b"Y\n");
        root.put("bus/mipi-dsi/devices/panel.0/factory_color_profile", b"O82 Factory sRGB D65\n");
        root.put("bus/mipi-dsi/devices/panel.0/factory_color_profile_p3_d65", b"O82 Factory Display P3 D65\n");
        let (panel, offered) = fitted_panel(&root.0, "DSI-1").unwrap();
        assert_eq!(panel, root.0.join("bus/mipi-dsi/devices/panel.0"));
        assert_eq!(offered, 7);
        assert!(fitted_panel(&root.0, "DP-1").is_none());
        root.put("bus/mipi-dsi/devices/panel.1/factory_color_profile", b"other");
        assert!(fitted_panel(&root.0, "DSI-1").is_none());
    }

    #[test]
    fn atomically_retains_a_private_fitted_icc_and_rejects_invalid_input() {
        let root = Fixture::new("icc");
        let mut icc = vec![0; 132];
        icc[..4].copy_from_slice(&132u32.to_be_bytes());
        icc[12..16].copy_from_slice(b"mntr");
        icc[36..40].copy_from_slice(b"acsp");
        root.put("panel/factory_icc", &icc);
        root.put("user/unrelated", b"preserve");
        let home = root.0.join("user");
        fs::create_dir(home.join("display")).unwrap();
        let destination = home.join("display/factory-srgb.icc");
        std::os::unix::fs::symlink(home.join("unrelated"), &destination).unwrap();
        let panel = root.0.join("panel");
        assert_eq!(retain_profile(&panel, &home, Profile::Srgb).unwrap(), destination);
        assert_eq!(fs::read(home.join("unrelated")).unwrap().as_slice(), b"preserve");
        assert_eq!(fs::read(&destination).unwrap(), icc);
        let original = fs::symlink_metadata(&destination).unwrap();
        assert!(original.is_file());
        assert_eq!(original.mode() & 0o777, 0o600);
        retain_profile(&panel, &home, Profile::Srgb).unwrap();
        assert_eq!(fs::metadata(&destination).unwrap().ino(), original.ino());
        root.put("panel/factory_icc", b"invalid");
        assert_eq!(retain_profile(&panel, &home, Profile::Srgb).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&destination).unwrap(), icc);
        assert_eq!(fs::read_dir(home.join("display")).unwrap().count(), 1);
    }

    #[test]
    fn preserves_kscreen_environment_profile_argv_and_wet_touch_authorization() {
        let profile = profile_command("DSI-1", Some(Path::new("/data with spaces/display/factory-p3.icc")));
        assert_eq!(profile.as_std().get_program(), "/usr/bin/kscreen-doctor");
        assert!(profile.as_std().get_args().eq([
            "output.DSI-1.iccprofile./data with spaces/display/factory-p3.icc", "output.DSI-1.colorProfileSource.ICC",
        ].map(OsStr::new)));
        let env: std::collections::BTreeMap<_, _> = profile.as_std().get_envs().collect();
        assert_eq!(env.get(OsStr::new("QT_QPA_PLATFORM")), Some(&Some(OsStr::new("wayland"))));
        assert_eq!(env.get(OsStr::new("LC_ALL")), Some(&Some(OsStr::new("C"))));
        let edid = profile_command("eDP-19", None);
        assert!(edid.as_std().get_args().eq([OsStr::new("output.eDP-19.colorProfileSource.EDID")]));
        let wet = wet_touch_command(false);
        assert_eq!(wet.as_std().get_program(), "/usr/bin/pkexec");
        assert!(wet.as_std().get_args().eq(["/usr/libexec/uke-control-qt/wet-touch-filter", "0"].map(OsStr::new)));
    }

    #[tokio::test]
    async fn reads_only_the_selected_profile_from_successful_bounded_output() {
        let sample = "Output: 1 DSI-1\n Color profile source: ICC\n ICC profile: /data/display/factory-p3.icc\nOutput: 2 DP-1\n Color profile source: EDID\n";
        let output = |status| {
            let mut helper = Command::new("/usr/bin/bash");
            helper.args(["-c", "printf '%s' \"$1\"; exit \"$2\"", "fixture", sample, status]);
            helper
        };
        let home = Path::new("/data");
        assert_eq!(query(output("0"), "DSI-1", home, PROBE_TIMEOUT).await, ProfileResult::P3);
        assert_eq!(query(output("0"), "DP-1", home, PROBE_TIMEOUT).await, ProfileResult::Unknown);
        assert_eq!(query(output("1"), "DSI-1", home, PROBE_TIMEOUT).await, ProfileResult::Unknown);
        let mut hung = Command::new("/usr/bin/sleep");
        hung.arg("10");
        assert_eq!(query(hung, "DSI-1", home, Duration::from_millis(40)).await, ProfileResult::Unknown);
    }
}
