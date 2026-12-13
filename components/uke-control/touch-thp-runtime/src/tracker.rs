// SPDX-License-Identifier: Apache-2.0
// NT36532 slot assignment and lifetime rules from the retained nvt_touch_core.

use super::input::{Slot, FINGER_SLOTS};
use super::packet::NODE_COUNT;

const DOWN_THRESHOLD: i32 = 300;
const UP_THRESHOLD: i32 = 220;

type Point = (i32, i32);

#[derive(Clone, Copy)]
pub struct Contact {
    pub x: i32,
    pub y: i32,
    pub peak: i32,
}

impl Contact {
    fn point(self) -> Point { (self.x, self.y) }
}

fn distance(first: Point, second: Point) -> i32 {
    let dx = (first.0 - second.0) as f32;
    let dy = (first.1 - second.1) as f32;
    let squared = dx * dx + dy * dy;
    squared.sqrt() as i32
}

#[derive(Clone, Copy)]
struct Assignment {
    cost: i32,
    selected: [u16; FINGER_SLOTS],
}

impl Assignment {
    const NONE: Self = Self { cost: i32::MAX, selected: [u16::MAX; FINGER_SLOTS] };
}

#[derive(Default)]
struct Workspace(Vec<Assignment>);

impl Workspace {
    fn assign(&mut self, predictions: &[Point], contacts: &[Point]) -> Vec<(usize, usize)> {
        assert!(predictions.len() <= FINGER_SLOTS && contacts.len() <= NODE_COUNT);
        if predictions.is_empty() || contacts.is_empty() {
            return Vec::new();
        }
        let transpose = predictions.len() > contacts.len();
        let (rows, columns) = if transpose { (contacts, predictions) } else { (predictions, contacts) };
        // Only the small side is a mask. The other side may span the whole electrode matrix.
        let states = 1 << rows.len();
        self.0.resize(states, Assignment::NONE);
        self.0.fill(Assignment::NONE);
        self.0[0].cost = 0;
        for (column, &point) in columns.iter().enumerate() {
            let mut distances = [0; FINGER_SLOTS];
            for (value, &row) in distances.iter_mut().zip(rows) {
                *value = distance(row, point);
            }
            for used in (0..states).rev() {
                let base = self.0[used];
                if base.cost == i32::MAX { continue; }
                for (row, &cost) in distances[..rows.len()].iter().enumerate() {
                    let bit = 1 << row;
                    if used & bit != 0 { continue; }
                    let mut candidate = base;
                    candidate.cost += cost;
                    candidate.selected[row] = column as u16;
                    let best = &mut self.0[used | bit];
                    if (candidate.cost, candidate.selected) < (best.cost, best.selected) {
                        *best = candidate;
                    }
                }
            }
        }
        let mut pairs: Vec<_> = self.0[states - 1].selected[..rows.len()].iter().enumerate().map(|(row, &column)| {
            let column = usize::from(column);
            if transpose { (column, row) } else { (row, column) }
        }).collect();
        pairs.sort_unstable();
        pairs
    }
}

#[derive(Clone, Copy)]
struct Active {
    id: u16,
    current: Point,
    previous: Point,
    age: i32,
}

#[derive(Default)]
pub struct Tracker {
    slots: [Option<Active>; FINGER_SLOTS],
    cursor: u16,
    workspace: Workspace,
    visible: Vec<Slot>,
}

impl Tracker {
    pub fn reset(&mut self) {
        self.slots.fill(None);
        self.cursor = 0;
        self.visible.clear();
    }

    fn id(&mut self, next: &[Option<Active>; FINGER_SLOTS]) -> u16 {
        for _ in 0..=2 * FINGER_SLOTS {
            let id = self.cursor;
            self.cursor = self.cursor.wrapping_add(1);
            if !self.slots.iter().chain(next).flatten().any(|slot| slot.id == id) {
                return id;
            }
        }
        unreachable!("two 12-slot tables cannot occupy 25 tracking IDs");
    }

    pub fn update(&mut self, contacts: &[Contact]) -> &[Slot] {
        let active: Vec<_> = self.slots.iter().copied().enumerate()
            .filter_map(|(number, slot)| slot.map(|slot| (number, slot))).collect();
        let predictions: Vec<_> = active.iter().map(|(_, slot)| {
            let (x, y) = slot.current;
            if active.len() <= 3 && slot.age >= 4 && distance(slot.current, slot.previous) >= 500 {
                (x + ((x - slot.previous.0) * 2).div_euclid(3),
                 y + ((y - slot.previous.1) * 2).div_euclid(3))
            } else {
                (x, y)
            }
        }).collect();
        let coordinates: Vec<_> = contacts.iter().map(|contact| contact.point()).collect();
        let assigned = self.workspace.assign(&predictions, &coordinates);
        let mut matched = [false; NODE_COUNT];
        let mut next = [None; FINGER_SLOTS];
        for (row, column) in assigned {
            let (number, previous) = active[row];
            let contact = contacts[column];
            matched[column] = true;
            if contact.peak >= UP_THRESHOLD {
                next[number] = Some(Active {
                    id: previous.id, previous: previous.current, current: contact.point(),
                    age: previous.age.saturating_add(1),
                });
            }
        }
        let slots = self.slots;
        let mut free = slots.iter().enumerate().filter(|(_, slot)| slot.is_none()).map(|(number, _)| number);
        for (column, &contact) in contacts.iter().enumerate() {
            if matched[column] || contact.peak < DOWN_THRESHOLD {
                continue;
            }
            let Some(number) = free.next() else { break; };
            let point = contact.point();
            next[number] = Some(Active { id: self.id(&next), current: point, previous: point, age: 1 });
        }
        self.slots = next;
        self.visible.clear();
        self.visible.extend(next.iter().enumerate().filter_map(|(number, slot)| {
            let slot = slot.filter(|slot| slot.age >= 2)?;
            Some(Slot { number, tracking_id: i32::from(slot.id), x: slot.current.0, y: slot.current.1 })
        }));
        &self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_assignment_keeps_lexicographic_ties_in_each_orientation() {
        let mut workspace = Workspace::default();
        assert_eq!(workspace.assign(&[(0, 0), (3, 0)], &[(2, 0), (-3, 0)]), [(0, 1), (1, 0)]);
        assert_eq!(workspace.assign(&[(0, 0), (0, 0)], &[(5, 0), (-5, 0), (5, 0)]), [(0, 0), (1, 1)]);
        assert_eq!(workspace.assign(&[(0, 0), (0, 0), (0, 0)], &[(5, 0), (-5, 0)]), [(0, 0), (1, 1)]);
    }

    #[test]
    fn delays_initial_contacts_and_never_reuses_a_lifting_slot_or_live_id() {
        let contact = |x, peak| Contact { x, y: 0, peak };
        let mut tracker = Tracker { cursor: u16::MAX, ..Tracker::default() };
        assert!(tracker.update(&[contact(50, 299)]).is_empty());
        assert!(tracker.update(&[contact(50, 300)]).is_empty());
        let first = tracker.update(&[contact(50, 220)]);
        assert_eq!((first[0].number, first[0].tracking_id), (0, 65_535));
        assert!(tracker.update(&[contact(50, 219), contact(4000, 400)]).is_empty());
        let second = tracker.update(&[contact(4000, 400)]);
        assert_eq!((second[0].number, second[0].tracking_id), (1, 0));
        assert!(tracker.update(&[]).is_empty());
        tracker.reset();
        assert!(tracker.update(&[contact(500, 500)]).is_empty());
        assert_eq!(tracker.update(&[contact(500, 500)])[0].tracking_id, 0);
    }
}
