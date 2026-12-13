// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};

// _IOR(0x12, 114, size_t) in the 64-bit x86 and arm64 Linux UAPI.
const BLKGETSIZE64: libc::c_ulong = 0x8008_1272;
const BLKSSZGET: libc::c_ulong = 0x1268;
const BLKPBSZGET: libc::c_ulong = 0x127b;

pub fn capacity(file: &File, device: libc::dev_t) -> io::Result<u64> {
    let block = file.metadata()?;
    if !block.file_type().is_block_device() || block.rdev() != device {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut capacity = 0u64;
    // BLKGETSIZE64 writes one u64 for the verified block-device descriptor.
    if unsafe { libc::ioctl(file.as_raw_fd(), BLKGETSIZE64, &mut capacity) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(capacity)
}

fn sector(file: &File, request: libc::c_ulong) -> io::Result<u32> {
    let mut bytes = 0u32;
    if unsafe { libc::ioctl(file.as_raw_fd(), request, &mut bytes) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if bytes == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

pub(crate) fn logical_sector(file: &File) -> io::Result<u32> {
    sector(file, BLKSSZGET)
}

pub(crate) fn write_aligned(file: &File, bytes: usize) -> bool {
    logical_sector(file).is_ok_and(|size| bytes % size as usize == 0)
        && sector(file, BLKPBSZGET).is_ok_and(|size| bytes % size as usize == 0)
}
