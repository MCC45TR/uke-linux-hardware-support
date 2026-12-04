// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};

// _IOR(0x12, 114, size_t) in the 64-bit x86 and arm64 Linux UAPI.
const BLKGETSIZE64: libc::c_ulong = 0x8008_1272;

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
