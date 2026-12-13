// SPDX-License-Identifier: MIT

pub const CONTACTS: usize = 5;
pub const WIDTH: u16 = 1200;
pub const HEIGHT: u16 = 756;
pub const UNITS_PER_MM: i32 = 12;
pub const FRAME_BYTES: usize = CONTACTS * 6;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
pub const ABS_X: u16 = 0;
pub const ABS_Y: u16 = 1;
pub const ABS_MT_SLOT: u16 = 47;
pub const ABS_MT_POSITION_X: u16 = 53;
pub const ABS_MT_POSITION_Y: u16 = 54;
pub const ABS_MT_TRACKING_ID: u16 = 57;
pub const BTN_TOUCH: u16 = 330;
pub const TOOL_CODES: [u16; CONTACTS] = [325, 333, 334, 335, 328];
pub const MAX_EVENTS: usize = CONTACTS * 5 + 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Point {
    id: u16,
    x: u16,
    y: u16,
}

#[derive(Default)]
pub struct Contacts([Option<Point>; CONTACTS]);

impl Contacts {
    /// Each entry contains the nonzero contact id, then x and y in little endian.
    /// An unoccupied entry contains six zero bytes. Complete frames allow the
    /// receiver to reconcile a new snapshot with its last accepted frame.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut frame = Self::default();
        if bytes.len() != FRAME_BYTES {
            return None;
        }
        for (index, entry) in bytes.chunks_exact(6).enumerate() {
            let id = u16::from_le_bytes([entry[0], entry[1]]);
            let x = u16::from_le_bytes([entry[2], entry[3]]);
            let y = u16::from_le_bytes([entry[4], entry[5]]);
            if id == 0 {
                if x != 0 || y != 0 {
                    return None;
                }
                continue;
            }
            if x > WIDTH || y > HEIGHT || frame.0[..index].iter().flatten().any(|p| p.id == id) {
                return None;
            }
            frame.0[index] = Some(Point { id, x, y });
        }
        Some(frame)
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Event {
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

pub struct Events {
    events: [Event; MAX_EVENTS],
    len: usize,
}

impl Events {
    fn new() -> Self {
        Self {
            events: [Event::default(); MAX_EVENTS],
            len: 0,
        }
    }

    fn push(&mut self, kind: u16, code: u16, value: i32) {
        self.events[self.len] = Event { kind, code, value };
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[Event] {
        &self.events[..self.len]
    }
}

#[derive(Clone, Copy)]
struct Slot {
    point: Point,
    tracking: u16,
}

#[derive(Default)]
pub struct TouchFrames {
    slots: [Option<Slot>; CONTACTS],
    next_tracking: u16,
}

impl TouchFrames {
    pub fn apply(&mut self, frame: &Contacts) -> Events {
        let mut updated = [None; CONTACTS];
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(slot) = slot {
                updated[index] = frame
                    .0
                    .iter()
                    .flatten()
                    .find(|point| point.id == slot.point.id)
                    .map(|point| Slot {
                        point: *point,
                        tracking: slot.tracking,
                    });
            }
        }
        for point in frame.0.iter().flatten() {
            if updated
                .iter()
                .flatten()
                .any(|slot| slot.point.id == point.id)
            {
                continue;
            }
            let tracking = self.tracking_id(&updated);
            if let Some(free) = updated.iter_mut().find(|slot| slot.is_none()) {
                *free = Some(Slot {
                    point: *point,
                    tracking,
                });
            }
        }

        let mut events = Events::new();
        let before = self.slots.iter().flatten().count();
        let after = updated.iter().flatten().count();
        if before != after {
            if before == 0 || after == 0 {
                events.push(EV_KEY, BTN_TOUCH, i32::from(after != 0));
            }
            if before != 0 {
                events.push(EV_KEY, TOOL_CODES[before - 1], 0);
            }
            if after != 0 {
                events.push(EV_KEY, TOOL_CODES[after - 1], 1);
            }
        }

        for (index, (old, next)) in self.slots.iter().zip(&updated).enumerate() {
            let changed = old.map(|old| (old.point, old.tracking))
                != next.map(|next| (next.point, next.tracking));
            if !changed {
                continue;
            }
            events.push(EV_ABS, ABS_MT_SLOT, index as i32);
            let replaced = old.map(|slot| slot.tracking) != next.map(|slot| slot.tracking);
            if replaced && old.is_some() {
                events.push(EV_ABS, ABS_MT_TRACKING_ID, -1);
            }
            if let Some(next) = next {
                if replaced {
                    events.push(EV_ABS, ABS_MT_TRACKING_ID, i32::from(next.tracking));
                }
                events.push(EV_ABS, ABS_MT_POSITION_X, i32::from(next.point.x));
                events.push(EV_ABS, ABS_MT_POSITION_Y, i32::from(next.point.y));
            }
        }

        if let Some(slot) = updated.iter().flatten().next().filter(|_| events.len != 0) {
            events.push(EV_ABS, ABS_X, i32::from(slot.point.x));
            events.push(EV_ABS, ABS_Y, i32::from(slot.point.y));
        }
        if events.len != 0 {
            events.push(EV_SYN, SYN_REPORT, 0);
        }
        self.slots = updated;
        events
    }

    fn tracking_id(&mut self, updated: &[Option<Slot>; CONTACTS]) -> u16 {
        loop {
            self.next_tracking = self.next_tracking.wrapping_add(1).max(1);
            if !self
                .slots
                .iter()
                .chain(updated)
                .flatten()
                .any(|slot| slot.tracking == self.next_tracking)
            {
                return self.next_tracking;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(points: &[[u16; 3]]) -> [u8; FRAME_BYTES] {
        let mut bytes = [0; FRAME_BYTES];
        for (record, point) in bytes.chunks_exact_mut(6).zip(points) {
            for (value, target) in point.iter().zip(record.chunks_exact_mut(2)) {
                target.copy_from_slice(&value.to_le_bytes());
            }
        }
        bytes
    }

    fn apply(frames: &mut TouchFrames, points: &[[u16; 3]]) -> Events {
        frames.apply(&Contacts::decode(&encode(points)).expect("canonical test frame"))
    }

    fn tracking(events: &Events) -> Vec<i32> {
        events
            .as_slice()
            .iter()
            .filter_map(|event| {
                (event.kind == EV_ABS && event.code == ABS_MT_TRACKING_ID).then_some(event.value)
            })
            .collect()
    }

    #[test]
    fn validates_record_size_contact_identity_and_bounds() {
        assert!(Contacts::decode(&encode(&[[6, WIDTH, HEIGHT]])).is_some());
        assert!(Contacts::decode(&[0; FRAME_BYTES - 1]).is_none());
        assert!(Contacts::decode(&encode(&[[6, WIDTH + 1, 10]])).is_none());
        assert!(Contacts::decode(&encode(&[[0, 10, 0]])).is_none());
        assert!(Contacts::decode(&encode(&[[6, 0, 0], [6, 30, 24]])).is_none());
    }

    #[test]
    fn identity_follows_contacts_instead_of_their_wire_order() {
        let mut state = TouchFrames::default();
        let began = apply(&mut state, &[[2, 12, 30], [4, 80, 30]]);
        assert_eq!(tracking(&began), vec![1, 2]);
        let same = apply(&mut state, &[[4, 80, 30], [2, 12, 30]]);
        assert!(same.as_slice().is_empty());
        let changed = apply(&mut state, &[[4, 86, 28], [5, 25, 30]]);
        assert_eq!(tracking(&changed), vec![-1, 3]);
    }

    #[test]
    fn five_contacts_release_with_tool_and_touch_keys() {
        let mut state = TouchFrames::default();
        let began = apply(
            &mut state,
            &[
                [1, 10, 45],
                [2, 20, 55],
                [3, 30, 65],
                [4, 40, 75],
                [5, 50, 85],
            ],
        );
        assert_eq!(
            began.as_slice()[0],
            Event {
                kind: EV_KEY,
                code: BTN_TOUCH,
                value: 1
            }
        );
        assert_eq!(
            began.as_slice()[1],
            Event {
                kind: EV_KEY,
                code: TOOL_CODES[4],
                value: 1
            }
        );
        let end = apply(&mut state, &[]);
        assert_eq!(
            end.as_slice()[0],
            Event {
                kind: EV_KEY,
                code: BTN_TOUCH,
                value: 0
            }
        );
        assert_eq!(
            end.as_slice()[1],
            Event {
                kind: EV_KEY,
                code: TOOL_CODES[4],
                value: 0
            }
        );
        assert_eq!(tracking(&end), vec![-1; CONTACTS]);
        assert_eq!(end.as_slice().last().unwrap().kind, EV_SYN);
    }

    #[test]
    fn tracking_counter_wrap_excludes_ids_that_are_still_active() {
        let mut state = TouchFrames::default();
        assert_eq!(tracking(&apply(&mut state, &[[1, 50, 30]])), vec![1]);
        state.next_tracking = u16::MAX;
        assert_eq!(
            tracking(&apply(&mut state, &[[1, 50, 30], [2, 60, 30]])),
            vec![2]
        );
    }
}
