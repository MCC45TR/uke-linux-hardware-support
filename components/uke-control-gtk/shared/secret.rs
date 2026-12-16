// SPDX-License-Identifier: MIT
//! A dedicated mapping avoids unlocking another allocation on the same page.
use std::{ptr::NonNull, slice};
pub const MAX: usize = 4096;
const CAP: usize = MAX + 1;
pub struct Secret(NonNull<u8>);
// The unique owner can transfer the mapping to the pipe writer.
unsafe impl Send for Secret {}
impl Secret {
    pub fn new() -> Option<Self> {
        unsafe {
            let p = libc::mmap(
                std::ptr::null_mut(),
                CAP,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            if p == libc::MAP_FAILED {
                return None;
            }
            if libc::mlock(p, CAP) != 0
                || libc::madvise(p, CAP, libc::MADV_DONTDUMP) != 0
                || libc::madvise(p, CAP, libc::MADV_DONTFORK) != 0
            {
                libc::munmap(p, CAP);
                return None;
            }
            Some(Self(NonNull::new(p.cast())?))
        }
    }
    pub fn bytes(&mut self) -> &mut [u8] {
        // This anonymous, initially zeroed mapping lives as long as self.
        unsafe { slice::from_raw_parts_mut(self.0.as_ptr(), CAP) }
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        for b in self.bytes() {
            unsafe { std::ptr::write_volatile(b, 0) }
        }
        unsafe {
            libc::munmap(self.0.as_ptr().cast(), CAP);
        }
    }
}
