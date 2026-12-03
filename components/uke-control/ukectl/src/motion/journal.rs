// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};
use std::ffi::CStr;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::ownership::{self, Setting};

const JOURNAL: &CStr = c"ownership.json";
const PENDING: &CStr = c"ownership.json.new";
const LIMIT: u64 = 16_384;

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Record {
    pub(super) version: u32,
    pub(super) path: String,
    pub(super) inode: u64,
    pub(super) device: u64,
    pub(super) major: u32,
    pub(super) minor: u32,
    pub(super) settings: Vec<Setting>,
}

impl Record {
    pub(super) fn decode(input: &[u8]) -> io::Result<Self> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        let value = crate::state::strict_json(input, 16).map_err(|_| invalid())?;
        let record: Self = serde_json::from_value(value).map_err(|_| invalid())?;
        if record.version != 1 || !ownership::valid(&record.settings) { return Err(invalid()); }
        Ok(record)
    }
}

pub(super) struct Journal {
    directory: File,
    uid: u32,
}

impl Journal {
    pub(super) fn open(path: &Path, uid: u32) -> io::Result<Self> {
        let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
        let info = directory.metadata()?;
        if info.uid() != uid || info.mode() & 0o777 != 0o700 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Self { directory, uid })
    }

    fn open_at(&self, name: &CStr, flags: libc::c_int) -> io::Result<File> {
        // A fixed filename is resolved relative to the pinned journal directory.
        let fd = unsafe { libc::openat(self.directory.as_raw_fd(), name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600 as libc::mode_t) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub(super) fn load(&self) -> io::Result<Option<Vec<u8>>> {
        let file = match self.open_at(JOURNAL, libc::O_RDONLY | libc::O_NONBLOCK) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let info = file.metadata()?;
        if !info.is_file() || info.uid() != self.uid || info.mode() & 0o777 != 0o600
            || info.nlink() != 1 || info.len() > LIMIT
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut bytes = Vec::with_capacity(info.len() as usize);
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != info.len() { return Err(io::ErrorKind::InvalidData.into()); }
        Ok(Some(bytes))
    }

    fn unlink(&self, name: &CStr) -> io::Result<()> {
        // Only the fixed journal or its staging file can be removed here.
        if unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn remove_trusted(&self, name: &CStr) -> io::Result<bool> {
        let mut raw = MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstatat(self.directory.as_raw_fd(), name.as_ptr(), raw.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            let error = io::Error::last_os_error();
            return if error.kind() == io::ErrorKind::NotFound { Ok(false) } else { Err(error) };
        }
        let info = unsafe { raw.assume_init() };
        if info.st_mode & libc::S_IFMT != libc::S_IFREG || info.st_uid != self.uid
            || info.st_mode & 0o777 != 0o600 || info.st_nlink != 1
            || !(0..=LIMIT as i64).contains(&info.st_size)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        self.unlink(name)?;
        Ok(true)
    }

    pub(super) fn discard_pending(&self) -> io::Result<()> {
        self.remove_trusted(PENDING).map(|_| ())
    }

    pub(super) fn save(&self, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() as u64 > LIMIT { return Err(io::ErrorKind::InvalidInput.into()); }
        let mut file = self.open_at(PENDING, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
        let fd = self.directory.as_raw_fd();
        let result = file.write_all(bytes).and_then(|()| file.sync_all()).and_then(|()| {
            // An existing ownership journal must survive every rejected attempt.
            if unsafe { libc::renameat2(fd, PENDING.as_ptr(), fd, JOURNAL.as_ptr(), libc::RENAME_NOREPLACE) } != 0 {
                return Err(io::Error::last_os_error());
            }
            self.directory.sync_all()
        });
        if result.is_err() { let _ = self.unlink(PENDING); }
        result
    }

    pub(super) fn clear(&self) -> io::Result<()> {
        if self.remove_trusted(JOURNAL)? { self.directory.sync_all()?; }
        Ok(())
    }
}
