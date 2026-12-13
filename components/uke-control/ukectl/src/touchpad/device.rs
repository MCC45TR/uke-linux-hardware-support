// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};

use super::contacts::{
    Contacts, TouchFrames, ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_SLOT, ABS_MT_TRACKING_ID,
    ABS_X, ABS_Y, BTN_TOUCH, CONTACTS, HEIGHT, MAX_EVENTS, TOOL_CODES, UNITS_PER_MM, WIDTH,
};

const NAME_BYTES: usize = 80;
const BUS_VIRTUAL: u16 = 6;
const BTN_LEFT: u16 = 272;
const INPUT_PROP_POINTER: u16 = 0;
const INPUT_PROP_BUTTONPAD: u16 = 2;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const EVENT_BYTES: usize = 2 * size_of::<libc::c_long>() + 8;

#[repr(C)]
struct Setup {
    id: [u16; 4],
    name: [u8; 80],
    force_feedback: u32,
}

#[repr(C)]
struct Axis {
    code: u16,
    pad: u16,
    info: [i32; 6],
}

// Linux uinput.h requests on the supported AArch64 and x86-64 targets.
const fn request(number: u8) -> libc::c_ulong {
    0x5500 | number as libc::c_ulong
}

const fn write_request<T>(number: u8) -> libc::c_ulong {
    request(number) | 0x4000_0000 | ((size_of::<T>() as libc::c_ulong) << 16)
}

pub struct TouchpadDevice {
    file: File,
    frames: TouchFrames,
}

impl TouchpadDevice {
    pub fn open() -> io::Result<File> {
        let file = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open("/dev/uinput")?;
        if !file.metadata()?.file_type().is_char_device() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "uinput is not a character device",
            ));
        }

        Ok(file)
    }

    pub fn create(file: File) -> io::Result<Self> {
        set_value(&file, 100, EV_KEY)?;
        set_value(&file, 100, EV_ABS)?;
        set_value(&file, 110, INPUT_PROP_POINTER)?;
        set_value(&file, 110, INPUT_PROP_BUTTONPAD)?;
        for code in [BTN_LEFT, BTN_TOUCH].into_iter().chain(TOOL_CODES) {
            set_value(&file, 101, code)?;
        }
        let mut setup = Setup {
            id: [BUS_VIRTUAL, 0, 0, 1],
            name: [0; NAME_BYTES],
            force_feedback: 0,
        };
        let name = b"Uke Virtual Touchpad";
        setup.name[..name.len()].copy_from_slice(name);
        // The pointer refers to an initialized uinput_setup for this ioctl.
        check(unsafe { libc::ioctl(file.as_raw_fd(), write_request::<Setup>(3), &setup) })?;
        for (code, maximum, resolution) in [
            (ABS_X, i32::from(WIDTH), UNITS_PER_MM),
            (ABS_Y, i32::from(HEIGHT), UNITS_PER_MM),
            (ABS_MT_SLOT, CONTACTS as i32 - 1, 0),
            (ABS_MT_POSITION_X, i32::from(WIDTH), UNITS_PER_MM),
            (ABS_MT_POSITION_Y, i32::from(HEIGHT), UNITS_PER_MM),
            (ABS_MT_TRACKING_ID, i32::from(u16::MAX), 0),
        ] {
            let axis = Axis {
                code,
                pad: 0,
                info: [0, 0, maximum, 0, 0, resolution],
            };
            // The pointer refers to an initialized uinput_abs_setup.
            check(unsafe { libc::ioctl(file.as_raw_fd(), write_request::<Axis>(4), &axis) })?;
        }
        // UI_DEV_CREATE takes no argument and creates only this fd's device.
        check(unsafe { libc::ioctl(file.as_raw_fd(), request(1)) })?;
        Ok(Self {
            file,
            frames: TouchFrames::default(),
        })
    }

    pub fn sysname(&self) -> io::Result<String> {
        let mut bytes = [0u8; NAME_BYTES];
        let request = request(44) | 0x8000_0000 | ((NAME_BYTES as libc::c_ulong) << 16);
        // UI_GET_SYSNAME fills the buffer with the name of this kernel device.
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), request, bytes.as_mut_ptr()) })?;
        let name = std::ffi::CStr::from_bytes_until_nul(&bytes)
            .ok()
            .and_then(|value| value.to_str().ok())
            .filter(|name| {
                name.strip_prefix("input").is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
                })
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "uinput did not give its input node",
                )
            })?;
        Ok(name.to_owned())
    }

    pub fn update(&mut self, frame: &Contacts) -> io::Result<()> {
        let events = self.frames.apply(frame);
        let events = events.as_slice();
        let mut buffer = [0; MAX_EVENTS * EVENT_BYTES];
        for (bytes, event) in buffer.chunks_exact_mut(EVENT_BYTES).zip(events) {
            let fields = &mut bytes[EVENT_BYTES - 8..];
            fields[..2].copy_from_slice(&event.kind.to_ne_bytes());
            fields[2..4].copy_from_slice(&event.code.to_ne_bytes());
            fields[4..].copy_from_slice(&event.value.to_ne_bytes());
        }
        // Publish one complete frame. Zero timestamps request the kernel clock.
        self.file.write_all(&buffer[..events.len() * EVENT_BYTES])
    }
}

impl Drop for TouchpadDevice {
    fn drop(&mut self) {
        // UI_DEV_DESTROY takes no argument. Closing the fd also destroys it.
        let _ = unsafe { libc::ioctl(self.file.as_raw_fd(), request(2)) };
    }
}

fn set_value(file: &File, number: u8, value: u16) -> io::Result<()> {
    // UI_SET_*BIT takes the flag number by value.
    check(unsafe {
        libc::ioctl(
            file.as_raw_fd(),
            write_request::<libc::c_int>(number),
            libc::c_int::from(value),
        )
    })
}

fn check(result: libc::c_int) -> io::Result<()> {
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_uinput_requests_match_the_uapi() {
        assert_eq!(write_request::<Setup>(3), 0x405c_5503);
        assert_eq!(write_request::<Axis>(4), 0x401c_5504);
        assert_eq!(write_request::<libc::c_int>(101), 0x4004_5565);
        assert_eq!(EVENT_BYTES, 24);
    }
}
