// SPDX-License-Identifier: MIT

use crate::media_signals::Signals;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::mem::{size_of, MaybeUninit};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

use super::gadget::{content, Gadget};

pub(super) const FUNCTION: &str = "hid.pen";
pub(super) const REPORT_LENGTH: usize = 7;
// USB HID Digitizers Pen application with one physical stylus collection.
// Switches in report order: tip, barrel, in range, secondary barrel.
const DESCRIPTOR_SWITCHES: &[u8] = &[
    0x05, 0x0d, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x20, 0xa1, 0x00,
    0x09, 0x42, 0x09, 0x44, 0x09, 0x32, 0x09, 0x5a, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x04, 0x81, 0x02, 0x95, 0x04, 0x81, 0x03,
];
const DESCRIPTOR_UNCALIBRATED_POSITION: &[u8] = &[
    0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x15, 0x00, 0x26, 0xff, 0x7f,
    0x75, 0x10, 0x95, 0x02, 0x81, 0x02,
];
const DESCRIPTOR_PRESSURE: &[u8] = &[
    0x05, 0x0d, 0x09, 0x30, 0x26, 0xff, 0x1f,
    0x95, 0x01, 0x81, 0x02, 0xc0, 0xc0,
];

pub(super) fn descriptor(physical_size: Option<[u16; 2]>) -> Vec<u8> {
    let mut descriptor = DESCRIPTOR_SWITCHES.to_vec();
    if let Some([width, height]) = physical_size {
        // HID SI Linear length is in centimeters. Exponent -2 represents tenths of a millimeter.
        descriptor.extend_from_slice(&[
            0xa4, 0x05, 0x01, 0x15, 0x00, 0x26, 0xff, 0x7f,
            0x75, 0x10, 0x95, 0x01, 0x35, 0x00, 0x55, 0x0e, 0x65, 0x11,
        ]);
        for (usage, size) in [(0x30, width), (0x31, height)] {
            let [low, high] = size.to_le_bytes();
            descriptor.extend_from_slice(&[0x09, usage, 0x46, low, high, 0x81, 0x02]);
        }
        // Restore the previous HID globals, then set the 16-bit pressure report size.
        descriptor.extend_from_slice(&[0xb4, 0x75, 0x10]);
    } else {
        descriptor.extend_from_slice(DESCRIPTOR_UNCALIBRATED_POSITION);
    }
    descriptor.extend_from_slice(DESCRIPTOR_PRESSURE);
    descriptor
}

const MAX_EVENT: u32 = 4095;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const ABS_PRESSURE: u16 = 24;
const BTN_TOOL_PEN: usize = 0x140;
const BTN_TOUCH: usize = 0x14a;
const BTN_STYLUS: usize = 0x14b;
const BTN_STYLUS2: usize = 0x14c;
const KEY_BYTES: usize = 96;
const EVIOCGBIT_KEY: libc::c_ulong = 0x8060_4521;
const EVIOCGKEY: libc::c_ulong = 0x8060_4518;
const EVIOCGABS: libc::c_ulong = 0x8018_4540;

#[repr(C)]
struct Event {
    seconds: libc::c_long,
    micros: libc::c_long,
    kind: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
struct AbsInfo {
    value: i32,
    min: i32,
    max: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

const _: () = {
    assert!(size_of::<Event>() == 24);
    assert!(size_of::<AbsInfo>() == 24);
};

fn bits(fd: RawFd, request: libc::c_ulong) -> io::Result<[u8; KEY_BYTES]> {
    let mut values = [0; KEY_BYTES];
    if unsafe { libc::ioctl(fd, request, values.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(values)
}

fn key(bits: &[u8; KEY_BYTES], value: usize) -> bool {
    bits[value / 8] & (1 << (value % 8)) != 0
}

fn axis(fd: RawFd, code: u16) -> io::Result<AbsInfo> {
    let mut info = MaybeUninit::<AbsInfo>::uninit();
    if unsafe { libc::ioctl(fd, EVIOCGABS + libc::c_ulong::from(code), info.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    if info.max <= info.min { return Err(io::Error::other("Invalid pen axis range")); }
    Ok(info)
}

fn scale(value: i32, range: &AbsInfo, max: u16) -> u16 {
    let start = i64::from(range.min);
    let distance = i64::from(value.clamp(range.min, range.max)) - start;
    let span = i64::from(range.max) - start;
    ((distance * i64::from(max) + span / 2) / span) as u16
}

fn physical_span(range: &AbsInfo) -> Option<u16> {
    let span = i64::from(range.max) - i64::from(range.min);
    let resolution = i64::from(range.resolution);
    if span <= 0 || resolution <= 0 {
        return None;
    }
    u16::try_from((span * 10 + resolution / 2) / resolution).ok().filter(|size| *size != 0)
}

fn event_node(path: &Path) -> bool {
    path.parent() == Some(Path::new("/dev/input"))
        && path.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix("event"))
            .filter(|name| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|name| name.parse::<u32>().ok()).is_some_and(|index| index <= MAX_EVENT)
}

pub(super) struct Pen {
    file: File,
    x: AbsInfo,
    y: AbsInfo,
    pressure: AbsInfo,
    keys: [u8; KEY_BYTES],
}

impl Pen {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        if !event_node(path) { return Err(io::Error::other("Choose /dev/input/eventN for the pen")); }
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(path)?;
        if !file.metadata()?.file_type().is_char_device() { return Err(io::Error::other("Expected an evdev node")); }
        let fd = file.as_raw_fd();
        let capabilities = bits(fd, EVIOCGBIT_KEY)?;
        if !key(&capabilities, BTN_TOOL_PEN) || !key(&capabilities, BTN_TOUCH) {
            return Err(io::Error::other("Input does not expose a pen proximity and tip switch"));
        }
        Ok(Self { file, x: axis(fd, ABS_X)?, y: axis(fd, ABS_Y)?, pressure: axis(fd, ABS_PRESSURE)?,
            keys: bits(fd, EVIOCGKEY)? })
    }

    pub(super) fn physical_size(&self) -> Option<[u16; 2]> {
        Some([physical_span(&self.x)?, physical_span(&self.y)?])
    }

    fn refresh(&mut self) -> io::Result<()> {
        let fd = self.file.as_raw_fd();
        self.x = axis(fd, ABS_X)?;
        self.y = axis(fd, ABS_Y)?;
        self.pressure = axis(fd, ABS_PRESSURE)?;
        self.keys = bits(fd, EVIOCGKEY)?;
        Ok(())
    }

    fn report(&self) -> [u8; REPORT_LENGTH] {
        let in_range = key(&self.keys, BTN_TOOL_PEN);
        let tip = in_range && key(&self.keys, BTN_TOUCH);
        let barrel = in_range && key(&self.keys, BTN_STYLUS);
        let secondary_barrel = in_range && key(&self.keys, BTN_STYLUS2);
        let x = scale(self.x.value, &self.x, 32767).to_le_bytes();
        let y = scale(self.y.value, &self.y, 32767).to_le_bytes();
        let pressure = if tip { scale(self.pressure.value, &self.pressure, 8191) } else { 0 }.to_le_bytes();
        let switches = u8::from(tip)
            | (u8::from(barrel) << 1)
            | (u8::from(in_range) << 2)
            | (u8::from(secondary_barrel) << 3);
        [switches, x[0], x[1], y[0], y[1], pressure[0], pressure[1]]
    }

    fn update_key(&mut self, code: usize, pressed: bool) {
        if !matches!(code, BTN_TOOL_PEN | BTN_TOUCH | BTN_STYLUS | BTN_STYLUS2) {
            return;
        }
        let byte = &mut self.keys[code / 8];
        let mask = 1 << (code % 8);
        if pressed {
            *byte |= mask;
        } else {
            *byte &= !mask;
        }
    }

    fn next(&self) -> io::Result<Option<Event>> {
        let mut event = MaybeUninit::<Event>::uninit();
        let received = unsafe { libc::read(self.file.as_raw_fd(), event.as_mut_ptr().cast(), size_of::<Event>()) };
        if received == size_of::<Event>() as isize { return Ok(Some(unsafe { event.assume_init() })); }
        if received < 0 {
            let error = io::Error::last_os_error();
            if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) { return Ok(None); }
            return Err(error);
        }
        Err(io::Error::other("Pen input disconnected or sent an incomplete event"))
    }

    pub(super) fn forward(mut self, gadget: &Gadget, signals: &Signals) -> Result<(), String> {
        let mut sink = output(gadget)?;
        let mut pending = VecDeque::with_capacity(16);
        pending.push_back(self.report());
        let mut resync = false;
        let mut waiters = [
            libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: sink.as_raw_fd(), events: libc::POLLOUT, revents: 0 },
            libc::pollfd { fd: signals.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let mut wrote = false;
        while !signals.requested() {
            waiters[1].events = if pending.is_empty() { 0 } else { libc::POLLOUT };
            if unsafe { libc::poll(waiters.as_mut_ptr(), waiters.len() as libc::nfds_t, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { continue; }
                return Err(error.to_string());
            }
            if waiters[2].revents != 0 { break; }
            if waiters[..2].iter().any(|entry| entry.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0) {
                return Err("Pen or USB port disconnected".into());
            }
            if waiters[0].revents & libc::POLLIN != 0 {
                for _ in 0..128 {
                    let Some(event) = self.next().map_err(|error| error.to_string())? else { break };
                    if event.kind == 0 && event.code == 3 {
                        resync = true;
                        pending.clear();
                    } else if event.kind == 0 && event.code == 0 {
                        if resync { self.refresh().map_err(|error| error.to_string())?; }
                        resync = false;
                        let report = self.report();
                        if let Some(tail) = pending.back_mut().filter(|tail| tail[0] == report[0]) {
                            *tail = report;
                        } else if pending.len() < 16 {
                            pending.push_back(report);
                        } else {
                            return Err("USB host stopped accepting pen button events".into());
                        }
                    } else if !resync {
                        match (event.kind, event.code) {
                            (3, ABS_X) => self.x.value = event.value,
                            (3, ABS_Y) => self.y.value = event.value,
                            (3, ABS_PRESSURE) => self.pressure.value = event.value,
                            (1, code) => self.update_key(usize::from(code), event.value != 0),
                            _ => (),
                        }
                    }
                }
            }
            if waiters[1].revents & libc::POLLOUT != 0 {
                if let Some(report) = pending.front() {
                    match sink.write(report) {
                        Ok(REPORT_LENGTH) => { pending.pop_front(); wrote = true; }
                        Ok(_) => return Err("USB pen reported a partial write".into()),
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => (),
                        Err(error) if error.raw_os_error() == Some(libc::ESHUTDOWN) => break,
                        Err(error) => return Err(error.to_string()),
                    }
                }
            }
        }
        if wrote { let _ = sink.write(&[0; REPORT_LENGTH]); }
        Ok(())
    }
}

fn output(gadget: &Gadget) -> Result<File, String> {
    let dev = content(&gadget.node.join("functions").join(FUNCTION).join("dev"))?;
    let (major, minor) = dev.split_once(':').ok_or("Invalid HID devnum")?;
    let major: libc::c_uint = major.parse().map_err(|_| "Invalid HID major")?;
    let minor: libc::c_uint = minor.parse().map_err(|_| "Invalid HID minor")?;
    let name = format!("hidg{minor}");
    let path = Path::new("/dev").join(name);
    let expected = libc::makedev(major, minor);
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        match OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(&path) {
            Ok(file) => {
                let metadata = file.metadata().map_err(|error| error.to_string())?;
                if metadata.file_type().is_char_device() && metadata.rdev() == expected { return Ok(file); }
                return Err("HID node belongs to another device".into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("USB pen output did not register".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_position_units_only_for_reported_physical_dimensions() {
        let mut axis = AbsInfo { value: 0, min: -1000, max: 3000, fuzz: 0, flat: 0, resolution: 20 };
        assert_eq!(physical_span(&axis), Some(2000));
        axis.resolution = 40;
        assert_eq!(physical_span(&axis), Some(1000));
        axis.resolution = 0;
        assert_eq!(physical_span(&axis), None);
        axis.resolution = -1;
        assert_eq!(physical_span(&axis), None);
        axis.resolution = 1;
        axis.max = i32::MAX;
        assert_eq!(physical_span(&axis), None);
        let legacy = descriptor(None);
        assert_eq!(legacy.len(), 62);
        let calibrated = descriptor(Some([2000, 1000]));
        assert!(calibrated.starts_with(DESCRIPTOR_SWITCHES));
        assert!(calibrated.ends_with(DESCRIPTOR_PRESSURE));
        assert!(calibrated.windows(7).any(|field| field == [0x09, 0x30, 0x46, 0xd0, 0x07, 0x81, 0x02]));
        assert!(calibrated.windows(7).any(|field| field == [0x09, 0x31, 0x46, 0xe8, 0x03, 0x81, 0x02]));
    }

    #[test]
    fn scales_signed_axis_bounds_and_admits_only_direct_evdev_paths() {
        let range = AbsInfo { value:0, min:-100, max:100, fuzz:0, flat:0, resolution:0 };
        assert_eq!(scale(-999, &range, 32767), 0);
        assert_eq!(scale(0, &range, 32767), 16384);
        assert_eq!(scale(999, &range, 8191), 8191);
        assert!(event_node(Path::new("/dev/input/event12")));
        assert!(!event_node(Path::new("/tmp/event12")));
        assert!(!event_node(Path::new("/dev/input/event/12")));
        assert!(!event_node(Path::new("/dev/input/event65535")));
    }

    #[test]
    fn forwards_two_independent_barrel_switches_and_releases_them_out_of_range() {
        fn range(value: i32) -> AbsInfo {
            AbsInfo { value, min: 0, max: 100, fuzz: 0, flat: 0, resolution: 0 }
        }
        let mut pen = Pen {
            file: File::open("/dev/null").unwrap(),
            x: range(100),
            y: range(0),
            pressure: range(100),
            keys: [0; KEY_BYTES],
        };

        pen.update_key(BTN_TOOL_PEN, true);
        assert_eq!(pen.report(), [0b0100, 0xff, 0x7f, 0, 0, 0, 0]);
        pen.update_key(BTN_STYLUS2, true);
        assert_eq!(pen.report(), [0b1100, 0xff, 0x7f, 0, 0, 0, 0]);
        pen.update_key(BTN_STYLUS, true);
        pen.update_key(BTN_TOUCH, true);
        assert_eq!(pen.report(), [0b1111, 0xff, 0x7f, 0, 0, 0xff, 0x1f]);
        pen.update_key(BTN_STYLUS2, false);
        assert_eq!(pen.report(), [0b0111, 0xff, 0x7f, 0, 0, 0xff, 0x1f]);
        pen.update_key(BTN_STYLUS2, true);
        pen.update_key(BTN_TOOL_PEN, false);
        assert_eq!(pen.report(), [0, 0xff, 0x7f, 0, 0, 0, 0]);
    }
}
