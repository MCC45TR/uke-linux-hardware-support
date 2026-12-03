// SPDX-License-Identifier: MIT

use std::ffi::{CStr, CString};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use super::{Filesystem, Profile};

pub(crate) struct Directory {
    file: File,
    uid: libc::uid_t,
}

pub(crate) struct TemporaryFile<'a> {
    directory: &'a Directory,
    name: CString,
    file: File,
    committed: bool,
}

impl TemporaryFile<'_> {
    pub(crate) fn file(&self) -> &File { &self.file }

    pub(crate) fn commit(mut self, name: &CStr, final_check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.file.sync_all()?;
        final_check()?;
        let dir = self.directory.raw_fd();
        if unsafe { libc::renameat(dir, self.name.as_ptr(), dir, name.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.committed = true;
        self.directory.sync()
    }

    pub(crate) fn commit_once(mut self, name: &CStr) -> io::Result<()> {
        self.file.sync_all()?;
        let dir = self.directory.raw_fd();
        if unsafe { libc::renameat2(dir, self.name.as_ptr(), dir, name.as_ptr(), libc::RENAME_NOREPLACE) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.committed = true;
        self.directory.sync()
    }
}

impl Drop for TemporaryFile<'_> {
    fn drop(&mut self) {
        if !self.committed {
            unsafe { libc::unlinkat(self.directory.raw_fd(), self.name.as_ptr(), 0) };
        }
    }
}

fn trusted(file: &File, uid: libc::uid_t, directory: bool) -> io::Result<()> {
    let metadata = file.metadata()?;
    let expected_type = if directory { metadata.is_dir() } else { metadata.is_file() && metadata.nlink() == 1 };
    if !expected_type || metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Unsafe profile ownership or type"));
    }
    Ok(())
}

fn open_at(directory: &File, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(),
        flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK, 0o600 as libc::mode_t) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(crate) fn lock_file(file: &File, shared: bool) -> io::Result<()> {
    let operation = (if shared { libc::LOCK_SH } else { libc::LOCK_EX }) | libc::LOCK_NB;
    if unsafe { libc::flock(file.as_raw_fd(), operation) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) struct ConfigurationLock<'a>(&'a File);

impl<'a> ConfigurationLock<'a> {
    pub(super) fn acquire(file: &'a File) -> io::Result<Self> {
        lock_file(file, false)?;
        Ok(Self(file))
    }
}

impl Drop for ConfigurationLock<'_> {
    fn drop(&mut self) {
        // Another thread can fork while this descriptor is live. Release the
        // shared open-file description explicitly before dropping our copy.
        loop {
            if unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) } == 0
                || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted
            {
                break;
            }
        }
    }
}

pub(crate) fn bounded_read(file: &File, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Profile input unreadable or oversized"));
    }
    Ok(bytes)
}

impl Directory {
    pub(crate) fn open(path: &Path, create: bool) -> io::Result<Self> {
        let mut normal = PathBuf::from("/");
        let mut components = path.components();
        if components.next() != Some(Component::RootDir) { return Err(io::ErrorKind::InvalidInput.into()); }
        for component in components.clone() {
            let Component::Normal(name) = component else { return Err(io::ErrorKind::InvalidInput.into()); };
            normal.push(name);
        }
        if path.as_os_str() != normal.as_os_str() { return Err(io::ErrorKind::InvalidInput.into()); }
        let mut file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open("/")?;
        for component in components {
            let name = CString::new(component.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
            if create && unsafe { libc::mkdirat(file.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
            }
            file = open_at(&file, &name, libc::O_RDONLY | libc::O_DIRECTORY)?;
            trusted(&file, 0, true)?;
        }
        Ok(Self { file, uid: 0 })
    }

    pub(crate) fn file(&self, name: &CStr, flags: libc::c_int) -> io::Result<File> {
        let file = open_at(&self.file, name, flags)?;
        trusted(&file, self.uid, false)?;
        Ok(file)
    }

    pub(crate) fn lock(&self, shared: bool) -> io::Result<File> {
        let flags = if shared { libc::O_RDONLY } else { libc::O_RDWR | libc::O_CREAT };
        let file = self.file(c"lock", flags)?;
        lock_file(&file, shared)?;
        Ok(file)
    }

    pub(crate) fn raw_fd(&self) -> libc::c_int { self.file.as_raw_fd() }
    pub(crate) fn sync(&self) -> io::Result<()> { self.file.sync_all() }

    pub(crate) fn optional_file(&self, name: &CStr, flags: libc::c_int) -> io::Result<Option<File>> {
        match self.file(name, flags) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn child(&self, name: &CStr, create: Option<libc::mode_t>) -> io::Result<Option<Self>> {
        let created_mode = if let Some(mode) = create {
            if unsafe { libc::mkdirat(self.raw_fd(), name.as_ptr(), mode) } == 0 {
                Some(mode)
            } else {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::AlreadyExists { return Err(error); }
                None
            }
        } else { None };
        let file = match open_at(&self.file, name, libc::O_RDONLY | libc::O_DIRECTORY) {
            Ok(file) => file,
            Err(error) if create.is_none() && error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        trusted(&file, self.uid, true)?;
        if let Some(mode) = created_mode {
            file.set_permissions(Permissions::from_mode(mode))?;
            file.sync_all()?;
            self.sync()?;
        }
        Ok(Some(Self { file, uid: self.uid }))
    }

    pub(super) fn read(&self, name: &CStr, limit: u64) -> io::Result<Option<Vec<u8>>> {
        self.optional_file(name, libc::O_RDONLY)?.map(|file| bounded_read(&file, limit)).transpose()
    }

    pub(crate) fn temporary(&self, prefix: &str) -> io::Result<TemporaryFile<'_>> {
        let mut random = [0u8; 8];
        if unsafe { libc::getrandom(random.as_mut_ptr().cast(), random.len(), 0) } != random.len() as libc::ssize_t {
            return Err(io::Error::other("Cannot allocate protected state staging name"));
        }
        let name = CString::new(format!("{prefix}{}", u64::from_ne_bytes(random)))
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let file = self.file(&name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
        Ok(TemporaryFile { directory: self, name, file, committed: false })
    }

    pub(crate) fn write(&self, name: &CStr, pending: &CStr, bytes: &[u8]) -> io::Result<()> {
        // Validate an interrupted temporary file before any content changes.
        let mut file = self.file(pending, libc::O_WRONLY | libc::O_CREAT)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        file.set_len(0)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        let dir = self.raw_fd();
        if unsafe { libc::renameat(dir, pending.as_ptr(), dir, name.as_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.sync()
    }

    pub(super) fn profile(&self) -> io::Result<Option<Profile>> {
        self.read(c"profile", 128)?.map(|bytes| {
            Profile::parse_state(&bytes).map_err(|message| io::Error::new(io::ErrorKind::InvalidData, message))
        }).transpose()
    }

    pub(super) fn grow_once(&self, filesystem: Filesystem, resize: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        const NAME: &CStr = c"online-grow-complete";
        let expected = format!("format=1\nfilesystem={}\n", filesystem.name());
        if let Some(bytes) = self.read(NAME, 128)? {
            if bytes != expected.as_bytes() {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "Filesystem completion record differs"));
            }
            return Ok(());
        }
        if filesystem != Filesystem::F2fs { resize()?; }
        self.write(NAME, c"online-grow-complete.tmp", expected.as_bytes())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    pub(crate) struct Scratch(pub(crate) PathBuf);

    impl Scratch {
        pub(crate) fn new() -> Self {
            let mut path = *b"/tmp/uke-install-store.XXXXXX\0";
            assert!(!unsafe { libc::mkdtemp(path.as_mut_ptr().cast()) }.is_null());
            let path = CStr::from_bytes_with_nul(&path).unwrap().to_bytes();
            Self(std::ffi::OsStr::from_bytes(path).into())
        }

        pub(crate) fn directory(&self) -> Directory {
            Directory { file: File::open(&self.0).unwrap(), uid: unsafe { libc::geteuid() } }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn recovers_trusted_pending_profile_and_rejects_link_substitutions() {
        let root = Scratch::new();
        let state = root.directory();
        let write = || state.write(c"profile", c"profile.tmp", b"format=1\nroot=linux\n");
        assert_eq!(state.profile().unwrap(), None);
        let outside = root.0.join("unrelated");
        let pending = root.0.join("profile.tmp");
        fs::write(&outside, b"preserved").unwrap();
        symlink(&outside, &pending).unwrap();
        assert!(write().is_err());
        fs::remove_file(&pending).unwrap();
        fs::hard_link(&outside, &pending).unwrap();
        assert!(write().is_err());
        fs::remove_file(&pending).unwrap();
        assert_eq!(fs::read(&outside).unwrap(), b"preserved");
        fs::write(&pending, b"interrupted").unwrap();
        write().unwrap();
        assert_eq!(state.profile().unwrap(), Some(Profile::Linux));
        fs::set_permissions(root.0.join("profile"), Permissions::from_mode(0o666)).unwrap();
        assert!(state.profile().is_err());
    }

    #[test]
    fn persists_only_verified_growth_and_preserves_prior_f2fs_handling() {
        for filesystem in [Filesystem::Ext4, Filesystem::Xfs, Filesystem::Btrfs, Filesystem::F2fs] {
            let root = Scratch::new();
            let state = root.directory();
            let count = std::cell::Cell::new(0);
            if filesystem != Filesystem::F2fs {
                assert!(state.grow_once(filesystem, || Err(io::Error::other("fixture failure"))).is_err());
                assert!(!root.0.join("online-grow-complete").exists());
            }
            let grow = || { count.set(count.get() + 1); Ok(()) };
            state.grow_once(filesystem, grow).unwrap();
            state.grow_once(filesystem, grow).unwrap();
            assert_eq!(count.get(), if filesystem == Filesystem::F2fs { 0 } else { 1 });
            assert_eq!(state.read(c"online-grow-complete", 128).unwrap().unwrap(),
                format!("format=1\nfilesystem={}\n", filesystem.name()).as_bytes());
        }
    }
}
