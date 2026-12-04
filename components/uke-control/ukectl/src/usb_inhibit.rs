// SPDX-License-Identifier: MIT

use crate::state;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

const DIRECTORY: &str = "/run/senemos-uke";
const LOCK: &str = "/run/senemos-uke/usb-gadget.lock";
const RECORD: &str = "/run/senemos-uke/usb-gadget-inhibit";

fn flock(file: &File, operation: libc::c_int, reason: &str) -> Result<(), String> {
    // The file descriptor belongs to the caller and stays alive during flock.
    if unsafe { libc::flock(file.as_raw_fd(), operation) } != 0 {
        return Err(reason.into());
    }
    Ok(())
}

pub struct GadgetLock(File);

impl GadgetLock {
    fn open_unlocked() -> Result<Self, String> {
        let directory = Path::new(DIRECTORY);
        if let Err(error) = fs::DirBuilder::new().mode(0o700).create(directory) {
            if error.kind() != io::ErrorKind::AlreadyExists {
                return Err("GADGET_STATE_UNAVAILABLE".into());
            }
        }
        if !fs::symlink_metadata(directory).is_ok_and(|entry| entry.is_dir() && entry.uid() == 0 && entry.mode() & 0o022 == 0) {
            return Err("UNTRUSTED_GADGET_STATE".into());
        }
        let file = OpenOptions::new().read(true).write(true).mode(0o600).create(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(LOCK).map_err(|_| "UNTRUSTED_GADGET_LOCK")?;
        if !file.metadata().is_ok_and(|entry| entry.is_file() && entry.uid() == 0 && entry.mode() & 0o022 == 0) {
            return Err("UNTRUSTED_GADGET_LOCK".into());
        }
        Ok(Self(file))
    }

    pub fn open() -> Result<Self, String> {
        let lock = Self::open_unlocked()?;
        lock.acquire()?;
        Ok(lock)
    }

    pub fn open_wait(timeout: std::time::Duration) -> Result<Self, String> {
        let lock = Self::open_unlocked()?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match lock.acquire() {
                Ok(()) => return Ok(lock),
                Err(error) if std::time::Instant::now() >= deadline => return Err(error),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)
                    .min(deadline.saturating_duration_since(std::time::Instant::now()))),
            }
        }
    }

    pub fn acquire(&self) -> Result<(), String> {
        flock(&self.0, libc::LOCK_EX | libc::LOCK_NB, "USB_OWNER_BUSY")
    }

    pub fn release(&self) -> Result<(), String> {
        flock(&self.0, libc::LOCK_UN, "USB_LOCK_FAILED")
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Phase {
    Reserved,
    Changing,
}

fn owner_value(path: &str) -> Result<String, String> {
    const IDENTITY: &str = "USB_OWNER_IDENTITY_UNAVAILABLE";
    let bytes = state::read_bounded(Path::new(path), 4096).map_err(|_| IDENTITY)?;
    if bytes.is_empty() || bytes.len() == 4096 { return Err(IDENTITY.into()); }
    let text = String::from_utf8(bytes).map_err(|_| IDENTITY)?;
    Ok(text.split('\n').next().unwrap_or("").to_owned())
}

fn record(phase: Phase) -> Result<String, String> {
    let process = owner_value("/proc/self/stat")?;
    let start = process.rsplit_once(')').and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
        .ok_or("USB_OWNER_IDENTITY_UNAVAILABLE")?;
    let boot = owner_value("/proc/sys/kernel/random/boot_id")?;
    let pid = std::process::id();
    let phase = match phase { Phase::Reserved => "reserved", Phase::Changing => "changing" };
    Ok(format!("format=1\nphase={phase}\npid={pid}\nstart={start}\nboot={boot}\n"))
}

fn parse(text: &str, boot: &str) -> Result<Phase, &'static str> {
    if text.is_empty() || text.len() > 512 {
        return Err("USB_TRANSITION_RECOVERY_REQUIRED_LEGACY_OR_INVALID_RECORD");
    }
    let mut fields = std::collections::BTreeMap::new();
    for line in text.split_terminator('\n') {
        let (name, value) = line.split_once('=').ok_or("USB_TRANSITION_RECORD_INVALID")?;
        if fields.insert(name, value).is_some() {
            return Err("USB_TRANSITION_RECORD_INVALID");
        }
    }
    const UNKNOWN: &str = "USB_TRANSITION_RECOVERY_REQUIRED_UNKNOWN_OWNER";
    let numeric = |name| fields.get(name).is_some_and(|raw| !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()));
    if fields.len() != 5 || fields.get("format") != Some(&"1") || fields.get("boot") != Some(&boot)
        || !numeric("pid") || !numeric("start")
    {
        return Err(UNKNOWN);
    }
    match fields.get("phase") {
        Some(&"reserved") => Ok(Phase::Reserved),
        Some(&"changing") => Ok(Phase::Changing),
        _ => Err(UNKNOWN),
    }
}

fn decode(file: &mut File) -> Result<Phase, String> {
    file.seek(SeekFrom::Start(0)).map_err(|_| "USB_TRANSITION_RECORD_UNREADABLE")?;
    let mut text = String::new();
    file.take(513).read_to_string(&mut text)
        .map_err(|_| "USB_TRANSITION_RECOVERY_REQUIRED_LEGACY_OR_INVALID_RECORD")?;
    parse(&text, &owner_value("/proc/sys/kernel/random/boot_id")?).map_err(str::to_owned)
}

fn trust(file: &File) -> Result<(), String> {
    if !file.metadata().is_ok_and(|entry| entry.is_file() && entry.uid() == 0
        && entry.nlink() == 1 && entry.mode() & 0o777 == 0o600)
    {
        return Err("USB_TRANSITION_RECORD_UNTRUSTED".into());
    }
    Ok(())
}

fn remove_own(file: &File, path: &Path) -> Result<(), String> {
    let reason = "USB_TRANSITION_OWNER_CHANGED";
    let own = file.metadata().map_err(|_| reason)?;
    let live = fs::symlink_metadata(path).map_err(|_| reason)?;
    if (own.dev(), own.ino()) != (live.dev(), live.ino()) {
        return Err(reason.into());
    }
    fs::remove_file(path).map_err(|_| "USB_TRANSITION_RECORD_CLEANUP_FAILED".into())
}

fn save(file: &mut File, phase: Phase) -> Result<(), String> {
    let contents = record(phase)?;
    file.set_len(0).and_then(|()| file.seek(SeekFrom::Start(0)))
        .and_then(|_| file.write_all(contents.as_bytes())).map_err(|_| "USB_TRANSITION_RECORD_WRITE_FAILED")?;
    file.sync_all().map_err(|_| "USB_TRANSITION_RECORD_SYNC_FAILED".into())
}

fn record_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    options
}

pub struct Inhibit {
    file: File,
    clear: bool,
}

impl Inhibit {
    pub fn open() -> Result<Self, String> {
        let (mut file, fresh) = match record_options().create_new(true).mode(0o600).open(RECORD) {
            Ok(file) => (file, true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                (record_options().open(RECORD).map_err(|_| "USB_TRANSITION_RECORD_UNTRUSTED")?, false)
            }
            Err(_) => return Err("USB_TRANSITION_RECORD_UNAVAILABLE".into()),
        };
        trust(&file)?;
        flock(&file, libc::LOCK_EX | libc::LOCK_NB, "USB_TRANSITION_ALREADY_INHIBITED")?;
        if !fresh && decode(&mut file)? != Phase::Reserved {
            return Err("USB_TRANSITION_RECOVERY_REQUIRED".into());
        }
        // Helpers inherit the same lock description if the original process exits.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, 0) } < 0 {
            return Err("USB_TRANSITION_RECORD_UNAVAILABLE".into());
        }
        save(&mut file, Phase::Reserved)?;
        Ok(Self { file, clear: true })
    }

    pub fn begin(&mut self) -> Result<(), String> {
        self.clear = false;
        save(&mut self.file, Phase::Changing)
    }

    pub fn complete(&mut self) {
        self.clear = true;
    }
}

impl Drop for Inhibit {
    fn drop(&mut self) {
        if self.clear {
            let _ = remove_own(&self.file, Path::new(RECORD));
        }
    }
}

pub fn status() -> Result<&'static str, String> {
    let mut file = match record_options().open(RECORD) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok("absent"),
        Err(_) => return Err("USB_TRANSITION_RECORD_UNAVAILABLE".into()),
    };
    trust(&file)?;
    if flock(&file, libc::LOCK_EX | libc::LOCK_NB, "USB_TRANSITION_STILL_ACTIVE").is_err() {
        return Ok("active");
    }
    Ok(match decode(&mut file) {
        Ok(Phase::Reserved) => "reserved_stale",
        Ok(Phase::Changing) => "needs_recovery",
        Err(_) => "legacy_or_invalid_needs_review",
    })
}

pub fn recover(stable: impl FnOnce() -> Result<bool, String>) -> Result<(), String> {
    let mut file = record_options().open(RECORD).map_err(|_| "USB_TRANSITION_RECORD_UNTRUSTED")?;
    trust(&file)?;
    flock(&file, libc::LOCK_EX | libc::LOCK_NB, "USB_TRANSITION_STILL_ACTIVE")?;
    decode(&mut file)?;
    if !stable()? {
        return Err("USB_TRANSITION_STATE_NOT_STABLE".into());
    }
    remove_own(&file, Path::new(RECORD))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_legacy_marker_grammar_and_rejects_wrong_boot_or_duplicate_fields() {
        let raw = "format=1\nphase=changing\npid=123\nstart=325\nboot=bootid\n";
        assert_eq!(parse(raw, "bootid"), Ok(Phase::Changing));
        assert_eq!(parse(&raw.replace("changing", "reserved"), "bootid"), Ok(Phase::Reserved));
        assert!(parse(&format!("{raw}pid=7\n"), "bootid").is_err());
        assert!(parse(&raw.replace("123", "1\r"), "bootid").is_err());
        assert!(parse(raw, "another-boot").is_err());
        let current = record(Phase::Reserved).unwrap();
        assert_eq!(parse(&current, &owner_value("/proc/sys/kernel/random/boot_id").unwrap()), Ok(Phase::Reserved));
    }
}
