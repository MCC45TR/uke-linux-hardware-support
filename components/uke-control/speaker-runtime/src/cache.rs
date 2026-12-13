// SPDX-License-Identifier: GPL-2.0-only

use std::ffi::{CStr, CString};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Seek};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::acdb::{generic_data_matches, FILE_SIZE};

const FILE: &CStr = c"Forte_acdb_cal.acdb";
const URL: &str = "https://raw.githubusercontent.com/delano-git/android_vendor_xiaomi_uke/87f59fc5c2ef1ee04e494e5258853d36a3346059/proprietary/odm/etc/acdbdata/Forte/Forte_acdb_cal.acdb";

fn cache_directory(path: &Path) -> io::Result<File> {
    let created = match DirBuilder::new().mode(0o755).create(path) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error),
    };
    let directory = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)?;
    let metadata = directory.metadata()?;
    if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::other("Untrusted generic speaker data cache"));
    }
    if created {
        if unsafe { libc::fchown(directory.as_raw_fd(), 0, 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        directory.set_permissions(Permissions::from_mode(0o755))?;
    }
    Ok(directory)
}

fn open_at(directory: &File, name: &CStr, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(directory.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW, 0o600)
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn verify(file: &mut File, owner: u32, matches: impl Fn(&[u8]) -> bool) -> io::Result<()> {
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::other("Untrusted generic speaker data file"));
    }
    let mut data = Vec::new();
    file.rewind()?;
    file.take((FILE_SIZE + 1) as u64).read_to_end(&mut data)?;
    if !matches(&data) {
        return Err(io::Error::other("Generic speaker data digest or size differs"));
    }
    Ok(())
}

struct Temporary<'cache> {
    directory: &'cache File,
    name: CString,
    file: File,
}

impl<'cache> Temporary<'cache> {
    fn new(directory: &'cache File) -> io::Result<Self> {
        let mut random = [0u8; 8];
        if unsafe { libc::getrandom(random.as_mut_ptr().cast(), random.len(), 0) } != random.len() as isize {
            return Err(io::Error::other("Cannot choose a generic speaker cache filename"));
        }
        let name = CString::new(format!(".generic.{:016x}", u64::from_ne_bytes(random))).unwrap();
        let file = open_at(directory, &name, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL)?;
        Ok(Self { directory, name, file })
    }

    fn publish(&self) -> io::Result<()> {
        let fd = self.directory.as_raw_fd();
        if unsafe { libc::linkat(fd, self.name.as_ptr(), fd, FILE.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.directory.sync_all()
    }
}

impl Drop for Temporary<'_> {
    fn drop(&mut self) {
        unsafe { libc::unlinkat(self.directory.as_raw_fd(), self.name.as_ptr(), 0); }
    }
}

fn prepare(
    directory: &File,
    owner: u32,
    matches: impl Fn(&[u8]) -> bool,
    download: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<bool> {
    let read_flags = libc::O_RDONLY | libc::O_NONBLOCK;
    match open_at(directory, FILE, read_flags) {
        Ok(mut existing) => {
            verify(&mut existing, owner, &matches)?;
            return Ok(false);
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut stage = Temporary::new(directory)?;
    download(&mut stage.file)?;
    verify(&mut stage.file, owner, &matches)?;
    stage.file.set_permissions(Permissions::from_mode(0o444))?;
    stage.file.sync_all()?;
    match stage.publish() {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            verify(&mut open_at(directory, FILE, read_flags)?, owner, &matches)?;
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

fn download(file: &mut File) -> io::Result<()> {
    let result = Command::new("/usr/bin/curl")
        .args([
            "-q", "-fLsS", "--proto", "=https", "--proto-redir", "=https",
            "--connect-timeout", "15", "--max-time", "90",
        ])
        .arg("--max-filesize")
        .arg(FILE_SIZE.to_string())
        .arg(URL)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .status()?;
    if result.success() {
        return Ok(());
    }
    Err(io::Error::other("Generic speaker data download failed"))
}

pub fn run_cli() -> io::Result<&'static str> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::other("Root is required to prepare the generic speaker data cache"));
    }
    let directory = cache_directory(Path::new("/var/cache/uke-speaker-runtime"))?;
    if prepare(&directory, 0, generic_data_matches, download)? {
        Ok("Verified generic speaker DSP data prepared. No unit calibration was copied.")
    } else {
        Ok("The verified generic speaker DSP data is already present.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;

    #[test]
    fn publishes_once_and_refuses_a_corrupt_or_replaced_target() {
        let mut template = *b"/tmp/uke-speaker-cache-Fixture.XXXXXX\0";
        assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
        let path = Path::new(std::ffi::OsStr::from_bytes(&template[..template.len() - 1]));
        let directory = File::open(path).unwrap();
        let owner = unsafe { libc::geteuid() };
        let admitted = |data: &[u8]| data == b"synthetic generic speaker data";
        let file = path.join(FILE.to_str().unwrap());

        assert!(prepare(&directory, owner, admitted, |output| output.write_all(b"bad")).is_err());
        assert_eq!(fs::read_dir(path).unwrap().count(), 0);
        let result = prepare(&directory, owner, admitted, |output| {
            assert!(prepare(&directory, owner, admitted, |inner| {
                inner.write_all(b"synthetic generic speaker data")
            }).unwrap());
            output.write_all(b"synthetic generic speaker data")
        }).unwrap();
        assert!(!result);
        assert_eq!(fs::metadata(&file).unwrap().mode() & 0o777, 0o444);
        assert!(!prepare(&directory, owner, admitted, |_| panic!("download should be skipped")).unwrap());
        assert_eq!(fs::read_dir(path).unwrap().count(), 1);
        fs::remove_file(&file).unwrap();
        symlink(path.join("missing"), &file).unwrap();
        assert!(prepare(&directory, owner, admitted, |_| panic!("symlink should be refused")).is_err());
        fs::remove_dir_all(path).unwrap();
    }
}
