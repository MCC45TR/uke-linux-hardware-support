// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub(crate) const IN: usize = 1;
pub(crate) const OUT: usize = 2;

// Linux asm-generic ioctl encoding used by both aarch64 and x86_64.
pub(crate) const fn request(direction: usize, group: u8, nr: u8, size: usize) -> libc::c_ulong {
    ((direction << 30) | (size << 16) | ((group as usize) << 8) | nr as usize) as libc::c_ulong
}

pub(crate) fn status(status: libc::c_int) -> io::Result<()> {
    if status < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

pub(crate) fn exact_cells<const N: usize>(path: &Path) -> io::Result<[u8; N]> {
    let mut file = File::open(path)?;
    let mut data = [0; N];
    file.read_exact(&mut data)?;
    if file.read(&mut [0; 1])? != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Extra device-tree bytes"));
    }
    Ok(data)
}

pub(crate) fn compatible(path: &Path, token: &[u8]) -> bool {
    let Ok(file) = File::open(path) else { return false; };
    let mut data = Vec::new();
    file.take(4097).read_to_end(&mut data).is_ok()
        && data.len() <= 4096
        && data.last() == Some(&0)
        && data.split(|&byte| byte == 0).any(|entry| entry == token)
}
