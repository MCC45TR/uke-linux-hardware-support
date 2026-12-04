// SPDX-License-Identifier: MIT

use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::io;
use std::ptr::{self, NonNull};

use super::target_card;

type Handle = *mut c_void;
type Status = Result<(), i32>;

const AGGREGATE: &CStr = c"Speaker Display Rotation";
const LEGACY: [&CStr; 4] = [
    c"TopLeft Speaker Rotation", c"TopRight Speaker Rotation",
    c"BottomLeft Speaker Rotation", c"BottomRight Speaker Rotation",
];
const LABELS: [&CStr; 4] = [c"0", c"90", c"180", c"270"];
const SND_CTL_NONBLOCK: c_int = 1;
const SND_CTL_ELEM_IFACE_MIXER: c_int = 2;
const SND_CTL_ELEM_TYPE_ENUMERATED: c_int = 3;
const INCONSISTENT: i32 = -libc::EUCLEAN;

#[link(name = "asound")]
unsafe extern "C" {
    fn snd_card_next(index: *mut c_int) -> c_int;
    fn snd_ctl_open(out: *mut Handle, name: *const c_char, mode: c_int) -> c_int;
    fn snd_ctl_close(ctl: Handle) -> c_int;
    fn snd_ctl_card_info_malloc(out: *mut Handle) -> c_int;
    fn snd_ctl_card_info_free(info: Handle);
    fn snd_ctl_card_info(ctl: Handle, info: Handle) -> c_int;
    fn snd_ctl_card_info_get_driver(info: Handle) -> *const c_char;
    fn snd_ctl_card_info_get_name(info: Handle) -> *const c_char;
    fn snd_ctl_subscribe_events(ctl: Handle, subscribe: c_int) -> c_int;
    fn snd_ctl_poll_descriptors(ctl: Handle, descriptors: *mut libc::pollfd, length: c_uint) -> c_int;
    fn snd_ctl_event_malloc(out: *mut Handle) -> c_int;
    fn snd_ctl_event_free(event: Handle);
    fn snd_ctl_read(ctl: Handle, event: Handle) -> c_int;
    fn snd_ctl_elem_info_malloc(out: *mut Handle) -> c_int;
    fn snd_ctl_elem_info_free(info: Handle);
    fn snd_ctl_elem_info_clear(info: Handle);
    fn snd_ctl_elem_info_set_interface(info: Handle, interface: c_int);
    fn snd_ctl_elem_info_set_name(info: Handle, name: *const c_char);
    fn snd_ctl_elem_info(ctl: Handle, info: Handle) -> c_int;
    fn snd_ctl_elem_info_get_type(info: Handle) -> c_int;
    fn snd_ctl_elem_info_get_count(info: Handle) -> c_uint;
    fn snd_ctl_elem_info_get_items(info: Handle) -> c_uint;
    fn snd_ctl_elem_info_set_item(info: Handle, item: c_uint);
    fn snd_ctl_elem_info_get_item_name(info: Handle) -> *const c_char;
    fn snd_ctl_elem_value_malloc(out: *mut Handle) -> c_int;
    fn snd_ctl_elem_value_free(value: Handle);
    fn snd_ctl_elem_value_clear(value: Handle);
    fn snd_ctl_elem_value_set_interface(value: Handle, interface: c_int);
    fn snd_ctl_elem_value_set_name(value: Handle, name: *const c_char);
    fn snd_ctl_elem_read(ctl: Handle, value: Handle) -> c_int;
    fn snd_ctl_elem_write(ctl: Handle, value: Handle) -> c_int;
    fn snd_ctl_elem_value_get_enumerated(value: Handle, index: c_uint) -> c_uint;
    fn snd_ctl_elem_value_set_enumerated(value: Handle, index: c_uint, item: c_uint);
}

fn status(value: i32) -> Status {
    if value < 0 { Err(value) } else { Ok(()) }
}

struct Allocation {
    raw: NonNull<c_void>,
    release: unsafe extern "C" fn(Handle),
}

impl Allocation {
    fn new(
        allocate: unsafe extern "C" fn(*mut Handle) -> c_int,
        release: unsafe extern "C" fn(Handle),
    ) -> Result<Self, i32> {
        let mut raw = ptr::null_mut();
        status(unsafe { allocate(&mut raw) })?;
        Ok(Self { raw: NonNull::new(raw).ok_or(-libc::ENOMEM)?, release })
    }

    fn raw(&self) -> Handle { self.raw.as_ptr() }
}

impl Drop for Allocation {
    fn drop(&mut self) { unsafe { (self.release)(self.raw()); } }
}

struct HandleGuard(NonNull<c_void>);

impl HandleGuard {
    fn raw(&self) -> Handle { self.0.as_ptr() }
}

impl Drop for HandleGuard {
    fn drop(&mut self) { unsafe { snd_ctl_close(self.raw()); } }
}

pub(super) struct Card {
    ctl: HandleGuard,
    info: Allocation,
    value: Allocation,
    event: Allocation,
}

impl Card {
    pub(super) fn open() -> Result<Self, i32> {
        let info = Allocation::new(snd_ctl_card_info_malloc, snd_ctl_card_info_free)?;
        let mut card = None;
        let mut index = -1;
        loop {
            status(unsafe { snd_card_next(&mut index) })?;
            if index < 0 { break; }
            let device = CString::new(format!("hw:{index}")).map_err(|_| -libc::EINVAL)?;
            let mut raw = ptr::null_mut();
            if unsafe { snd_ctl_open(&mut raw, device.as_ptr(), SND_CTL_NONBLOCK) } < 0 {
                continue;
            }
            let handle = HandleGuard(NonNull::new(raw).ok_or(-libc::EIO)?);
            if unsafe { snd_ctl_card_info(handle.raw(), info.raw()) } < 0 {
                continue;
            }
            // The card info allocation owns both strings until the next query.
            let admitted = unsafe {
                let driver = snd_ctl_card_info_get_driver(info.raw());
                let name = snd_ctl_card_info_get_name(info.raw());
                !driver.is_null() && !name.is_null()
                    && target_card(CStr::from_ptr(driver).to_bytes(), CStr::from_ptr(name).to_bytes())
            };
            if admitted {
                if card.is_some() { return Err(-libc::EEXIST); }
                card = Some(handle);
            }
        }
        let ctl = card.ok_or(-libc::ENODEV)?;
        status(unsafe { snd_ctl_subscribe_events(ctl.raw(), 1) })?;
        Ok(Self {
            ctl,
            info: Allocation::new(snd_ctl_elem_info_malloc, snd_ctl_elem_info_free)?,
            value: Allocation::new(snd_ctl_elem_value_malloc, snd_ctl_elem_value_free)?,
            event: Allocation::new(snd_ctl_event_malloc, snd_ctl_event_free)?,
        })
    }

    pub(super) fn descriptor(&self) -> Result<libc::pollfd, i32> {
        let mut descriptor = libc::pollfd { fd: -1, events: 0, revents: 0 };
        let result = unsafe { snd_ctl_poll_descriptors(self.ctl.raw(), &mut descriptor, 1) };
        status(result)?;
        if result != 1 || descriptor.fd < 0 { return Err(-libc::EPROTO); }
        Ok(descriptor)
    }

    pub(super) fn drain(&self) {
        for _ in 0..64 {
            if unsafe { snd_ctl_read(self.ctl.raw(), self.event.raw()) } <= 0 {
                break;
            }
        }
    }

    pub(super) fn synchronize(&mut self, turn: u32) -> Status {
        synchronize(self, turn)
    }

    fn select_value(&mut self, name: &CStr) -> Handle {
        let value = self.value.raw();
        unsafe {
            snd_ctl_elem_value_clear(value);
            snd_ctl_elem_value_set_interface(value, SND_CTL_ELEM_IFACE_MIXER);
            snd_ctl_elem_value_set_name(value, name.as_ptr());
        }
        value
    }
}

trait Mixer {
    // False means that the initial lookup returned ENOENT. Later query
    // failures never turn a present aggregate into a legacy fallback.
    fn validate(&mut self, name: &CStr) -> Result<bool, i32>;
    fn read(&mut self, name: &CStr) -> Result<u32, i32>;
    fn write(&mut self, name: &CStr, turn: u32) -> Status;
}

impl Mixer for Card {
    fn validate(&mut self, name: &CStr) -> Result<bool, i32> {
        let info = self.info.raw();
        let ctl = self.ctl.raw();
        unsafe {
            snd_ctl_elem_info_clear(info);
            snd_ctl_elem_info_set_interface(info, SND_CTL_ELEM_IFACE_MIXER);
            snd_ctl_elem_info_set_name(info, name.as_ptr());
            let initial = snd_ctl_elem_info(ctl, info);
            if initial == -libc::ENOENT { return Ok(false); }
            status(initial)?;
            if snd_ctl_elem_info_get_type(info) != SND_CTL_ELEM_TYPE_ENUMERATED
                || snd_ctl_elem_info_get_count(info) != 1 || snd_ctl_elem_info_get_items(info) != 4
            {
                return Err(-libc::EPROTO);
            }
            for (index, expected) in LABELS.iter().enumerate() {
                snd_ctl_elem_info_set_item(info, index as c_uint);
                status(snd_ctl_elem_info(ctl, info))?;
                let label = snd_ctl_elem_info_get_item_name(info);
                if label.is_null() || CStr::from_ptr(label) != *expected {
                    return Err(-libc::EPROTO);
                }
            }
        }
        Ok(true)
    }

    fn read(&mut self, name: &CStr) -> Result<u32, i32> {
        let value = self.select_value(name);
        status(unsafe { snd_ctl_elem_read(self.ctl.raw(), value) })?;
        Ok(unsafe { snd_ctl_elem_value_get_enumerated(value, 0) })
    }

    fn write(&mut self, name: &CStr, turn: u32) -> Status {
        let value = self.select_value(name);
        unsafe {
            snd_ctl_elem_value_set_enumerated(value, 0, turn);
            status(snd_ctl_elem_write(self.ctl.raw(), value))
        }
    }
}

fn write_verified(mixer: &mut impl Mixer, name: &CStr, turn: u32) -> Status {
    mixer.write(name, turn)?;
    if mixer.read(name)? != turn { return Err(-libc::EIO); }
    Ok(())
}

fn synchronize(mixer: &mut impl Mixer, turn: u32) -> Status {
    if turn >= LABELS.len() as u32 { return Err(-libc::EINVAL); }
    if mixer.validate(AGGREGATE)? {
        return match mixer.read(AGGREGATE) {
            Ok(current) if current == turn => Ok(()),
            Ok(_) | Err(INCONSISTENT) => write_verified(mixer, AGGREGATE, turn),
            Err(error) => Err(error),
        };
    }
    for name in LEGACY {
        if !mixer.validate(name)? { return Err(-libc::ENOENT); }
    }
    for name in LEGACY {
        if mixer.read(name)? != turn {
            write_verified(mixer, name, turn)?;
        }
    }
    Ok(())
}

pub(super) fn error(code: i32) -> io::Error {
    io::Error::from_raw_os_error(-code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fixture {
        aggregate: bool,
        channels: [u32; 4],
        invalid: Option<(&'static CStr, i32)>,
        read_error: Option<i32>,
        fail_write_at: Option<usize>,
        ignore_write: bool,
        writes: Vec<(&'static CStr, u32)>,
        validations: Vec<&'static CStr>,
    }

    fn control(name: &CStr) -> &'static CStr {
        [AGGREGATE].into_iter().chain(LEGACY).find(|expected| *expected == name).unwrap()
    }

    impl Mixer for Fixture {
        fn validate(&mut self, name: &CStr) -> Result<bool, i32> {
            self.validations.push(control(name));
            if let Some((invalid, error)) = self.invalid.filter(|(invalid, _)| *invalid == name) {
                assert_eq!(invalid, name);
                return if error == 0 { Ok(false) } else { Err(error) };
            }
            Ok(name != AGGREGATE || self.aggregate)
        }

        fn read(&mut self, name: &CStr) -> Result<u32, i32> {
            if let Some(error) = self.read_error { return Err(error); }
            if name == AGGREGATE {
                if self.channels.iter().all(|value| *value == self.channels[0]) {
                    return Ok(self.channels[0]);
                }
                return Err(INCONSISTENT);
            }
            Ok(self.channels[LEGACY.iter().position(|control| *control == name).unwrap()])
        }

        fn write(&mut self, name: &CStr, turn: u32) -> Status {
            self.writes.push((control(name), turn));
            if self.fail_write_at == Some(self.writes.len()) { return Err(-libc::EIO); }
            if !self.ignore_write {
                if name == AGGREGATE {
                    self.channels.fill(turn);
                } else {
                    self.channels[LEGACY.iter().position(|control| *control == name).unwrap()] = turn;
                }
            }
            Ok(())
        }
    }

    #[test]
    fn aggregate_resynchronizes_and_never_falls_back_after_an_error() {
        let mut mixer = Fixture { aggregate: true, channels: [1, 3, 1, 1], ..Fixture::default() };
        assert_eq!(synchronize(&mut mixer, 1), Ok(()));
        assert_eq!(mixer.channels, [1; 4]);
        assert_eq!(mixer.writes, [(AGGREGATE, 1)]);
        assert_eq!(synchronize(&mut mixer, 1), Ok(()));
        assert_eq!(mixer.writes.len(), 1);
        for error in [-libc::EPROTO, -libc::ENOENT, -libc::EIO] {
            let mut mixer = Fixture { aggregate: true, invalid: Some((AGGREGATE, error)), ..Fixture::default() };
            assert_eq!(synchronize(&mut mixer, 2), Err(error));
            assert_eq!(mixer.validations, [AGGREGATE]);
            assert!(mixer.writes.is_empty());
        }
        let mut mixer = Fixture { aggregate: true, ignore_write: true, ..Fixture::default() };
        assert_eq!(synchronize(&mut mixer, 2), Err(-libc::EIO));
        assert_eq!(mixer.writes, [(AGGREGATE, 2)]);
    }

    #[test]
    fn validates_all_legacy_controls_before_writing_and_verifies_each_write() {
        let mut mixer = Fixture { invalid: Some((LEGACY[3], 0)), ..Fixture::default() };
        assert_eq!(synchronize(&mut mixer, 3), Err(-libc::ENOENT));
        assert!(mixer.writes.is_empty());
        assert_eq!(mixer.validations, [AGGREGATE, LEGACY[0], LEGACY[1], LEGACY[2], LEGACY[3]]);

        let mut mixer = Fixture { fail_write_at: Some(2), ..Fixture::default() };
        assert_eq!(synchronize(&mut mixer, 3), Err(-libc::EIO));
        assert_eq!(mixer.channels, [3, 0, 0, 0]);
        assert_eq!(mixer.writes, [(LEGACY[0], 3), (LEGACY[1], 3)]);
        mixer.fail_write_at = None;
        assert_eq!(synchronize(&mut mixer, 3), Ok(()));
        assert_eq!(mixer.channels, [3; 4]);
        assert_eq!(mixer.writes.len(), 5);
        mixer.read_error = Some(-libc::EIO);
        assert_eq!(synchronize(&mut mixer, 1), Err(-libc::EIO));
        assert_eq!(mixer.writes.len(), 5);
        assert_eq!(synchronize(&mut mixer, 4), Err(-libc::EINVAL));
    }
}
