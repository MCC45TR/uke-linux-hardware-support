// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsStr};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;
use uke_control_qt_native::display_balance::{self, WhiteBalance};

const STATE: &str = "/var/lib/uke-control/display-white-balance";
const DIRECTORY: &str = "/var/lib/uke-control";
const LOCK: &str = "/run/lock/uke-display-white-balance.lock";

fn lock() -> io::Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(LOCK)?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

fn saved() -> io::Result<Option<WhiteBalance>> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(STATE) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o777 != 0o600 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Unsafe display white balance file"));
    }
    display_balance::read_settings(&file).map(Some)
}

fn save(settings: WhiteBalance) -> io::Result<()> {
    let previous = display_balance::current()?;
    let directory = fs::symlink_metadata(DIRECTORY)?;
    if !directory.is_dir() || directory.uid() != 0 || directory.mode() & 0o022 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Unsafe display settings directory"));
    }
    let _ = saved()?;
    let mut template = b"/var/lib/uke-control/.display-white-balance.XXXXXX\0".to_vec();
    let descriptor = unsafe { libc::mkostemp(template.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    let name = unsafe { CStr::from_ptr(template.as_ptr().cast()) };
    let staging = Path::new(OsStr::from_bytes(name.to_bytes()));
    let mut file = unsafe { File::from_raw_fd(descriptor) };
    let result = (|| {
        writeln!(file, "{}", settings.argument())?;
        file.sync_all()?;
        display_balance::apply(settings)?;
        fs::rename(staging, STATE)
    })();
    if result.is_err() {
        let _ = fs::remove_file(staging);
        if display_balance::current().ok() == Some(settings) {
            display_balance::apply(previous)?;
        }
    }
    result
}

fn run(command: &str, value: Option<&str>) -> io::Result<()> {
    let _lock = lock()?;
    display_balance::fitted()?;
    if let Some(value) = value {
        // Read under the same lock as save so the tray cannot overwrite manual channels.
        let mut settings = display_balance::current()?;
        match (command, value) {
            ("automatic", "on" | "off") => {
                if !settings.automatic && value == "on" && settings.strength == 0 {
                    settings.strength = 100;
                }
                settings.automatic = value == "on";
            }
            ("warmth", value) => {
                let position = value.parse::<u8>().ok().filter(|n| n.to_string() == value)
                    .ok_or(io::ErrorKind::InvalidInput)?;
                settings.set_warmth(position)?;
            }
            ("strength", "0" | "1" | "2" | "3" | "4" | "5" | "6") if settings.automatic => {
                let step = u16::from(value.as_bytes()[0] - b'0');
                settings.strength = ((step * 100 + 3) / 6) as u8;
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        }
        return save(settings);
    }
    if command == "restore" {
        return match saved()? {
            Some(settings) => display_balance::apply(settings),
            None => Ok(()),
        };
    }
    save(WhiteBalance::parse(command)?)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (command, value) = match args.as_slice() {
        [command] => (command.to_str(), None),
        [command, value] if value.to_str().is_some() => (command.to_str(), value.to_str()),
        _ => return ExitCode::from(2),
    };
    let Some(command) = command else { return ExitCode::from(2) };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(2);
    }
    if let Err(error) = run(command, value) {
        eprintln!("Display white balance: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
