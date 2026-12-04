// SPDX-License-Identifier: MIT

use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, Ordering};

static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) { STOPPED.store(true, Ordering::Relaxed); }

pub struct RestoreSignals {
    interrupt: libc::sigaction,
    terminate: libc::sigaction,
}

impl RestoreSignals {
    pub fn install(reason: &str) -> Result<Self, String> {
        STOPPED.store(false, Ordering::Relaxed);
        // The POSIX action contains an empty signal mask and an async-signal-safe handler.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = stop as *const () as usize;
        unsafe { libc::sigemptyset(&mut action.sa_mask); }
        let mut interrupt = MaybeUninit::uninit();
        let mut terminate = MaybeUninit::uninit();
        if unsafe { libc::sigaction(libc::SIGINT, &action, interrupt.as_mut_ptr()) } != 0 {
            return Err(reason.into());
        }
        let interrupt = unsafe { interrupt.assume_init() };
        if unsafe { libc::sigaction(libc::SIGTERM, &action, terminate.as_mut_ptr()) } != 0 {
            unsafe { libc::sigaction(libc::SIGINT, &interrupt, std::ptr::null_mut()); }
            return Err(reason.into());
        }
        Ok(Self { interrupt, terminate: unsafe { terminate.assume_init() } })
    }
}

impl Drop for RestoreSignals {
    fn drop(&mut self) {
        unsafe {
            libc::sigaction(libc::SIGINT, &self.interrupt, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &self.terminate, std::ptr::null_mut());
        }
    }
}

pub fn stopped() -> bool { STOPPED.load(Ordering::Relaxed) }
