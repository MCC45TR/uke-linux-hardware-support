// SPDX-License-Identifier: MIT

use std::ffi::{CStr, CString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::EfcState;

const MAX_FILE: u64 = 2048;
const CURRENT: &CStr = c"efc.state";
const PREVIOUS: &CStr = c"efc.previous";

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14_695_981_039_346_656_037, |value, byte| {
        (value ^ u64::from(*byte)).wrapping_mul(1_099_511_628_211)
    })
}

fn sane(state: &EfcState) -> bool {
    let token = |value: &str| {
        !value.is_empty() && value.len() <= 128
            && value.bytes().all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'-' | b'_'))
    };
    token(&state.battery_id) && token(&state.boot_id) && token(&state.epoch)
        && state.reference_uah.is_finite() && state.reference_uah > 0.0
        && [state.discharge_uah, state.covered_seconds, state.uncovered_seconds]
            .iter().all(|value| value.is_finite() && *value >= 0.0)
        && state.last_current_ua.is_none_or(f64::is_finite)
}

fn encode(state: &EfcState) -> io::Result<String> {
    if !sane(state) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid checkpoint"));
    }
    // A bounded scientific representation preserves the original 17 significant digits.
    let payload = format!("1 {} {} {} {} {:.16e} {:.16e} {:.16e} {:.16e} {} {} {} {:.16e}\n",
        state.sequence, state.battery_id, state.boot_id, state.epoch, state.reference_uah, state.discharge_uah,
        state.covered_seconds, state.uncovered_seconds, state.last_boottime_ns, state.last_monotonic_ns,
        u8::from(state.last_current_ua.is_some()), state.last_current_ua.unwrap_or(0.0));
    Ok(format!("{payload}{}\n", checksum(payload.as_bytes())))
}

fn decode(bytes: &[u8]) -> Option<EfcState> {
    let record = std::str::from_utf8(bytes).ok()?;
    let (body, tail) = record.split_once('\n')?;
    let mut hash = tail.split_ascii_whitespace();
    let expected = hash.next()?.parse::<u64>().ok()?;
    if checksum(&bytes[..body.len() + 1]) != expected || hash.next().is_some() {
        return None;
    }
    let mut input = body.split_ascii_whitespace();
    if input.next()? != "1" { return None; }
    let mut state = EfcState {
        sequence: input.next()?.parse().ok()?,
        battery_id: input.next()?.to_owned(),
        boot_id: input.next()?.to_owned(),
        epoch: input.next()?.to_owned(),
        reference_uah: input.next()?.parse().ok()?,
        discharge_uah: input.next()?.parse().ok()?,
        covered_seconds: input.next()?.parse().ok()?,
        uncovered_seconds: input.next()?.parse().ok()?,
        last_boottime_ns: input.next()?.parse().ok()?,
        last_monotonic_ns: input.next()?.parse().ok()?,
        last_current_ua: None,
    };
    let present = input.next()?;
    let current: f64 = input.next()?.parse().ok()?;
    if input.next().is_some() || !current.is_finite() {
        return None;
    }
    match present {
        "1" => state.last_current_ua = Some(current),
        "0" => (),
        _ => return None,
    }
    sane(&state).then_some(state)
}

struct Directory {
    file: File,
    uid: libc::uid_t,
}

struct WriterLock(File);

impl Drop for WriterLock {
    fn drop(&mut self) {
        // A collector child can temporarily inherit this open file description.
        while unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) } != 0
            && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR)
        {}
    }
}

impl Directory {
    fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
        let uid = unsafe { libc::geteuid() };
        let metadata = file.metadata()?;
        if metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "checkpoint directory must be private and owned by this user"));
        }
        Ok(Self { file, uid })
    }

    fn raw_fd(&self) -> libc::c_int { self.file.as_raw_fd() }

    fn open_file(&self, name: &CStr, flags: libc::c_int) -> io::Result<File> {
        let fd = unsafe { libc::openat(self.raw_fd(), name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NONBLOCK | libc::O_NOFOLLOW, 0o600 as libc::mode_t) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn lock(&self) -> io::Result<WriterLock> {
        let file = self.open_file(c".efc.lock", libc::O_RDWR | libc::O_CREAT)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.uid() != self.uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "checkpoint writer lock is untrusted"));
        }
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(WriterLock(file))
    }

    fn read(&self, name: &CStr) -> Option<EfcState> {
        let file = self.open_file(name, libc::O_RDONLY).ok()?;
        let metadata = file.metadata().ok()?;
        if !metadata.is_file() || metadata.uid() != self.uid || metadata.mode() & 0o077 != 0
            || metadata.len() == 0 || metadata.len() > MAX_FILE
        {
            return None;
        }
        let mut contents = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut contents).ok()?;
        if contents.len() as u64 > MAX_FILE { return None; }
        decode(&contents)
    }
}

struct Staged<'a> {
    directory: &'a Directory,
    name: CString,
    exists: bool,
}

impl Staged<'_> {
    fn publish(mut self, destination: &CStr) -> io::Result<()> {
        let dir = self.directory.raw_fd();
        if unsafe { libc::renameat(dir, self.name.as_ptr(), dir, destination.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.exists = false;
        self.directory.file.sync_all()
    }
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if self.exists {
            unsafe { libc::unlinkat(self.directory.raw_fd(), self.name.as_ptr(), 0) };
        }
    }
}

pub(crate) fn load_checkpoint(path: &Path) -> Option<EfcState> {
    let directory = Directory::open(path).ok()?;
    directory.read(CURRENT).or_else(|| directory.read(PREVIOUS))
}

pub(crate) fn save_checkpoint(path: &Path, state: &EfcState) -> io::Result<()> {
    let record = encode(state)?;
    let directory = Directory::open(path)?;
    let _lock = directory.lock()?;
    let previous = directory.read(CURRENT);
    let newest = previous.clone().or_else(|| directory.read(PREVIOUS));
    if newest.is_some_and(|previous| previous.sequence >= state.sequence) {
        return Err(io::Error::other("non-increasing checkpoint sequence refused"));
    }
    let transaction = format!("{}-{}", std::process::id(), state.sequence);
    let name = CString::new(format!(".efc-{transaction}")).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut output = directory.open_file(&name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
    let pending = Staged { directory: &directory, name, exists: true };
    output.write_all(record.as_bytes())?;
    output.sync_all()?;
    drop(output);
    if previous.is_some() {
        let dir = directory.raw_fd();
        let name = CString::new(format!(".efc.previous-{transaction}")).map_err(|_| io::ErrorKind::InvalidInput)?;
        if unsafe { libc::linkat(dir, CURRENT.as_ptr(), dir, name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let backup = Staged { directory: &directory, name, exists: true };
        if directory.read(&backup.name) != previous {
            return Err(io::Error::other("checkpoint previous record changed"));
        }
        backup.publish(PREVIOUS)?;
    }
    pending.publish(CURRENT)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    const OLD_RECORD: &[u8] = b"1 42 1234 abcd 0001 8000000 12000.125 30 60 31000000000 31000000000 1 -500000\n6588273627198624352\n";

    pub(crate) struct Scratch(pub(crate) PathBuf);

    impl Scratch {
        pub(crate) fn new() -> Self {
            let mut pattern = *b"/tmp/uke-efc-checkpoint.XXXXXX\0";
            assert!(!unsafe { libc::mkdtemp(pattern.as_mut_ptr().cast()) }.is_null());
            let path = CStr::from_bytes_with_nul(&pattern).unwrap().to_bytes();
            Self(std::ffi::OsStr::from_bytes(path).into())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn decodes_existing_checksummed_record_and_roundtrips_finite_numbers() {
        let state = decode(OLD_RECORD).unwrap();
        assert_eq!(state.sequence, 42);
        assert_eq!(state.discharge_uah, 12_000.125);
        assert_eq!(state.last_current_ua, Some(-500_000.0));
        for current in [-0.0, -500_000.0, f64::MAX, f64::from_bits(1)] {
            let state = EfcState { last_current_ua: Some(current), ..state.clone() };
            let decoded = decode(encode(&state).unwrap().as_bytes()).unwrap();
            assert_eq!(decoded.last_current_ua.unwrap().to_bits(), current.to_bits());
        }
        let mut corrupt = OLD_RECORD.to_vec();
        corrupt[5] ^= 1;
        assert!(decode(&corrupt).is_none());
    }

    #[test]
    fn preserves_previous_checkpoint_after_failure_and_rejects_nonincreasing_writes() {
        let root = Scratch::new();
        let first = decode(OLD_RECORD).unwrap();
        let second = EfcState { sequence: 43, discharge_uah: 15_000.0, ..first.clone() };
        assert!(load_checkpoint(&root.0).is_none());
        save_checkpoint(&root.0, &first).unwrap();
        assert!(save_checkpoint(&root.0, &first).is_err());
        let directory = Directory::open(&root.0).unwrap();
        let lock = directory.lock().unwrap();
        assert!(save_checkpoint(&root.0, &second).is_err());
        let inherited = unsafe { libc::dup(lock.0.as_raw_fd()) };
        assert!(inherited >= 0);
        let inherited = unsafe { File::from_raw_fd(inherited) };
        drop(lock);
        save_checkpoint(&root.0, &second).unwrap();
        drop(inherited);
        assert_eq!(load_checkpoint(&root.0), Some(second.clone()));
        assert_eq!(directory.read(PREVIOUS), Some(first.clone()));
        let primary = root.0.join("efc.state");
        fs::remove_file(&primary).unwrap();
        symlink("/dev/null", &primary).unwrap();
        assert_eq!(load_checkpoint(&root.0), Some(first));
        save_checkpoint(&root.0, &second).unwrap();
        assert!(!fs::symlink_metadata(&primary).unwrap().file_type().is_symlink());
        assert_eq!(load_checkpoint(&root.0), Some(second));
    }

    #[test]
    fn exchanges_checkpoints_with_the_published_cpp_implementation() {
        let Some(reference) = std::env::var_os("UKE_BATTERY_CHECKPOINT_REFERENCE") else {
            return;
        };
        let root = Scratch::new();
        let run = |action| {
            assert!(std::process::Command::new(&reference).arg(action).arg(&root.0).status().unwrap().success());
        };
        run("write");
        let previous = load_checkpoint(&root.0).unwrap();
        assert_eq!(previous, decode(OLD_RECORD).unwrap());
        let replacement = EfcState { sequence: 43, last_current_ua: Some(f64::from_bits(1)), ..previous };
        save_checkpoint(&root.0, &replacement).unwrap();
        run("read");
        println!("Rust and the published C++ implementation exchanged checksummed checkpoint records");
    }
}
