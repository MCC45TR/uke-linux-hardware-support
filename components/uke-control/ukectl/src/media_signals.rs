// SPDX-License-Identifier: MIT

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

fn mask(hangup: bool) -> libc::sigset_t {
    let mut mask = unsafe { std::mem::zeroed() };
    unsafe {
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGINT);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        if hangup { libc::sigaddset(&mut mask, libc::SIGHUP); }
    }
    mask
}

pub(crate) fn unblock() -> io::Result<()> {
    let result = unsafe { libc::pthread_sigmask(libc::SIG_UNBLOCK, &mask(false), std::ptr::null_mut()) };
    if result == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(result)) }
}

pub(crate) struct Signals { pub fd: OwnedFd, previous: libc::sigset_t }

impl Signals {
    pub fn new() -> Result<Self, String> {
        Self::with_hangup(false)
    }

    pub(crate) fn with_hangup(hangup: bool) -> Result<Self, String> {
        let mask = mask(hangup);
        let mut previous = unsafe { std::mem::zeroed() };
        if unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous) } != 0 {
            return Err("Cannot block termination signals".into());
        }
        let signal = unsafe { libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK) };
        if signal < 0 {
            unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &previous, std::ptr::null_mut()); }
            return Err("Cannot observe termination signals".into());
        }
        Ok(Self { fd: unsafe { OwnedFd::from_raw_fd(signal) }, previous })
    }

    pub fn requested(&self) -> bool {
        let mut info = std::mem::MaybeUninit::<libc::signalfd_siginfo>::uninit();
        let size = std::mem::size_of::<libc::signalfd_siginfo>();
        unsafe { libc::read(self.fd.as_raw_fd(), info.as_mut_ptr().cast(), size) == size as isize }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        while self.requested() {}
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.previous, std::ptr::null_mut()); }
    }
}
