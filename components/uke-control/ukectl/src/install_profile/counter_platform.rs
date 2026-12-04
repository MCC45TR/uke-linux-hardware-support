// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

use super::clock_floor;
use super::counter_clock::{AnchorStore, CounterClock, Record, Sample};
use super::rtc_platform::{matches_node, PMIC_NODE, RTC_CLASS};
use super::stored::{bounded_read, Directory};

const RECORD: &CStr = c"rtc-counter-offset";
const SYSFS_MAGIC: libc::c_long = 0x6265_6572;

fn require_private_mode(file: &File) -> io::Result<()> {
    if file.metadata()?.mode() & 0o7777 != 0o600 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Untrusted private counter clock record"));
    }
    Ok(())
}

pub(super) fn read_record(state: &Directory) -> io::Result<Option<Record>> {
    let Some(mut file) = state.optional_file(RECORD, libc::O_RDONLY)? else {
        return Ok(None);
    };
    require_private_mode(&file)?;
    let mut bytes = [0; 32];
    if file.metadata()?.len() != bytes.len() as u64 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Private counter clock record has an invalid size"));
    }
    file.read_exact(&mut bytes)?;
    match file.read_exact(&mut [0]) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Record::decode(&bytes).map(Some),
        Err(error) => Err(error),
        Ok(()) => Err(io::Error::other("Counter clock record changed while reading")),
    }
}

impl AnchorStore for &Directory {
    fn read_for_sync(&mut self) -> io::Result<Option<Record>> {
        match read_record(self) {
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Ok(None),
            result => result,
        }
    }

    fn save(&mut self, record: Record) -> io::Result<()> {
        if let Some(existing) = self.optional_file(RECORD, libc::O_RDONLY)? {
            require_private_mode(&existing)?;
        }
        let pending = self.temporary(&format!(".rtc-counter-offset.{}.", std::process::id()))?;
        require_private_mode(pending.file())?;
        pending.file().write_all(&record.encode())?;
        pending.commit(RECORD, || Ok(()))?;
        if read_record(self)? != Some(record) {
            return Err(io::Error::other("Committed counter clock record differs"));
        }
        Ok(())
    }
}

pub(super) struct Counter {
    directory: File,
}

impl Counter {
    pub(super) fn available() -> bool {
        Self::identity().unwrap_or(false)
    }

    fn identity() -> io::Result<bool> {
        let node = Path::new(PMIC_NODE);
        for property in ["qcom,uefi-rtc-info", "allow-set-time", "nvmem-cells", "nvmem-cell-names"] {
            if node.join(property).try_exists()? {
                return Ok(false);
            }
        }
        matches_node()
    }

    pub(super) fn open() -> io::Result<Self> {
        if !Self::available() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Measured raw PMK RTC backend is unavailable"));
        }
        let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open(RTC_CLASS)?;
        let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
        if unsafe { libc::fstatfs(directory.as_raw_fd(), filesystem.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let pinned = directory.metadata()?;
        let named = fs::metadata(RTC_CLASS)?;
        if unsafe { filesystem.assume_init() }.f_type != SYSFS_MAGIC
            || (pinned.dev(), pinned.ino()) != (named.dev(), named.ino()) || !Self::available()
        {
            return Err(io::Error::other("Raw RTC sysfs identity changed"));
        }
        Ok(Self { directory })
    }
}

fn parse_counter(bytes: &[u8]) -> io::Result<u32> {
    let digits = bytes.strip_suffix(b"\n").filter(|text| !text.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Malformed raw RTC counter"))?;
    if !digits.iter().all(u8::is_ascii_digit) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid raw RTC counter range"));
    }
    std::str::from_utf8(digits).unwrap().parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Invalid raw RTC counter range"))
}

impl CounterClock for Counter {
    fn clock(&mut self) -> io::Result<Sample> {
        let system = clock_floor::sample()?;
        let boot = clock_floor::clock_time(libc::CLOCK_BOOTTIME)?;
        let boot_ns = u64::try_from(boot.seconds).ok()
            .and_then(|seconds| seconds.checked_mul(1_000_000_000))
            .and_then(|seconds| {
                u64::try_from(boot.nanos).ok().filter(|nanos| *nanos < 1_000_000_000)
                    .and_then(|nanos| seconds.checked_add(nanos))
            }).ok_or_else(|| io::Error::other("Cannot read the startup clock for counter qualification"))?;
        Ok(Sample { utc: system.now.seconds, boot_ns, synchronized: system.synchronized })
    }

    fn read_counter(&mut self) -> io::Result<u32> {
        let fd = unsafe {
            libc::openat(self.directory.as_raw_fd(), c"since_epoch".as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        parse_counter(&bounded_read(&file, 31)?)
    }

    fn wait_for_tick(&mut self) {
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn accepts_only_bounded_unsigned_raw_sysfs_counter_text() {
        assert_eq!(parse_counter(b"0\n").unwrap(), 0);
        assert_eq!(parse_counter(b"4294967295\n").unwrap(), u32::MAX);
        let invalid: &[&[u8]] = &[b"", b"0", b"0\n\n", b"-1\n", b"+1\n", b" 1\n", b"4294967296\n"];
        for bytes in invalid {
            assert!(parse_counter(bytes).is_err());
        }
    }

    #[test]
    fn repairs_anchor_bytes_only_with_trusted_state_metadata() {
        let root = Scratch::new();
        let directory = root.directory();
        let mut store = &directory;
        let path = root.0.join("rtc-counter-offset");
        let original: &[u8; 32] =
            b"UKERTC\x01\0\xe8\x03\0\0\0\0\0\0\xd0\x9c\xeb\x6a\0\0\0\0\x2a\x1a\xbc\xa7\0\0\0\0";
        let record = Record::decode(original).unwrap();
        assert_eq!(read_record(&directory).unwrap(), None);
        store.save(record).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o600);
        assert_eq!(fs::read(&path).unwrap(), original.as_slice());
        fs::write(&path, b"damaged record").unwrap();
        assert_eq!(store.read_for_sync().unwrap(), None);
        store.save(record).unwrap();
        assert_eq!(read_record(&directory).unwrap(), Some(record));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(store.save(record).is_err());
        assert!(store.read_for_sync().is_err());
        let outside = root.0.join("other");
        fs::rename(&path, &outside).unwrap();
        symlink(&outside, &path).unwrap();
        assert!(store.save(record).is_err());
        assert_eq!(fs::read(&outside).unwrap(), original.as_slice());
        assert_eq!(fs::read_dir(root.0.as_path()).unwrap().count(), 2);
    }
}
