// SPDX-License-Identifier: MIT

use std::{io, os::fd::RawFd};
use ukectl::display_cadence::Panel;

// Linux UAPI struct drm_event_crtc_sequence.
const EVENT_SIZE: usize = 32;
const CRTC_SEQUENCE: u32 = 3;
const REPORT_INTERVAL_NS: u64 = 350_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameEvent {
    Idle,
    Retry,
    Stopped,
    Inactive,
    Rate(u32),
}

#[derive(Default)]
struct DisplayCadence {
    previous: Option<(u64, u64)>,
    reported: Option<u64>,
}

impl DisplayCadence {
    fn event(&mut self, bytes: [u8; EVENT_SIZE]) -> Option<u32> {
        let kind = u32::from_ne_bytes(bytes[..4].try_into().ok()?);
        let length = u32::from_ne_bytes(bytes[4..8].try_into().ok()?);
        let time = i64::from_ne_bytes(bytes[16..24].try_into().ok()?);
        if kind != CRTC_SEQUENCE || length != EVENT_SIZE as u32 || time <= 0 {
            return None;
        }
        let sequence = u64::from_ne_bytes(bytes[24..].try_into().ok()?);
        Some(self.record(time as u64, sequence))
    }

    fn record(&mut self, time: u64, sequence: u64) -> u32 {
        let Some((previous_time, previous_sequence)) = self.previous.replace((time, sequence))
        else {
            return 0;
        };
        let frames = sequence.wrapping_sub(previous_sequence);
        let elapsed = time.saturating_sub(previous_time);
        if !(1..120).contains(&frames)
            || elapsed == 0
            || self.reported.is_some_and(|last| time.saturating_sub(last) < REPORT_INTERVAL_NS)
        {
            return 0;
        }
        let rate = (frames * 1_000_000_000 + elapsed / 2) / elapsed;
        if !(1..=1000).contains(&rate) {
            return 0;
        }
        self.reported = Some(time);
        rate as u32
    }

    fn read(&mut self, fd: RawFd) -> FrameEvent {
        let mut buffer = [0_u8; EVENT_SIZE];
        // The caller keeps its nonblocking DRM file open for the entire read.
        let count = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
        if count == buffer.len() as isize {
            return match self.event(buffer) {
                None => FrameEvent::Stopped,
                Some(0) => FrameEvent::Idle,
                Some(rate) => FrameEvent::Rate(rate),
            };
        }
        if count < 0
            && matches!(io::Error::last_os_error().kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
        {
            return FrameEvent::Retry;
        }
        FrameEvent::Stopped
    }
}

pub(crate) struct Monitor {
    panel: Panel,
    cadence: DisplayCadence,
}

impl Monitor {
    pub(crate) fn open() -> Option<Self> {
        Some(Self { panel: Panel::open()?, cadence: DisplayCadence::default() })
    }

    pub(crate) fn fd(&self) -> RawFd { self.panel.fd() }

    pub(crate) fn mode(&self) -> (u32, Option<bool>) { self.panel.mode() }

    pub(crate) fn read(&mut self) -> FrameEvent {
        let event = self.cadence.read(self.panel.fd());
        if matches!(event, FrameEvent::Rate(_) | FrameEvent::Idle) && !self.panel.queue_next() {
            FrameEvent::Inactive
        } else {
            event
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, os::fd::AsRawFd, os::unix::net::UnixStream};

    fn event(time: i64, sequence: u64) -> [u8; EVENT_SIZE] {
        let mut bytes = [0_u8; EVENT_SIZE];
        bytes[..4].copy_from_slice(&CRTC_SEQUENCE.to_ne_bytes());
        bytes[4..8].copy_from_slice(&(EVENT_SIZE as u32).to_ne_bytes());
        bytes[16..24].copy_from_slice(&time.to_ne_bytes());
        bytes[24..].copy_from_slice(&sequence.to_ne_bytes());
        bytes
    }

    #[test]
    fn samples_frame_events_with_the_existing_report_limit() {
        let mut cadence = DisplayCadence::default();
        assert_eq!(cadence.event(event(1_000_000_000, u64::MAX - 4)), Some(0));
        assert_eq!(cadence.event(event(1_083_333_333, 5)), Some(120));
        assert_eq!(cadence.event(event(1_166_666_666, 15)), Some(0));
        assert_eq!(cadence.event(event(1_500_000_000, 55)), Some(120));
        assert_eq!(cadence.event(event(1_600_000_000, 175)), Some(0));
    }

    #[test]
    fn distinguishes_nonblocking_reads_from_bad_events() {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut cadence = DisplayCadence::default();
        let fd = reader.as_raw_fd();
        assert_eq!(cadence.read(fd), FrameEvent::Retry);
        let mut broken = event(1, 2);
        broken[4] ^= 1;
        writer.write_all(&broken).unwrap();
        assert_eq!(cadence.read(fd), FrameEvent::Stopped);
        assert_eq!(cadence.event(event(0, 2)), None);
        writer.write_all(&event(1_000_000_000, 1)[..8]).unwrap();
        assert_eq!(cadence.read(fd), FrameEvent::Stopped);
        writer.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(cadence.read(fd), FrameEvent::Stopped);
    }
}
