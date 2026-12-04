// SPDX-License-Identifier: MIT
// Protected descriptor rules from Uke's device-local firmware importer.

use std::ffi::{CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};

pub(super) const MAXIMUM: usize = 32 * 1024 * 1024;
type Result<T> = io::Result<T>;

pub(super) fn require(valid: bool, reason: &'static str) -> Result<()> {
    valid.then_some(()).ok_or_else(|| io::Error::other(reason))
}

pub(super) fn trusted(file: &File, owner: libc::uid_t, directory: bool) -> Result<()> {
    let info = file.metadata()?;
    let preferred = if directory { info.is_dir() } else { info.is_file() && info.nlink() == 1 };
    require(preferred && info.uid() == owner && info.mode() & 0o022 == 0, "Protected root-owned descriptor required")
}

fn open_at(root: RawFd, name: &CStr, flags: libc::c_int) -> Result<File> {
    let raw = unsafe { libc::openat(root, name.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, 0o600 as libc::mode_t) };
    if raw < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(raw) })
}

pub(super) fn component(name: &str) -> bool {
    !name.is_empty() && name.len() < 128 && !name.starts_with('.')
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
}

pub(super) fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(io::Error::other("Cannot establish firmware consumer path state")),
    }
}

pub(super) fn read_exact(file: &File, length: usize, offset: u64) -> Result<Vec<u8>> {
    require((1..=MAXIMUM).contains(&length) && offset <= i64::MAX as u64 - length as u64, "Bounded file read required")?;
    let mut bytes = vec![0; length];
    file.read_exact_at(&mut bytes, offset).map_err(|_| io::Error::other("Incomplete read-only firmware read"))?;
    Ok(bytes)
}

pub(super) struct Directory { file: File, owner: libc::uid_t }

impl Directory {
    pub(super) fn open(path: &Path, create: bool) -> Result<Self> {
        let mut items = path.components();
        require(items.next() == Some(Component::RootDir), "Absolute normalized directory required")?;
        let mut normalized = PathBuf::from("/");
        for item in items.clone() {
            let Component::Normal(name) = item else { return Err(io::Error::other("Unsafe directory component")); };
            normalized.push(name);
        }
        require(normalized.as_os_str() == path.as_os_str(), "Absolute normalized directory required")?;
        let file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open("/")?;
        let mut result = Self { file, owner: 0 };
        for item in items {
            let name = CString::new(item.as_os_str().as_encoded_bytes()).map_err(|_| io::Error::other("Unsafe directory component"))?;
            if create {
                match result.mkdir(&name) {
                    Ok(()) => (),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(_) => return Err(io::Error::other("Cannot create firmware directory")),
                }
            }
            result = result.child(&name)?;
        }
        Ok(result)
    }

    pub(super) fn raw(&self) -> RawFd { self.file.as_raw_fd() }

    pub(super) fn mkdir(&self, name: &CStr) -> Result<()> {
        if unsafe { libc::mkdirat(self.raw(), name.as_ptr(), 0o700) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn child(&self, name: &CStr) -> Result<Self> {
        let file = open_at(self.raw(), name, libc::O_RDONLY | libc::O_DIRECTORY)?;
        trusted(&file, self.owner, true)?;
        Ok(Self { file, owner: self.owner })
    }

    pub(super) fn sync(&self) -> Result<()> { self.file.sync_all() }

    pub(super) fn file(&self, name: &CStr, flags: libc::c_int) -> Result<File> {
        let file = open_at(self.raw(), name, flags | libc::O_NONBLOCK)?;
        trusted(&file, self.owner, false)?;
        Ok(file)
    }

    pub(super) fn read(&self, name: &CStr, maximum: usize) -> Result<Vec<u8>> {
        let file = self.file(name, libc::O_RDONLY)?;
        let length = file.metadata()?.len();
        require(length > 0 && length <= maximum as u64, "Cannot stat bounded firmware file")?;
        read_exact(&file, length as usize, 0)
    }

    #[cfg(test)]
    pub(super) fn fixture(path: &Path) -> Result<Self> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
        let owner = unsafe { libc::geteuid() };
        trusted(&file, owner, true)?;
        Ok(Self { file, owner })
    }
}

pub(super) fn read_file(path: &Path, maximum: usize) -> Result<Vec<u8>> {
    let parent = path.parent().ok_or_else(|| io::Error::other("Absolute normalized directory required"))?;
    let name = path.file_name().ok_or_else(|| io::Error::other("Invalid fixed firmware filename"))?;
    let name = CString::new(name.as_encoded_bytes()).map_err(|_| io::Error::other("Invalid fixed firmware filename"))?;
    Directory::open(parent, false)?.read(&name, maximum)
}
