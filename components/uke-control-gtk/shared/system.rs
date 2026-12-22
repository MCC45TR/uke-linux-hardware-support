// SPDX-License-Identifier: MIT
use std::{ffi::CStr, mem::MaybeUninit};
pub fn release() -> Option<String> {
    let mut name = MaybeUninit::<libc::utsname>::uninit();
    // uname initializes all fields and terminates release on success.
    let name = unsafe {
        if libc::uname(name.as_mut_ptr()) != 0 {
            return None;
        }
        name.assume_init()
    };
    let s = unsafe { CStr::from_ptr(name.release.as_ptr()) }
        .to_str()
        .ok()?;
    if !s.as_bytes().first()?.is_ascii_digit()
        || s.contains("..")
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
    {
        return None;
    }
    Some(s.to_owned())
}
