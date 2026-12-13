// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};

use super::geometry::Geometry;
use super::input::{
    Reporter, Slot, ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_SLOT, ABS_MT_TRACKING_ID,
    BTN_TOUCH, EV_ABS, EV_KEY, FINGER_SLOTS, TRACKING_MAX,
};
use super::uapi::{request, status, IN};

const BUS_SPI: u16 = 0x1c;
const INPUT_PROP_DIRECT: libc::c_int = 1;
const DEVICE_NAME: &[u8] = b"Novatek NT36532 Uke Touchscreen";
const DEVICE_PATH: &std::ffi::CStr = c"spi0.0/nt36532-uke-thp";

#[repr(C)]
struct Setup {
    id: [u16; 4],
    name: [u8; 80],
    ff_effects_max: u32,
}

#[repr(C)]
struct Axis {
    code: u16,
    pad: u16,
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

const CREATE: libc::c_ulong = request(0, b'U', 1, 0);
const DESTROY: libc::c_ulong = request(0, b'U', 2, 0);
const DEV_SETUP: libc::c_ulong = request(IN, b'U', 3, size_of::<Setup>());
const ABS_SETUP: libc::c_ulong = request(IN, b'U', 4, size_of::<Axis>());
const SET_EV: libc::c_ulong = request(IN, b'U', 100, size_of::<libc::c_int>());
const SET_KEY: libc::c_ulong = request(IN, b'U', 101, size_of::<libc::c_int>());
const SET_ABS: libc::c_ulong = request(IN, b'U', 103, size_of::<libc::c_int>());
const SET_PHYS: libc::c_ulong = request(IN, b'U', 108, size_of::<*const libc::c_char>());
const SET_PROPERTY: libc::c_ulong = request(IN, b'U', 110, size_of::<libc::c_int>());

pub struct Input {
    file: File,
    reporter: Reporter,
    width: i32,
    height: i32,
    active: bool,
}

impl Input {
    pub fn create(geometry: &Geometry) -> io::Result<Self> {
        if geometry.width <= 0 || geometry.height <= 0 {
            return Err(io::Error::other("Invalid touch input geometry"));
        }
        let file = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open("/dev/uinput")?;
        if !file.metadata()?.file_type().is_char_device() {
            return Err(io::Error::other("Kernel uinput is not a character device"));
        }
        let fd = file.as_raw_fd();
        for (command, value) in [
            (SET_EV, i32::from(EV_ABS)), (SET_EV, i32::from(EV_KEY)),
            (SET_KEY, i32::from(BTN_TOUCH)), (SET_PROPERTY, INPUT_PROP_DIRECT),
        ] {
            status(unsafe { libc::ioctl(fd, command, value) })?;
        }
        for (code, maximum, resolution) in [
            (ABS_MT_SLOT, FINGER_SLOTS as i32 - 1, 0),
            (ABS_MT_TRACKING_ID, TRACKING_MAX, 0),
            (ABS_MT_POSITION_X, geometry.width - 1, geometry.width / 237),
            (ABS_MT_POSITION_Y, geometry.height - 1, geometry.height / 158),
        ] {
            let axis = Axis { code, pad: 0, value: 0, minimum: 0, maximum, fuzz: 0, flat: 0, resolution };
            status(unsafe { libc::ioctl(fd, SET_ABS, i32::from(code)) })?;
            status(unsafe { libc::ioctl(fd, ABS_SETUP, &axis) })?;
        }
        let mut setup = Setup { id: [BUS_SPI, 0, 0, 0], name: [0; 80], ff_effects_max: 0 };
        setup.name[..DEVICE_NAME.len()].copy_from_slice(DEVICE_NAME);
        status(unsafe { libc::ioctl(fd, DEV_SETUP, &setup) })?;
        status(unsafe { libc::ioctl(fd, SET_PHYS, DEVICE_PATH.as_ptr()) })?;
        status(unsafe { libc::ioctl(fd, CREATE) })?;
        Ok(Self { file, reporter: Reporter::default(), width: geometry.width, height: geometry.height, active: true })
    }

    pub fn publish(&mut self, slots: &[Slot]) -> io::Result<()> {
        self.reporter.publish(&mut self.file, slots, self.width, self.height)
    }

    fn close(&mut self) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        let release = self.publish(&[]);
        let destroy = status(unsafe { libc::ioctl(self.file.as_raw_fd(), DESTROY) });
        release.and(destroy)
    }

    pub fn finish(mut self) -> io::Result<()> {
        self.close()
    }
}

impl Drop for Input {
    fn drop(&mut self) { let _ = self.close(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn retains_the_native_uinput_setup_layout() {
        assert_eq!(size_of::<Setup>(), 92);
        assert_eq!(size_of::<Axis>(), 28);
        assert_eq!(offset_of!(Axis, maximum), 12);
        assert_eq!(offset_of!(Axis, resolution), 24);
        assert_eq!(DEV_SETUP, 0x405c_5503);
        assert_eq!(ABS_SETUP, 0x401c_5504);
        assert_eq!(SET_PHYS, 0x4008_556c);
        assert_eq!(CREATE, 0x5501);
    }
}
