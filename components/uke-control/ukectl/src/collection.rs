// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs::File;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;

pub const MIB: usize = 1 << 20;
pub const DISK_RESERVE: u64 = 256 * MIB as u64;

pub fn available(file: &File) -> Result<u64, String> {
    let mut data = MaybeUninit::<libc::statvfs>::uninit();
    // fstatvfs initializes data on success.
    if unsafe { libc::fstatvfs(file.as_raw_fd(), data.as_mut_ptr()) } != 0 {
        return Err("Cannot inspect collection filesystem".into());
    }
    let data = unsafe { data.assume_init() };
    if data.f_files != 0 && data.f_favail == 0 {
        return Ok(0);
    }
    Ok(data.f_bavail.saturating_mul(data.f_frsize))
}

pub fn utc_now() -> Result<String, String> {
    let mut utc = MaybeUninit::<libc::tm>::uninit();
    let mut text = [0; 32];
    // time, gmtime_r and strftime operate on valid local storage below.
    let length = unsafe {
        let time = libc::time(std::ptr::null_mut());
        if libc::gmtime_r(&time, utc.as_mut_ptr()).is_null() {
            return Err("UTC clock unavailable".into());
        }
        libc::strftime(text.as_mut_ptr(), text.len(), c"%Y-%m-%dT%H:%M:%SZ".as_ptr(), utc.as_ptr())
    };
    if length == 0 {
        return Err("UTC clock formatting failed".into());
    }
    Ok(unsafe { CStr::from_ptr(text.as_ptr()) }.to_string_lossy().into_owned())
}
