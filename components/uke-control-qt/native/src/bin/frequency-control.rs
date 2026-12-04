// SPDX-License-Identifier: MIT

use serde_json::json;
use std::env;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;
use uke_control_qt_native::frequency;

fn lock(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).write(true).create(true)
        .mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.nlink() != 1 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

fn main() -> ExitCode {
    unsafe { libc::alarm(15) };
    let words: Vec<_> = env::args_os().skip(1).collect();
    let [kind, name, field, minimum, maximum, governor, value] = words.as_slice() else {
        return ExitCode::from(64);
    };
    let (Some(kind @ ("cpu" | "gpu")), Some(field @ ("minimum" | "maximum" | "governor"))) =
        (kind.to_str(), field.to_str()) else { return ExitCode::from(64) };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(77);
    }
    let Ok(_lock) = lock(Path::new("/run/uke-control-qt-frequency.lock")) else {
        return ExitCode::from(75);
    };
    let name = name.to_string_lossy();
    let value = value.to_string_lossy();
    let current = || frequency::device(kind, &name);
    let expected = json!({"minimum": minimum.to_string_lossy(), "maximum": maximum.to_string_lossy(),
        "governor": governor.to_string_lossy()});
    let result = frequency::change(current(), field, &value, &expected, current,
        |device, field, value| frequency::write(device, field, value).is_ok());
    println!("{}", json!({"schema":"org.uke.qt.frequency-control.v1", "applied": result.applied,
        "error": result.error, "after": result.after, "persistent": false}));
    ExitCode::from(if result.error.is_empty() { 0 } else { 69 })
}
