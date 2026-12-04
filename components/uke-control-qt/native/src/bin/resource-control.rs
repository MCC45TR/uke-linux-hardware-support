// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;
use uke_control_qt_native::resource::{refusal, setting, Roots, SWAPPINESS};

fn device() -> bool {
    let Ok(file) = File::open("/sys/firmware/devicetree/base/compatible") else { return false };
    let mut data = Vec::new();
    if file.take(4097).read_to_end(&mut data).is_err() || data.len() > 4096 {
        return false;
    }
    let mut compatible = data.split(|&byte| byte == 0);
    compatible.clone().any(|entry| entry == b"xiaomi,uke") && compatible.any(|entry| entry == b"qcom,sm7675")
}

fn lock() -> Option<File> {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open("/run/uke-control-qt-resource.lock").ok()?;
    let attrs = file.metadata().ok()?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.nlink() != 1 {
        return None;
    }
    (unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(file)
}

fn admitted(file: &File) -> bool {
    let mut details = MaybeUninit::<libc::statfs>::uninit();
    // The descriptor remains open and the kernel initializes details on success.
    if unsafe { libc::fstatfs(file.as_raw_fd(), details.as_mut_ptr()) } != 0 {
        return false;
    }
    matches!(unsafe { details.assume_init() }.f_type, libc::SYSFS_MAGIC | libc::PROC_SUPER_MAGIC)
}

fn update(id: &str, path: &Path, previous: &Value, value: &str) -> Result<(), &'static str> {
    if !path.starts_with("/sys/devices") && !path.starts_with("/sys/kernel/mm") && path != Path::new(SWAPPINESS) {
        return Err("provider_changed");
    }
    let mut file = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(path)
        .map_err(|_| "write_failed")?;
    if !admitted(&file) {
        return Err("write_failed");
    }
    let fresh = setting(id, Roots::default());
    if fresh["value"] != previous["value"] || fresh["path"] != previous["path"] {
        return Err("settings_changed");
    }
    let opened = file.metadata().map_err(|_| "write_failed")?;
    let current = fs::symlink_metadata(path).map_err(|_| "settings_changed")?;
    if (opened.dev(), opened.ino()) != (current.dev(), current.ino()) {
        return Err("settings_changed");
    }
    let bytes = format!("{value}\n");
    if file.write(bytes.as_bytes()).ok() != Some(bytes.len()) {
        return Err("write_failed");
    }
    Ok(())
}

fn main() -> ExitCode {
    unsafe { libc::alarm(15) };
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [id, old, path, value] = args.as_slice() else { return ExitCode::from(64) };
    let (Some(id), Some(old), Some(path), Some(value)) = (id.to_str(), old.to_str(), path.to_str(), value.to_str()) else {
        return ExitCode::from(64);
    };
    if [(id, 120), (old, 128), (path, 4096), (value, 128)].iter()
        .any(|(text, limit)| text.encode_utf16().count() > *limit)
    {
        return ExitCode::from(64);
    }
    if unsafe { libc::geteuid() } != 0 || !device() {
        return ExitCode::from(77);
    }
    let Some(_lock) = lock() else { return ExitCode::from(75) };
    let before = setting(id, Roots::default());
    let mut error = refusal(&before, value);
    let mut applied = false;
    if error.is_empty() {
        if before["value"] != old || before["path"] != path {
            error = "settings_changed";
        } else if old != value {
            let provider = Path::new(before["path"].as_str().unwrap_or_default());
            match update(id, provider, &before, value) {
                Ok(()) => applied = true,
                Err(cause) => error = cause,
            }
        }
    }
    let after = setting(id, Roots::default());
    if error.is_empty() && after["value"] != value {
        error = "readback_differs";
    }
    println!("{}", json!({
        "schema": "org.uke.qt.resource-control.v1", "applied": applied, "error": error,
        "after": after, "persistent": false,
    }));
    ExitCode::from(if error.is_empty() { 0 } else { 69 })
}
