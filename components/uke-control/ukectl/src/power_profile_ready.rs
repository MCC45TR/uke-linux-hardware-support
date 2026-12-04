// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};
use crate::bus::{Argument, Bus};

const DAEMON: &CStr = c"power-profiles-daemon.service";
const SYSTEMD: &CStr = c"org.freedesktop.systemd1";
const TIMEOUT: Duration = Duration::from_secs(3);

fn bounded_read(root: &Path, file: &str) -> Option<Vec<u8>> {
    let data = crate::state::read_bounded(&root.join(file), 4097).ok()?;
    (data.len() <= 4096).then_some(data)
}

fn compatible(data: &[u8]) -> bool {
    if !data.ends_with(b"\0") {
        return false;
    }
    let names = || data.split(|&byte| byte == 0);
    names().any(|name| name == b"xiaomi,uke") && names().any(|name| name == b"qcom,sm7675")
}

fn native_profile_ready(sys: &Path) -> bool {
    bounded_read(sys, "firmware/devicetree/base/compatible").is_some_and(|data| compatible(&data))
        && bounded_read(sys, "module/uke_platform_profile/version").as_deref() == Some(b"1\n")
        && matches!(bounded_read(sys, "module/uke_platform_profile/parameters/probe_status").as_deref(),
                    Some(b"1" | b"1\n"))
        && fs::metadata(sys.join("firmware/acpi/platform_profile")).is_ok_and(|info| info.is_file())
}

fn service_property(bus: &Bus, path: &CStr, property: &CStr) -> Result<String, &'static str> {
    const INSPECT_FAILED: &str = "Cannot inspect the power-profile service";
    let mut reply = bus.call_bounded(SYSTEMD, path, c"org.freedesktop.DBus.Properties", c"Get",
        &[c"org.freedesktop.systemd1.Unit", property], Instant::now() + TIMEOUT, TIMEOUT)
        .ok_or(INSPECT_FAILED)?;
    if reply.enter(b'v', c"s").ok() != Some(true) {
        return Err(INSPECT_FAILED);
    }
    let value = reply.string(b's').ok_or(INSPECT_FAILED)?;
    reply.exit().map_err(|_| INSPECT_FAILED)?;
    Ok(value)
}

fn request_profile_refresh(bus: &Bus) -> Result<bool, &'static str> {
    let Some(path) = bus.systemd_unit_path(DAEMON)? else {
        return Ok(false);
    };
    if service_property(bus, &path, c"ActiveState")? != "active" {
        return Ok(false);
    }
    let state = service_property(bus, &path, c"UnitFileState")?;
    if !matches!(state.as_str(), "enabled" | "enabled-runtime" | "disabled" | "static" | "indirect"
        | "linked" | "linked-runtime") {
        return Ok(false);
    }
    const REFRESH_FAILED: &str = "Cannot request a power-profile refresh";
    let mut reply = bus.call_activating(SYSTEMD, c"/org/freedesktop/systemd1", c"org.freedesktop.systemd1.Manager",
        c"TryRestartUnit", &[Argument::String(DAEMON), Argument::String(c"replace")], REFRESH_FAILED)
        .map_err(|_| REFRESH_FAILED)?;
    reply.string(b'o').ok_or("Missing refresh job identity")?;
    Ok(true)
}

pub fn run() -> Result<(), &'static str> {
    if std::env::args_os().nth(1).is_some() {
        return Err("This helper accepts no arguments");
    }
    if !native_profile_ready(Path::new("/sys")) {
        return Ok(());
    }
    let bus = Bus::open(false).ok_or("Cannot connect to the service manager")?;
    bus.set_timeout(TIMEOUT).map_err(|_| "Cannot bound service-manager requests")?;
    if request_profile_refresh(&bus)? {
        println!("Native Uke profiles ready; active daemon refresh requested");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    #[test]
    fn admits_only_named_ready_native_profiles() {
        struct TestTree(PathBuf);
        impl Drop for TestTree {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let mut template = CString::new(std::env::temp_dir().join("uke-profile.XXXXXX")
            .as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
        // mkdtemp fills the last six bytes and creates a private fixture directory.
        let dir = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
        assert!(!dir.is_null());
        let root = TestTree(PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(dir) }.to_bytes())));
        let write = |name: &str, data: &[u8]| {
            let path = root.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        };
        const DEVICE: &str = "firmware/devicetree/base/compatible";
        const VERSION: &str = "module/uke_platform_profile/version";
        const STATUS: &str = "module/uke_platform_profile/parameters/probe_status";
        const PROFILE: &str = "firmware/acpi/platform_profile";
        assert!(!native_profile_ready(&root.0));
        write(DEVICE, b"xiaomi,uke\0qcom,sm7675\0");
        write(VERSION, b"1\n");
        write(STATUS, b"1");
        assert!(!native_profile_ready(&root.0));
        write(PROFILE, b"balanced\n");
        assert!(native_profile_ready(&root.0));
        write(STATUS, b"1\n");
        assert!(native_profile_ready(&root.0));
        for status in [b"0".as_slice(), b"-1", b"", b"1\nextra\n", b"11", b"1 "] {
            write(STATUS, status);
            assert!(!native_profile_ready(&root.0));
        }
        write(STATUS, b"1\n");
        write(VERSION, b"1");
        assert!(!native_profile_ready(&root.0));
        write(VERSION, b"1\n");
        write(DEVICE, b"xiaomi,uke\0qcom,sm7675");
        assert!(!native_profile_ready(&root.0));
        write(DEVICE, b"xiaomi,ukex\0qcom,sm7675\0");
        assert!(!native_profile_ready(&root.0));
        let mut oversized = b"xiaomi,uke\0qcom,sm7675\0".to_vec();
        oversized.resize(4097, 0);
        write(DEVICE, &oversized);
        assert!(!native_profile_ready(&root.0));
    }

    #[test]
    #[ignore = "requires the private systemd fixture and an isolated D-Bus session"]
    fn profile_refresh_preserves_unit_admission_and_error_semantics() {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};

        let fixture = std::env::var_os("UKE_PROFILE_FIXTURE").expect("private fixture is required");
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("private session is required");
        assert!(address.starts_with("unix:path=/tmp/"));
        let mut server = Command::new(fixture).stdout(Stdio::piped()).spawn().unwrap();
        let mut output = BufReader::new(server.stdout.take().unwrap());
        let mut ready = String::new();
        output.read_line(&mut ready).unwrap();
        assert_eq!(ready, "ready\n");
        let bus = Bus::open(true).unwrap();
        for _ in 0..7 {
            assert_eq!(request_profile_refresh(&bus), Ok(true));
        }
        assert_eq!(request_profile_refresh(&bus), Ok(false));
        assert_eq!(request_profile_refresh(&bus), Err("Cannot locate the power-profile service"));
        for _ in 0..5 {
            assert_eq!(request_profile_refresh(&bus), Ok(false));
        }
        assert_eq!(request_profile_refresh(&bus), Err("Cannot request a power-profile refresh"));
        assert!(bus.call_bounded(SYSTEMD, c"/org/freedesktop/systemd1", c"org.freedesktop.systemd1.Manager",
            c"Verify", &[], Instant::now() + TIMEOUT, TIMEOUT).is_some());
        assert!(server.wait().unwrap().success());
        println!("Rust power-profile refresh preserves the original systemd admission and request ordering");
    }
}
