// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use super::policy::PowerKey;

const KEY_POWER: usize = 116;
const KEY_BITS: libc::c_ulong = 0x8060_4521;
const SYN_DROPPED: u16 = 3;
const EV_KEY: u16 = 1;
const EV_SYN: u16 = 0;

#[repr(C)]
struct InputEvent {
    seconds: libc::c_long,
    micros: libc::c_long,
    kind: u16,
    code: u16,
    value: i32,
}

const _: () = {
    assert!(std::mem::size_of::<InputEvent>() == 24);
    assert!(std::mem::offset_of!(InputEvent, kind) == 16);
};

impl InputEvent {
    fn power_key(&self) -> Option<PowerKey> {
        match (self.kind, self.code, self.value) {
            (EV_SYN, SYN_DROPPED, _) => Some(PowerKey::EventsDropped),
            (EV_KEY, code, 1) if usize::from(code) == KEY_POWER => Some(PowerKey::Pressed),
            (EV_KEY, code, 0) if usize::from(code) == KEY_POWER => Some(PowerKey::Released),
            _ => None,
        }
    }
}

pub(super) struct Input(File);

impl Input {
    pub(super) fn power_keys(input: &Path) -> Vec<Self> {
        (0..64).filter_map(|index| {
            let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(input.join(format!("event{index}"))).ok()?;
            let mut keys = [0u8; 96];
            let status = unsafe { libc::ioctl(file.as_raw_fd(), KEY_BITS, keys.as_mut_ptr()) };
            (status >= 0 && keys[KEY_POWER / 8] & (1 << (KEY_POWER % 8)) != 0).then_some(Self(file))
        }).collect()
    }

    pub(super) fn waiter(&self) -> libc::pollfd {
        libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 }
    }

    pub(super) fn drain(&self, mut on_event: impl FnMut(PowerKey)) {
        loop {
            let mut input = MaybeUninit::<InputEvent>::uninit();
            let size = std::mem::size_of::<InputEvent>();
            let read = unsafe { libc::read(self.0.as_raw_fd(), input.as_mut_ptr().cast(), size) };
            if read != size as libc::ssize_t {
                return;
            }
            if let Some(event) = unsafe { input.assume_init() }.power_key() { on_event(event); }
        }
    }
}

pub(super) struct Termination(OwnedFd);

impl Termination {
    pub(super) fn open() -> io::Result<Self> {
        let mut signals = MaybeUninit::<libc::sigset_t>::uninit();
        let raw = unsafe {
            if libc::sigemptyset(signals.as_mut_ptr()) != 0
                || libc::sigaddset(signals.as_mut_ptr(), libc::SIGTERM) != 0
                || libc::sigaddset(signals.as_mut_ptr(), libc::SIGINT) != 0
            {
                return Err(io::Error::last_os_error());
            }
            libc::signalfd(-1, signals.as_ptr(), libc::SFD_CLOEXEC | libc::SFD_NONBLOCK)
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedFd::from_raw_fd(raw) }))
    }

    pub(super) fn waiter(&self) -> libc::pollfd {
        libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 }
    }

    pub(super) fn pending(&self) -> bool {
        let mut signal = MaybeUninit::<libc::signalfd_siginfo>::uninit();
        let size = std::mem::size_of::<libc::signalfd_siginfo>();
        let mut received = false;
        loop {
            let read = unsafe { libc::read(self.0.as_raw_fd(), signal.as_mut_ptr().cast(), size) };
            if read != size as libc::ssize_t { return received; }
            received = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_power_press_release_and_input_drop_events() {
        let event = |kind, code, value| InputEvent { seconds: 0, micros: 0, kind, code, value }.power_key();
        assert!(matches!(event(EV_KEY, 116, 1), Some(PowerKey::Pressed)));
        assert!(matches!(event(EV_KEY, 116, 0), Some(PowerKey::Released)));
        assert!(matches!(event(EV_SYN, SYN_DROPPED, 0), Some(PowerKey::EventsDropped)));
        assert!(event(EV_KEY, 116, 2).is_none());
        assert!(event(EV_KEY, 115, 1).is_none());
        assert!(event(EV_SYN, 116, 1).is_none());
    }
}
