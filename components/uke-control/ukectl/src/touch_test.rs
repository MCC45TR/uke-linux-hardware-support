// SPDX-License-Identifier: MIT

use crate::{signals::{self, RestoreSignals}, state};
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_DROPPED: u16 = 3;
const BTN_TOUCH: u16 = 0x14a;
const ABS_MT_SLOT: u16 = 0x2f;
const ABS_MT_TRACKING_ID: u16 = 0x39;
const KEY_BYTES: usize = 96;

const fn evdev_read(command: u16, bytes: usize) -> libc::c_ulong {
    (0x8000_4500 | ((bytes as u32) << 16) | command as u32) as libc::c_ulong
}

#[repr(C)]
#[derive(Default)]
struct AbsInfo { value: i32, minimum: i32, maximum: i32, fuzz: i32, flat: i32, resolution: i32 }

#[repr(C)]
#[derive(Clone, Copy)]
struct Event { time: libc::timeval, kind: u16, code: u16, value: i32 }

const _: () = assert!(std::mem::size_of::<AbsInfo>() == 24 && std::mem::size_of::<Event>() == 24);

struct Contact { original_slot: i32, original_id: i32, selected_slot: i32 }

impl Contact {
    fn observe(&mut self, event: &Event) -> u8 {
        match (event.kind, event.code) {
            (EV_SYN, SYN_DROPPED) => 4,
            (EV_ABS, ABS_MT_SLOT) => { self.selected_slot = event.value; 0 }
            (EV_ABS, ABS_MT_TRACKING_ID) if self.selected_slot == self.original_slot && event.value != self.original_id => 2,
            (EV_KEY, BTN_TOUCH) if event.value == 0 => 2,
            _ => 0,
        }
    }
}

pub fn run(node: &OsStr, seconds: &OsStr) -> Result<u8, (String, u8)> {
    let refuse = |reason: &str| (reason.into(), 1);
    let seconds = seconds.to_str().and_then(|value| state::decimal(value).ok())
        .filter(|value| (1..=300).contains(value)).ok_or_else(|| ("Use test touch /dev/input/eventN SECONDS (1..300)".into(), 64))?;
    let device = fs::canonicalize(node).map_err(|error| (format!("open: {error}"), 1))?;
    let admitted = device.parent() == Some(Path::new("/dev/input")) && device.file_name().and_then(OsStr::to_str)
        .and_then(|name| name.strip_prefix("event")).is_some_and(|index| !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()));
    if !admitted { return Err(refuse("Touch observation requires an evdev device under /dev/input")); }
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&device)
        .map_err(|error| (format!("open: {error}"), 1))?;
    if !file.metadata().is_ok_and(|info| info.file_type().is_char_device()) { return Err(refuse("Invalid evdev device")); }
    let _signals = RestoreSignals::install("Cannot handle touch-test termination").map_err(|error| (error, 1))?;
    let fd = file.as_raw_fd();
    let mut slot = AbsInfo::default();
    let code = evdev_read(0x40 + ABS_MT_SLOT, std::mem::size_of::<AbsInfo>());
    if unsafe { libc::ioctl(fd, code, &mut slot) } < 0 || slot.minimum != 0 || !(0..64).contains(&slot.maximum) {
        println!("Unavailable or unsupported multitouch slot range");
        return Ok(4);
    }
    let mut keys = [0u8; KEY_BYTES];
    let mut slots = vec![-1i32; slot.maximum as usize + 2];
    slots[0] = i32::from(ABS_MT_TRACKING_ID);
    if unsafe { libc::ioctl(fd, evdev_read(0x18, keys.len()), keys.as_mut_ptr()) } < 0
        || unsafe { libc::ioctl(fd, evdev_read(0x0a, slots.len() * std::mem::size_of::<i32>()), slots.as_mut_ptr()) } < 0 {
        return Err((format!("initial input state: {}", io::Error::last_os_error()), 1));
    }
    let button = usize::from(BTN_TOUCH);
    let pressed = keys[button / 8] & (1 << (button % 8)) != 0;
    print!("initial BTN_TOUCH={} tracking_ids=", u8::from(pressed));
    for id in &slots[1..] { print!("{id},"); }
    println!();
    io::stdout().flush().map_err(|_| refuse("Cannot display initial input state"))?;
    if !pressed { return Ok(3); }
    let Some((index, &original_id)) = slots[1..].iter().enumerate().find(|(_, id)| **id >= 0) else { return Ok(4) };
    let mut contact = Contact { original_slot: index as i32, original_id, selected_slot: slot.value };
    println!("Observing original slot={index} tracking_id={original_id}");
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end && !signals::stopped() {
        let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let remaining = end.saturating_duration_since(Instant::now()).as_millis().clamp(1, 100) as i32;
        let ready = unsafe { libc::poll(&mut poll, 1, remaining) };
        if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue; }
        if ready < 0 || poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err(refuse("Input observation disconnected"));
        }
        if ready == 0 { continue; }
        let mut events: [Event; 128] = unsafe { std::mem::zeroed() };
        // The evdev ABI writes complete input_event records with integer fields.
        let bytes = unsafe { std::slice::from_raw_parts_mut(events.as_mut_ptr().cast::<u8>(), std::mem::size_of_val(&events)) };
        let count = file.read(bytes).map_err(|_| refuse("Cannot read input events"))?;
        let event_size = std::mem::size_of::<Event>();
        if count == 0 || count % event_size != 0 { return Err(refuse("Incomplete evdev event")); }
        for event in &events[..count / event_size] {
            if !matches!((event.kind, event.code), (EV_KEY, BTN_TOUCH) | (EV_ABS, ABS_MT_TRACKING_ID | ABS_MT_SLOT) | (EV_SYN, SYN_DROPPED)) { continue; }
            println!("{}.{:06} type={} code={} value={}", event.time.tv_sec, event.time.tv_usec, event.kind, event.code, event.value);
            io::stdout().flush().map_err(|_| refuse("Cannot display input observation"))?;
            match contact.observe(event) {
                2 => { println!("Original contact ended or its tracking identity changed"); return Ok(2); }
                4 => { println!("Observation invalid: input events were lost"); return Ok(4); }
                _ => (),
            }
        }
    }
    if signals::stopped() { return Ok(130); }
    println!("PASS: original contact retained through observation window");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contact_tracks_only_the_original_slot_and_refuses_dropped_events() {
        let mut contact = Contact { original_slot: 0, original_id: 42, selected_slot: 0 };
        let event = |kind, code, value| Event { time: libc::timeval { tv_sec: 0, tv_usec: 0 }, kind, code, value };
        assert_eq!(contact.observe(&event(EV_ABS, ABS_MT_SLOT, 1)), 0);
        assert_eq!(contact.observe(&event(EV_ABS, ABS_MT_TRACKING_ID, -1)), 0);
        assert_eq!(contact.observe(&event(EV_ABS, ABS_MT_SLOT, 0)), 0);
        assert_eq!(contact.observe(&event(EV_ABS, ABS_MT_TRACKING_ID, 42)), 0);
        assert_eq!(contact.observe(&event(EV_ABS, ABS_MT_TRACKING_ID, 43)), 2);
        assert_eq!(contact.observe(&event(EV_SYN, SYN_DROPPED, 0)), 4);
        assert_eq!(evdev_read(0x40 + ABS_MT_SLOT, 24), 0x8018_456f);
    }
}
