// SPDX-License-Identifier: GPL-2.0-only
// Preserve the command and status metadata checks in Uke's stock helper.

use std::ffi::{c_char, c_int, c_uchar, c_uint, c_void, CStr};
use std::ptr::{self, NonNull};

use crate::calibration::Result;
use crate::provision::{State, FRAME_SIZE, REJECTED};

const PROVISIONING: &CStr = c"FS19xx Runtime Provisioning";
const PROTECTION: &CStr = c"FS19xx Protection State";
const SND_CTL_READONLY: c_int = 0x0004;
const SND_CTL_ELEM_IFACE_MIXER: c_int = 2;
const SND_CTL_ELEM_TYPE_ENUMERATED: c_int = 3;
const SND_CTL_ELEM_TYPE_BYTES: c_int = 4;

type Raw = *mut c_void;

#[link(name = "asound")]
extern "C" {
    fn snd_ctl_open(out: *mut Raw, name: *const c_char, mode: c_int) -> c_int;
    fn snd_ctl_close(ctl: Raw) -> c_int;
    fn snd_ctl_elem_id_malloc(out: *mut Raw) -> c_int;
    fn snd_ctl_elem_id_free(id: Raw);
    fn snd_ctl_elem_id_set_interface(id: Raw, kind: c_int);
    fn snd_ctl_elem_id_set_name(id: Raw, name: *const c_char);
    fn snd_ctl_elem_info_malloc(out: *mut Raw) -> c_int;
    fn snd_ctl_elem_info_free(info: Raw);
    fn snd_ctl_elem_info_set_id(info: Raw, id: Raw);
    fn snd_ctl_elem_info_get_id(info: Raw, id: Raw);
    fn snd_ctl_elem_info_get_type(info: Raw) -> c_int;
    fn snd_ctl_elem_info_get_count(info: Raw) -> c_uint;
    fn snd_ctl_elem_info_get_items(info: Raw) -> c_uint;
    fn snd_ctl_elem_info_get_numid(info: Raw) -> c_uint;
    fn snd_ctl_elem_info_is_user(info: Raw) -> c_int;
    fn snd_ctl_elem_info_is_readable(info: Raw) -> c_int;
    fn snd_ctl_elem_info_is_writable(info: Raw) -> c_int;
    fn snd_ctl_elem_info_is_volatile(info: Raw) -> c_int;
    fn snd_ctl_elem_info(ctl: Raw, info: Raw) -> c_int;
    fn snd_ctl_elem_lock(ctl: Raw, id: Raw) -> c_int;
    fn snd_ctl_elem_unlock(ctl: Raw, id: Raw) -> c_int;
    fn snd_ctl_elem_value_malloc(out: *mut Raw) -> c_int;
    fn snd_ctl_elem_value_free(value: Raw);
    fn snd_ctl_elem_value_clear(value: Raw);
    fn snd_ctl_elem_value_set_id(value: Raw, id: Raw);
    fn snd_ctl_elem_value_set_byte(value: Raw, index: c_uint, byte: c_uchar);
    fn snd_ctl_elem_value_get_enumerated(value: Raw, index: c_uint) -> c_uint;
    fn snd_ctl_elem_read(ctl: Raw, value: Raw) -> c_int;
    fn snd_ctl_elem_write(ctl: Raw, value: Raw) -> c_int;
}

struct Allocation {
    raw: NonNull<c_void>,
    free: unsafe extern "C" fn(Raw),
}

impl Allocation {
    fn new(allocate: unsafe extern "C" fn(*mut Raw) -> c_int, free: unsafe extern "C" fn(Raw)) -> Result<Self> {
        let mut raw = ptr::null_mut();
        if unsafe { allocate(&mut raw) } != 0 { return Err(REJECTED); }
        Ok(Self { raw: NonNull::new(raw).ok_or(REJECTED)?, free })
    }

    fn id(name: &CStr) -> Result<Self> {
        let id = Self::new(snd_ctl_elem_id_malloc, snd_ctl_elem_id_free)?;
        unsafe {
            snd_ctl_elem_id_set_interface(id.raw(), SND_CTL_ELEM_IFACE_MIXER);
            snd_ctl_elem_id_set_name(id.raw(), name.as_ptr());
        }
        Ok(id)
    }

    fn raw(&self) -> Raw { self.raw.as_ptr() }
}

impl Drop for Allocation {
    fn drop(&mut self) { unsafe { (self.free)(self.raw()); } }
}

pub(crate) struct Control {
    raw: NonNull<c_void>,
    command: Allocation,
    locked: bool,
}

impl Control {
    pub(crate) fn open(card: &CStr, read_only: bool) -> Result<Self> {
        let command = Allocation::id(PROVISIONING)?;
        let mut raw = ptr::null_mut();
        let mode = if read_only { SND_CTL_READONLY } else { 0 };
        if unsafe { snd_ctl_open(&mut raw, card.as_ptr(), mode) } < 0 {
            return Err("protected speaker control unavailable");
        }
        let raw = NonNull::new(raw).ok_or("protected speaker control unavailable")?;
        Ok(Self { raw, command, locked: false })
    }

    fn raw(&self) -> Raw { self.raw.as_ptr() }

    fn info(&self, id: &Allocation, write_only: bool) -> Result<Allocation> {
        let info = Allocation::new(snd_ctl_elem_info_malloc, snd_ctl_elem_info_free)?;
        let found = unsafe {
            let info = info.raw();
            snd_ctl_elem_info_set_id(info, id.raw());
            snd_ctl_elem_info(self.raw(), info) >= 0
                && snd_ctl_elem_info_get_numid(info) != 0
                && snd_ctl_elem_info_is_user(info) == 0
                && snd_ctl_elem_info_is_volatile(info) != 0
                && if write_only {
                    snd_ctl_elem_info_get_type(info) == SND_CTL_ELEM_TYPE_BYTES
                        && snd_ctl_elem_info_get_count(info) == FRAME_SIZE as u32
                        && snd_ctl_elem_info_is_readable(info) == 0 && snd_ctl_elem_info_is_writable(info) != 0
                } else {
                    snd_ctl_elem_info_get_type(info) == SND_CTL_ELEM_TYPE_ENUMERATED
                        && snd_ctl_elem_info_get_count(info) == 1 && snd_ctl_elem_info_get_items(info) == 6
                        && snd_ctl_elem_info_is_readable(info) != 0 && snd_ctl_elem_info_is_writable(info) == 0
                }
        };
        if !found { return Err(REJECTED); }
        Ok(info)
    }

    pub(crate) fn available(&self) -> bool {
        self.info(&self.command, true).is_ok()
            && Allocation::id(PROTECTION).and_then(|id| self.info(&id, false)).is_ok()
    }

    pub(crate) fn status(&self) -> Result<State> {
        let state = Allocation::id(PROTECTION)?;
        self.info(&state, false)?;
        let value = Allocation::new(snd_ctl_elem_value_malloc, snd_ctl_elem_value_free)
            .map_err(|_| "speaker status memory unavailable")?;
        unsafe {
            snd_ctl_elem_value_set_id(value.raw(), state.raw());
            if snd_ctl_elem_read(self.raw(), value.raw()) < 0 { return Err(REJECTED); }
            State::from_raw(snd_ctl_elem_value_get_enumerated(value.raw(), 0))
        }
    }

    pub(crate) fn lock(&mut self) -> Result<()> {
        if !self.available() { return Err(REJECTED); }
        let info = self.info(&self.command, true)?;
        unsafe {
            snd_ctl_elem_info_get_id(info.raw(), self.command.raw());
            if snd_ctl_elem_lock(self.raw(), self.command.raw()) < 0 { return Err(REJECTED); }
        }
        self.locked = true;
        if !self.available() { return Err(REJECTED); }
        Ok(())
    }

    pub(crate) fn write(&self, frame: &[u8; FRAME_SIZE]) -> Result<()> {
        if !self.locked || !self.available() { return Err(REJECTED); }
        let value = Allocation::new(snd_ctl_elem_value_malloc, snd_ctl_elem_value_free)?;
        unsafe {
            snd_ctl_elem_value_set_id(value.raw(), self.command.raw());
            for (index, &byte) in frame.iter().enumerate() {
                snd_ctl_elem_value_set_byte(value.raw(), index as u32, byte);
            }
            let status = snd_ctl_elem_write(self.raw(), value.raw());
            snd_ctl_elem_value_clear(value.raw());
            if status < 0 { return Err(REJECTED); }
        }
        Ok(())
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        unsafe {
            if self.locked { snd_ctl_elem_unlock(self.raw(), self.command.raw()); }
            snd_ctl_close(self.raw());
        }
    }
}
