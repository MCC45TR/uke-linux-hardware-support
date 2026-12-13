// SPDX-License-Identifier: GPL-2.0-or-later
// Preserve the legacy NT36532 type-B multitouch stream.

use std::io::{self, Write};

use super::packet::display_y;

pub(crate) const FINGER_SLOTS: usize = 12;
pub(crate) const TRACKING_MAX: i32 = 65_535;
const RECORD: usize = 24; // Linux 64-bit input_event with an empty timeval.
const MAX_RECORDS: usize = 2 + FINGER_SLOTS * 4;

const EV_SYN: u16 = 0;
pub(crate) const EV_KEY: u16 = 1;
pub(crate) const EV_ABS: u16 = 3;
pub(crate) const BTN_TOUCH: u16 = 0x14a;
pub(crate) const ABS_MT_SLOT: u16 = 0x2f;
pub(crate) const ABS_MT_POSITION_X: u16 = 0x35;
pub(crate) const ABS_MT_POSITION_Y: u16 = 0x36;
pub(crate) const ABS_MT_TRACKING_ID: u16 = 0x39;

#[derive(Clone, Copy)]
pub struct Slot {
    pub number: usize,
    pub tracking_id: i32,
    pub x: i32,
    pub y: i32,
}

pub struct Reporter {
    ids: [i32; FINGER_SLOTS],
}

impl Default for Reporter {
    fn default() -> Self {
        Self { ids: [-1; FINGER_SLOTS] }
    }
}

impl Reporter {
    #[cfg(target_pointer_width = "64")]
    pub fn publish(&mut self, writer: &mut impl Write, slots: &[Slot], width: i32, height: i32) -> io::Result<()> {
        if slots.is_empty() && self.ids.iter().all(|&id| id < 0) {
            return Ok(());
        }
        let mut by_index = [None; FINGER_SLOTS];
        for (index, &slot) in slots.iter().enumerate() {
            let matched = by_index.get_mut(slot.number).ok_or_else(|| io::Error::other("Invalid touch slot"))?;
            if matched.is_some()
                || !(0..=TRACKING_MAX).contains(&slot.tracking_id)
                || !(0..width).contains(&slot.x)
                || !(0..height).contains(&slot.y)
                || slots[..index].iter().any(|other| other.tracking_id == slot.tracking_id)
            {
                return Err(io::Error::other("Invalid or duplicate touch contact"));
            }
            *matched = Some(slot);
        }
        let mut bytes = [0u8; RECORD * MAX_RECORDS];
        let mut at = 0;
        let mut event = |kind: u16, code: u16, value: i32| {
            bytes[at + 16..at + 18].copy_from_slice(&kind.to_ne_bytes());
            bytes[at + 18..at + 20].copy_from_slice(&code.to_ne_bytes());
            bytes[at + 20..at + 24].copy_from_slice(&value.to_ne_bytes());
            at += RECORD;
        };
        // mousedev requires BTN_TOUCH before the first coordinate.
        event(EV_KEY, BTN_TOUCH, i32::from(!slots.is_empty()));
        let mut next = self.ids;
        for (index, slot) in by_index.into_iter().enumerate() {
            let id = slot.map_or(-1, |slot| slot.tracking_id);
            if id < 0 && id == self.ids[index] {
                continue;
            }
            event(EV_ABS, ABS_MT_SLOT, index as i32);
            if id != self.ids[index] {
                event(EV_ABS, ABS_MT_TRACKING_ID, id);
            }
            if let Some(slot) = slot {
                event(EV_ABS, ABS_MT_POSITION_X, slot.x);
                event(EV_ABS, ABS_MT_POSITION_Y, display_y(slot.y, height)?);
            }
            next[index] = id;
        }
        event(EV_SYN, 0, 0);
        if writer.write(&bytes[..at])? != at {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "Touch event publication failed"));
        }
        self.ids = next;
        Ok(())
    }
}

#[cfg(all(test, target_pointer_width = "64"))]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Vec<(u16, u16, i32)> {
        bytes.chunks_exact(RECORD).map(|record| {
            assert_eq!(record[..16], [0; 16]);
            (
                u16::from_ne_bytes(record[16..18].try_into().unwrap()),
                u16::from_ne_bytes(record[18..20].try_into().unwrap()),
                i32::from_ne_bytes(record[20..24].try_into().unwrap()),
            )
        }).collect()
    }

    #[test]
    fn publishes_touch_first_and_preserves_slots_tracking_and_mirrored_y() {
        let mut reporter = Reporter::default();
        let mut bytes = Vec::new();
        let first = Slot { number: 7, tracking_id: 0, x: 100, y: 42 };
        let second = Slot { number: 1, tracking_id: 12, x: 50, y: 99 };
        reporter.publish(&mut bytes, &[first, second], 32_000, 21_360).unwrap();
        assert_eq!(read(&bytes), [
            (EV_KEY, BTN_TOUCH, 1), (EV_ABS, ABS_MT_SLOT, 1), (EV_ABS, ABS_MT_TRACKING_ID, 12),
            (EV_ABS, ABS_MT_POSITION_X, 50), (EV_ABS, ABS_MT_POSITION_Y, 21_260),
            (EV_ABS, ABS_MT_SLOT, 7), (EV_ABS, ABS_MT_TRACKING_ID, 0), (EV_ABS, ABS_MT_POSITION_X, 100),
            (EV_ABS, ABS_MT_POSITION_Y, 21_317), (EV_SYN, 0, 0),
        ]);
        bytes.clear();
        reporter.publish(&mut bytes, &[second], 32_000, 21_360).unwrap();
        let moved = read(&bytes);
        assert!(moved.contains(&(EV_ABS, ABS_MT_TRACKING_ID, -1)));
        assert!(!moved.contains(&(EV_ABS, ABS_MT_TRACKING_ID, 12)));
        bytes.clear();
        reporter.publish(&mut bytes, &[], 32_000, 21_360).unwrap();
        assert_eq!(read(&bytes), [
            (EV_KEY, BTN_TOUCH, 0), (EV_ABS, ABS_MT_SLOT, 1), (EV_ABS, ABS_MT_TRACKING_ID, -1),
            (EV_SYN, 0, 0),
        ]);
        bytes.clear();
        reporter.publish(&mut bytes, &[], 32_000, 21_360).unwrap();
        assert!(bytes.is_empty());
    }

    #[test]
    fn rejects_unadmitted_frames_and_keeps_tracking_on_a_failed_publication() {
        let first = Slot { number: 0, tracking_id: 7, x: 30, y: 40 };
        let mut reporter = Reporter::default();
        let mut bytes = Vec::new();
        for other in [
            first,
            Slot { number: 1, ..first },
            Slot { number: 12, tracking_id: 9, ..first },
            Slot { number: 2, tracking_id: 9, y: 21_360, ..first },
        ] {
            assert!(reporter.publish(&mut bytes, &[first, other], 32_000, 21_360).is_err());
            assert!(bytes.is_empty());
        }
        let mut buffer = [0; 1];
        assert!(reporter.publish(&mut &mut buffer[..], &[first], 32_000, 21_360).is_err());
        reporter.publish(&mut bytes, &[first], 32_000, 21_360).unwrap();
        assert!(read(&bytes).contains(&(EV_ABS, ABS_MT_TRACKING_ID, 7)));
    }
}
