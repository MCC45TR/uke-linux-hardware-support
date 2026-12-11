// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use super::policy::{Key, KeyEvent};

const KEY_POWER: usize = 116;
const KEY_VOLUMEUP: usize = 115;
const KEY_BITS: libc::c_ulong = 0x8060_4521;
const INPUT_NAME: libc::c_ulong = 0x8080_4506;
const SYN_DROPPED: u16 = 3;
const SYN_REPORT: u16 = 0;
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
    fn key_event(&self, accepts_power: bool, accepts_volume: bool) -> Option<KeyEvent> {
        if self.kind == EV_SYN && self.code == SYN_DROPPED {
            return Some(KeyEvent::EventsDropped);
        }
        if self.kind != EV_KEY {
            return None;
        }
        let key = match usize::from(self.code) {
            KEY_POWER if accepts_power => Key::Power,
            KEY_VOLUMEUP if accepts_volume => Key::VolumeUp,
            _ => return None,
        };
        match self.value {
            1 => Some(KeyEvent::Pressed(key)),
            0 => Some(KeyEvent::Released(key)),
            _ => None,
        }
    }
}

pub(super) struct Input {
    file: File,
    pub(super) index: usize,
    pub(super) accepts_power: bool,
    pub(super) accepts_volume: bool,
    desynced: bool,
}

impl Input {
    pub(super) fn discover(input: &Path, existing: &[Self]) -> Vec<Self> {
        (0..64).filter_map(|index| {
            if existing.iter().any(|device| device.index == index) {
                return None;
            }
            let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(input.join(format!("event{index}"))).ok()?;
            let mut keys = [0u8; 96];
            let status = unsafe { libc::ioctl(file.as_raw_fd(), KEY_BITS, keys.as_mut_ptr()) };
            let supports = |key| status >= 0 && keys[key / 8] & (1u8 << (key % 8)) != 0;
            let accepts_power = supports(KEY_POWER);
            let accepts_volume = supports(KEY_VOLUMEUP) && is_gpio_keys(&file);
            (accepts_power || accepts_volume).then_some(Self {
                file, index, accepts_power, accepts_volume, desynced: false,
            })
        }).collect()
    }

    pub(super) fn waiter(&self) -> libc::pollfd {
        libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 }
    }

    pub(super) fn drain(&mut self, mut on_event: impl FnMut(KeyEvent)) {
        loop {
            let mut input = MaybeUninit::<InputEvent>::uninit();
            let size = std::mem::size_of::<InputEvent>();
            let read = unsafe { libc::read(self.file.as_raw_fd(), input.as_mut_ptr().cast(), size) };
            if read != size as libc::ssize_t {
                return;
            }
            let input = unsafe { input.assume_init() };
            if self.desynced {
                if input.kind == EV_SYN && input.code == SYN_REPORT {
                    self.desynced = false;
                }
                continue;
            }
            if let Some(event) = input.key_event(self.accepts_power, self.accepts_volume) {
                self.desynced = event == KeyEvent::EventsDropped;
                on_event(event);
            }
        }
    }
}

fn is_gpio_keys(file: &File) -> bool {
    let mut name = [0u8; 128];
    let size = unsafe { libc::ioctl(file.as_raw_fd(), INPUT_NAME, name.as_mut_ptr()) };
    size > 0 && name.split(|byte| *byte == 0).next() == Some(b"gpio-keys".as_slice())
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
    fn accepts_only_eligible_press_release_and_input_drop_events() {
        let event = |kind, code, value| InputEvent { seconds: 0, micros: 0, kind, code, value }.key_event(true, true);
        assert_eq!(event(EV_KEY, 116, 1), Some(KeyEvent::Pressed(Key::Power)));
        assert_eq!(event(EV_KEY, 116, 0), Some(KeyEvent::Released(Key::Power)));
        assert_eq!(event(EV_KEY, 115, 1), Some(KeyEvent::Pressed(Key::VolumeUp)));
        assert_eq!(event(EV_KEY, 115, 0), Some(KeyEvent::Released(Key::VolumeUp)));
        assert_eq!(event(EV_SYN, SYN_DROPPED, 0), Some(KeyEvent::EventsDropped));
        assert!(event(EV_KEY, 116, 2).is_none());
        assert!(event(EV_KEY, 115, 2).is_none());
        assert!(event(EV_KEY, 114, 1).is_none());
        assert!(event(EV_SYN, 116, 1).is_none());
        assert!(InputEvent { seconds: 0, micros: 0, kind: EV_KEY, code: 115, value: 1 }
            .key_event(true, false).is_none());
    }
}
