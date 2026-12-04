// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

pub(crate) const PROTECTED_MOUNT: libc::c_ulong = libc::ST_RDONLY | libc::ST_NODEV | libc::ST_NOSUID | libc::ST_NOEXEC;

pub(crate) fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)
}

pub(crate) fn open_child(parent: &File, name: &CStr, kind_flags: libc::c_int) -> io::Result<File> {
    // The parent directory is pinned, and the child is opened without following symlinks.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(),
        libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | kind_flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(crate) fn matches_partition(mount_dev: u64, partition_dev: u64, block: bool) -> bool {
    block && mount_dev == partition_dev
}

pub(crate) fn protected_flags(flags: libc::c_ulong) -> bool {
    flags & PROTECTED_MOUNT == PROTECTED_MOUNT
}

pub(crate) enum AdmissionError {
    Open,
    Device,
    Flags,
}

pub(crate) fn open_factory() -> Result<(File, u64), AdmissionError> {
    let root = open_directory(Path::new("/mnt/vendor/persist")).map_err(|_| AdmissionError::Open)?;
    let mount_dev = root.metadata().map_err(|_| AdmissionError::Device)?.dev();
    let node = fs::metadata("/dev/disk/by-partlabel/persist").map_err(|_| AdmissionError::Device)?;
    let device = node.rdev();
    let block = node.file_type().is_block_device();
    if !matches_partition(mount_dev, device, block) {
        return Err(AdmissionError::Device);
    }
    let mut flags = MaybeUninit::<libc::statvfs>::uninit();
    // fstatvfs fills the output structure for the pinned mount on success.
    if unsafe { libc::fstatvfs(root.as_raw_fd(), flags.as_mut_ptr()) } != 0
        || !protected_flags(unsafe { flags.assume_init() }.f_flag)
    {
        return Err(AdmissionError::Flags);
    }
    Ok((root, device))
}
