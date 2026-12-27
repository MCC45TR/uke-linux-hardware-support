// SPDX-License-Identifier: MIT
// Retained kernel-family admission and interruptible event handling.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use super::protocol::require;

static STOPPED: AtomicBool = AtomicBool::new(false);
static STOP_DESCRIPTOR: AtomicI32 = AtomicI32::new(-1);

pub(super) fn published_unstable_release(release: &str) -> bool {
    let Some(version) = release.strip_suffix("-unstable") else { return false; };
    let Some((family, revision)) = version.split_once('-') else { return false; };
    if !matches!(family, "7.3.1" | "7.3.3" | "7.3.9") { return false; }
    !revision.is_empty() && !revision.starts_with('0') && revision.bytes().all(|byte| byte.is_ascii_digit())
}

pub(super) fn stopped() -> bool { STOPPED.load(Ordering::Relaxed) }

extern "C" fn stop(_: libc::c_int) {
    let error = unsafe { *libc::__errno_location() };
    STOPPED.store(true, Ordering::Relaxed);
    let descriptor = STOP_DESCRIPTOR.load(Ordering::Relaxed);
    if descriptor >= 0 {
        let one = 1u64.to_ne_bytes();
        loop {
            let count = unsafe { libc::write(descriptor, one.as_ptr().cast(), one.len()) };
            if count >= 0 || unsafe { *libc::__errno_location() } != libc::EINTR { break; }
        }
    }
    unsafe { *libc::__errno_location() = error; }
}

pub(super) struct StopWakeup {
    fd: OwnedFd,
    old_term: libc::sigaction,
    old_int: libc::sigaction,
}

impl StopWakeup {
    pub(super) fn install() -> io::Result<Self> {
        require(STOP_DESCRIPTOR.load(Ordering::Relaxed) == -1, "A pogo stop channel is already installed")?;
        let raw = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        require(raw >= 0, "Cannot create the pogo stop notification")?;
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        STOPPED.store(false, Ordering::Relaxed);
        STOP_DESCRIPTOR.store(raw, Ordering::Relaxed);
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = stop as *const () as usize;
        unsafe {
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaddset(&mut action.sa_mask, libc::SIGTERM);
            libc::sigaddset(&mut action.sa_mask, libc::SIGINT);
        }
        let mut term = std::mem::MaybeUninit::<libc::sigaction>::uninit();
        let mut int = std::mem::MaybeUninit::<libc::sigaction>::uninit();
        if unsafe { libc::sigaction(libc::SIGTERM, &action, term.as_mut_ptr()) } != 0 {
            STOP_DESCRIPTOR.store(-1, Ordering::Relaxed);
            return Err(io::Error::other("Cannot install the pogo stop handler"));
        }
        let old_term = unsafe { term.assume_init() };
        if unsafe { libc::sigaction(libc::SIGINT, &action, int.as_mut_ptr()) } != 0 {
            unsafe { libc::sigaction(libc::SIGTERM, &old_term, std::ptr::null_mut()); }
            STOP_DESCRIPTOR.store(-1, Ordering::Relaxed);
            return Err(io::Error::other("Cannot install the pogo interrupt handler"));
        }
        Ok(Self { fd, old_term, old_int: unsafe { int.assume_init() } })
    }

    pub(super) fn fd(&self) -> RawFd { self.fd.as_raw_fd() }
}

impl Drop for StopWakeup {
    fn drop(&mut self) {
        STOP_DESCRIPTOR.store(-1, Ordering::Relaxed);
        unsafe {
            libc::sigaction(libc::SIGINT, &self.old_int, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &self.old_term, std::ptr::null_mut());
        }
    }
}

fn wait_with(request: RawFd, stop: RawFd, poll: impl FnOnce(&mut [libc::pollfd; 2]) -> io::Result<i32>) -> io::Result<()> {
    let mut fds = [
        libc::pollfd { fd: request, events: libc::POLLPRI | libc::POLLERR, revents: 0 },
        libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
    ];
    let count = match poll(&mut fds) {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(()),
        Err(_) => return Err(io::Error::other("Cannot wait for a pogo authentication event")),
        Ok(count) => count,
    };
    require(count > 0, "Cannot wait for a pogo authentication event")?;
    if fds[1].revents & libc::POLLIN != 0 {
        STOPPED.store(true, Ordering::Relaxed);
        return Ok(());
    }
    require(fds[1].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) == 0, "The pogo stop notification was removed")?;
    require(fds[0].revents & (libc::POLLHUP | libc::POLLNVAL) == 0, "The pogo authentication bridge was removed")?;
    require(fds[0].revents & libc::POLLPRI != 0, "The pogo authentication bridge has no valid event")
}

pub(super) fn wait(request: RawFd, stop: RawFd) -> io::Result<()> {
    wait_with(request, stop, |fds| {
        let count = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if count < 0 { Err(io::Error::last_os_error()) } else { Ok(count) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_current_uke_bridge_revisions_only_with_the_unstable_abi() {
        for version in ["7.3.9-58-unstable", "7.3.9-60-unstable"] {
            assert!(published_unstable_release(version));
        }
        for version in ["7.3.9-0-unstable", "7.3.9-01-unstable", "7.3.9-58", "7.3.9-58-unstable-extra", "7.4.0-1-unstable"] {
            assert!(!published_unstable_release(version));
        }
    }

    #[test]
    fn retains_published_families_and_fails_closed_on_bridge_removal() {
        for release in ["7.3.1-12204-unstable", "7.3.3-28-unstable"] {
            assert!(published_unstable_release(release));
        }
        for release in ["7.3.6-46-unstable", "7.3.1-01-unstable", "7.3.3-0-unstable", "7.3.3-28"] {
            assert!(!published_unstable_release(release));
        }
        assert!(wait_with(17, 18, |fds| {
            assert_eq!(fds[0].events, libc::POLLPRI | libc::POLLERR);
            assert_eq!(fds[1].events, libc::POLLIN);
            fds[0].revents = libc::POLLPRI;
            Ok(1)
        }).is_ok());
        assert!(wait_with(17, 18, |fds| { fds[0].revents = libc::POLLHUP; Ok(1) }).is_err());
        assert!(wait_with(17, 18, |fds| { fds[0].revents = libc::POLLERR; Ok(1) }).is_err());
    }

    #[test]
    fn stop_signals_interrupt_poll_and_release_the_wakeup_channel() {
        // Signal handlers are process-wide. Keep them out of parallel tests.
        const CHILD: &str = "UKE_POGO_STOP_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "pogo_auth::runtime::tests::stop_signals_interrupt_poll_and_release_the_wakeup_channel"])
                .env(CHILD, "1").output().unwrap();
            assert!(result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
                "isolated stop test failed: {result:?}");
            return;
        }
        for signal in [libc::SIGTERM, libc::SIGINT] {
            let wake = StopWakeup::install().unwrap();
            assert!(!stopped());
            assert!(StopWakeup::install().is_err());
            assert_eq!(unsafe { libc::raise(signal) }, 0);
            assert!(stopped());
            let mut event = libc::pollfd { fd: wake.fd(), events: libc::POLLIN, revents: 0 };
            assert_eq!(unsafe { libc::poll(&mut event, 1, 0) }, 1);
            assert_eq!(event.revents, libc::POLLIN);
            wait(-1, wake.fd()).unwrap();
            drop(wake);
            assert_eq!(STOP_DESCRIPTOR.load(Ordering::Relaxed), -1);
        }
    }
}
