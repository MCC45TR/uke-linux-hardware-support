// SPDX-License-Identifier: MIT

use super::terminal::{PointerEvent, PointerKind};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    pub row: i32,
    pub column: i32,
    pub height: i32,
    pub width: i32,
}

impl Rect {
    pub fn contains(&self, row: i32, column: i32) -> bool {
        row >= self.row && row < self.row.saturating_add(self.height)
            && column >= self.column && column < self.column.saturating_add(self.width)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Gesture<T> {
    Activate(T),
    Scroll(i32),
    Drag(i32),
}

struct Press<T> {
    target: T,
    row: i32,
    column: i32,
    last_row: i32,
    dragging: bool,
}

pub struct Touch<T> {
    press: Option<Press<T>>,
    next_tap: Option<Instant>,
}

impl<T: Clone + Eq> Touch<T> {
    pub fn new() -> Self {
        Self { press: None, next_tap: None }
    }

    pub fn invalidate(&mut self) {
        self.press = None;
    }

    pub fn after_navigation(&mut self, now: Instant) {
        self.invalidate();
        self.next_tap = Some(now + Duration::from_millis(250));
    }

    pub fn handle(&mut self, event: PointerEvent, target: Option<&T>, now: Instant) -> Option<Gesture<T>> {
        let ready = self.next_tap.is_none_or(|next| now >= next);
        match event.kind {
            PointerKind::Wheel(delta) => {
                self.invalidate();
                Some(Gesture::Scroll(delta))
            }
            PointerKind::Release => {
                let press = self.press.take()?;
                let same_target = target == Some(&press.target);
                let within_tap = press.row.abs_diff(event.row) <= 1
                    && press.column.abs_diff(event.column) <= 2;
                (ready && !press.dragging && same_target && within_tap)
                    .then_some(Gesture::Activate(press.target))
            }
            PointerKind::Press | PointerKind::Move => {
                if let Some(press) = self.press.as_mut() {
                    press.dragging |= press.row.abs_diff(event.row) > 1
                        || press.column.abs_diff(event.column) > 2;
                    if press.dragging && event.row != press.last_row {
                        let delta = press.last_row.saturating_sub(event.row);
                        press.last_row = event.row;
                        return Some(Gesture::Drag(delta));
                    }
                } else if ready && event.kind == PointerKind::Press {
                    self.press = Some(Press {
                        target: target?.clone(), row: event.row, column: event.column,
                        last_row: event.row, dragging: false,
                    });
                }
                None
            }
        }
    }
}

impl<T: Clone + Eq> Default for Touch<T> {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tap_drag_wheel_and_navigation_remain_distinct() {
        let start = Instant::now();
        let mut touch = Touch::new();
        let event = |row, column, kind| PointerEvent { row, column, kind };
        for (end, expected) in [(5, Some(Gesture::Activate(7))), (6, None)] {
            assert_eq!(touch.handle(event(4, 2, PointerKind::Press), Some(&7), start), None);
            assert_eq!(touch.handle(event(end, 3, PointerKind::Release), Some(&7), start), expected);
        }
        touch.handle(event(8, 2, PointerKind::Press), Some(&7), start);
        assert_eq!(touch.handle(event(4, 2, PointerKind::Move), None, start), Some(Gesture::Drag(4)));
        assert_eq!(touch.handle(event(8, 2, PointerKind::Move), None, start), Some(Gesture::Drag(-4)));
        assert_eq!(touch.handle(event(8, 2, PointerKind::Release), Some(&7), start), None);
        assert_eq!(touch.handle(event(8, 2, PointerKind::Wheel(3)), None, start), Some(Gesture::Scroll(3)));

        touch.handle(event(4, 2, PointerKind::Press), Some(&7), start);
        touch.invalidate();
        assert_eq!(touch.handle(event(4, 2, PointerKind::Release), Some(&7), start), None);
        touch.after_navigation(start);
        for millis in [249, 250] {
            let now = start + Duration::from_millis(millis);
            touch.handle(event(4, 2, PointerKind::Press), Some(&7), now);
            let expected = (millis == 250).then_some(Gesture::Activate(7));
            assert_eq!(touch.handle(event(4, 2, PointerKind::Release), Some(&7), now), expected);
        }
    }
}
