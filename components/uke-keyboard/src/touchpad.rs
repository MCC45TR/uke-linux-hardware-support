use std::time::{Duration, Instant};

const TAP_TIME: Duration = Duration::from_millis(280);
const TAP_RADIUS: f64 = 6.0;

#[derive(Debug, PartialEq)]
pub(crate) enum PadAction {
    Idle,
    Move(f64, f64),
    Scroll(f64, f64),
    Tap(u32),
    Drag(bool),
    FinishDoubleTap,
}

#[derive(Clone, Copy)]
struct Contact {
    fingers: u32,
    x: f64,
    y: f64,
}

struct Gesture {
    started: Instant,
    last_motion: Instant,
    velocity: f64,
    previous: Contact,
    origin: Contact,
    most_fingers: u32,
    moved: bool,
    may_tap: bool,
    dragging: bool,
    guarded: bool,
}

#[derive(Default)]
pub(crate) struct Touchpad {
    gesture: Option<Gesture>,
    tap_held: bool,
    // Owned by the QML pad's single-shot release timer, never an idle poll.
    waiting_for_retouch: bool,
}

/// Wayland fixed arguments have eight fractional bits. Round once at the
/// protocol boundary and carry the remainder across strokes in each axis.
#[derive(Default)]
pub(crate) struct MotionRemainder([f64; 2]);

impl MotionRemainder {
    pub(crate) fn take(&mut self, x: f64, y: f64) -> (f64, f64) {
        let mut out = [0.0; 2];
        for (i, v) in [x, y].into_iter().enumerate() {
            let delta = v + self.0[i];
            out[i] = (delta * 256.0).round() / 256.0;
            self.0[i] = delta - out[i];
        }
        (out[0], out[1])
    }
}

impl Touchpad {
    /// Continue a deliberate drag at an edge, never a tap or a parked finger.
    pub(crate) fn edge_velocity(&self, width: f64, height: f64, button: bool) -> (f64, f64) {
        let Some(g) = &self.gesture else { return (0.0, 0.0) };
        if (!g.dragging && !button) || !g.moved || g.guarded || g.previous.fingers != 1 {
            return (0.0, 0.0);
        }
        let axis = |position: f64, extent: f64| {
            if !extent.is_finite() || extent < 40.0 { return 0.0; }
            let zone = (extent * 0.07).clamp(8.0, 26.0);
            let edge = (position - extent * 0.5).signum();
            let pressure = (1.0 - position.min(extent - position) / zone).clamp(0.0, 1.0);
            edge * pressure * pressure * 720.0
        };
        (axis(g.previous.x, width), axis(g.previous.y, height))
    }

    pub(crate) fn rebase(&mut self) {
        if let Some(g) = &mut self.gesture {
            g.guarded = true;
            g.may_tap = false;
        }
    }

    pub(crate) fn can_hold(&self) -> bool {
        self.gesture.as_ref().is_some_and(|g| {
            g.most_fingers == 1 && g.may_tap && !g.guarded && !g.dragging && !g.moved
        })
    }

    pub(crate) fn hold(&mut self) -> bool {
        if !self.can_hold() {
            return false;
        }
        let g = self.gesture.as_mut().unwrap();
        g.may_tap = false;
        g.dragging = true;
        true
    }

    pub(crate) fn tap_held(&self) -> bool {
        self.tap_held
    }

    pub(crate) fn waiting_for_retouch(&self) -> bool {
        self.waiting_for_retouch
    }

    pub(crate) fn update(
        &mut self,
        fingers: u32,
        x: f64,
        y: f64,
        guarded: bool,
        now: Instant,
    ) -> PadAction {
        if !x.is_finite() || !y.is_finite() {
            return self.cancel();
        }
        if fingers == 0 {
            return self.finish(now, guarded);
        }

        let contact = Contact { fingers, x, y };
        let Some(gesture) = self.gesture.as_mut() else {
            let resume = std::mem::take(&mut self.waiting_for_retouch);
            let tapped = std::mem::take(&mut self.tap_held);
            let dragging = fingers == 1 && !guarded && (resume || tapped);
            self.gesture = Some(Gesture {
                started: now,
                last_motion: now,
                velocity: 0.0,
                previous: contact,
                origin: contact,
                most_fingers: fingers,
                moved: false,
                may_tap: !guarded && !resume,
                dragging,
                guarded,
            });
            return if (resume || tapped) && !dragging {
                PadAction::Drag(false)
            } else {
                PadAction::Idle
            };
        };

        // Two fingers can overlap briefly when replacing the dragging finger.
        // Freeze motion until only one remains, then rebase without scrolling.
        if gesture.dragging && !guarded && fingers == 2 {
            gesture.may_tap = false;
            gesture.previous = contact;
            gesture.velocity = 0.0;
            return PadAction::Idle;
        }
        gesture.most_fingers = gesture.most_fingers.max(fingers);
        if guarded || gesture.guarded || gesture.previous.fingers != fingers {
            gesture.may_tap &= !guarded;
            gesture.guarded = guarded;
            gesture.origin = contact;
            gesture.previous = contact;
            gesture.last_motion = now;
            gesture.velocity = 0.0;
            if (guarded || fingers != 1) && std::mem::take(&mut gesture.dragging) {
                gesture.may_tap = false;
                return PadAction::Drag(false);
            }
            return PadAction::Idle;
        }

        let previous = std::mem::replace(&mut gesture.previous, contact);
        // Don't move the cursor off a narrow resize border while deciding
        // whether this is a tap/hold. Recover all displacement on first motion.
        let anchor = if !gesture.moved && (gesture.may_tap || gesture.dragging) && fingers == 1 {
            gesture.origin
        } else {
            previous
        };
        let dx = contact.x - anchor.x;
        let dy = contact.y - anchor.y;
        gesture.moved |=
            (contact.x - gesture.origin.x).hypot(contact.y - gesture.origin.y) > TAP_RADIUS;
        match fingers {
            // Lifting the other fingers at the end of a scroll must not nudge
            // the pointer onto a different menu entry.
            1 if !gesture.moved && (gesture.may_tap || gesture.dragging) => PadAction::Idle,
            1 if gesture.most_fingers == 1 => gesture.pointer_motion(dx, dy, now),
            2 if gesture.moved => PadAction::Scroll(dx, dy),
            _ => PadAction::Idle,
        }
    }

    pub(crate) fn cancel(&mut self) -> PadAction {
        let tapped = std::mem::take(&mut self.tap_held);
        let waiting = std::mem::take(&mut self.waiting_for_retouch);
        if self.gesture.take().is_some_and(|gesture| gesture.dragging) || waiting || tapped {
            PadAction::Drag(false)
        } else {
            PadAction::Idle
        }
    }

    fn finish(&mut self, now: Instant, guarded: bool) -> PadAction {
        let Some(gesture) = self.gesture.take() else {
            return PadAction::Idle;
        };
        if gesture.dragging {
            if gesture.moved && !guarded {
                self.waiting_for_retouch = true;
                return PadAction::Idle;
            }
            if !guarded && gesture.may_tap && now.duration_since(gesture.started) < TAP_TIME {
                return PadAction::FinishDoubleTap;
            }
            return PadAction::Drag(false);
        }
        if !guarded
            && gesture.may_tap
            && !gesture.moved
            && now.duration_since(gesture.started) < TAP_TIME
        {
            match gesture.most_fingers {
                1 => {
                    // Keep a single press for the retouch interval. A drag
                    // must never send a double click to a title bar.
                    self.tap_held = true;
                    return PadAction::Drag(true);
                }
                2 => return PadAction::Tap(273),
                3 => return PadAction::Tap(274),
                _ => {}
            }
        }
        PadAction::Idle
    }
}

impl Gesture {
    fn pointer_motion(&mut self, dx: f64, dy: f64, now: Instant) -> PadAction {
        if dx == 0.0 && dy == 0.0 {
            return PadAction::Idle;
        }
        let elapsed = now.duration_since(self.last_motion).as_secs_f64() * 1000.0;
        self.last_motion = now;
        if elapsed >= 65.0 || elapsed == 0.0 {
            self.velocity = 0.0;
            return PadAction::Move(dx, dy);
        }
        let sample = dx.hypot(dy) / elapsed.max(2.0);
        self.velocity += (sample - self.velocity) * (1.0 - (-elapsed / 11.0).exp());
        // Keep slow positioning 1:1. Fast strokes cross a large output
        // without discontinuities at the acceleration thresholds.
        let t = ((self.velocity - 0.16) / 1.15).clamp(0.0, 1.0);
        let gain = 1.0 + 4.6 * t * t * (3.0 - 2.0 * t);
        PadAction::Move(dx * gain, dy * gain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subpixel_steps_have_bounded_error_in_both_directions() {
        let mut motion = MotionRemainder::default();
        let mut total = (0.0, 0.0);
        for n in 1..=32000 {
            let (x,y) = motion.take(0.04, -0.013);
            total.0 += x;
            total.1 += y;
            assert!((total.0 - n as f64 * 0.04).abs() <= 1.0/512.0 + 1e-9);
            assert!((total.1 + n as f64 * 0.013).abs() <= 1.0/512.0 + 1e-9);
        }
    }

    #[test]
    fn edge_motion_stops_on_lift_and_rebases_after_finger_replacement() {
        let mut p = Touchpad::default();
        let t = Instant::now();
        p.update(1, 12.0, 15.0, false, t);
        p.update(1, 199.0, 0.0, false, t);
        assert_eq!(p.edge_velocity(200.0,100.0,false), (0.0,0.0));
        let (x,y) = p.edge_velocity(200.0,100.0,true);
        assert!(x > 500.0 && y < -500.0);
        p.rebase();
        assert_eq!(p.update(1, 80.0, 50.0, false, t),PadAction::Idle);
        assert_eq!(p.update(1, 81.0, 50.0, false, t),PadAction::Move(1.0,0.0));
        p.update(0, 0.0, 0.0, false, t);
        assert_eq!(p.edge_velocity(200.0,100.0,true), (0.0,0.0));
    }

    #[test]
    fn scroll_tail_does_not_move_the_pointer_or_click() {
        let mut p = Touchpad::default();
        let t = Instant::now();
        p.update(2, 20.0, 40.0, false, t);
        p.update(2, 20.0, 60.0, false, t);
        p.update(1, 50.0, 80.0, false, t);
        assert_eq!(p.update(1, 60.0, 82.0, false, t),PadAction::Idle);
        assert_eq!(p.update(0, 0.0, 0.0, false, t),PadAction::Idle);
    }

    #[test]
    fn a_fast_stroke_moves_farther_than_a_slow_stroke_with_the_same_distance() {
        fn stroke(step: u64) -> f64 {
            let mut pad = Touchpad::default();
            let start = Instant::now();
            pad.update(1, 0.0, 0.0, false, start);
            (1..=10)
                .map(|index| {
                    let time = start + Duration::from_millis(step * index);
                    match pad.update(1, index as f64 * 5.0, 0.0, false, time) {
                        PadAction::Idle if index == 1 => 0.,
                        PadAction::Move(x, 0.0) => x,
                        action => panic!("unexpected action: {action:?}"),
                    }
                })
                .sum()
        }
        assert_eq!(stroke(32), 50.0);
        assert!(stroke(5) > 125.0);
    }

    #[test]
    fn three_finger_tap_is_a_middle_click() {
        let mut pad = Touchpad::default();
        let time = Instant::now();
        pad.update(3, 12.0, 8.0, false, time);
        assert_eq!(pad.update(0, 12.0, 8.0, false, time), PadAction::Tap(274));
    }

    #[test]
    fn stationary_hold_drags_once_and_rejects_movement_or_extra_fingers() {
        let mut pad = Touchpad::default();
        let now = Instant::now();
        pad.update(1, 20., 24., false, now);
        assert!(pad.hold());
        assert!(!pad.hold());
        assert!(matches!(pad.update(1, 40., 24., false, now + Duration::from_millis(500)), PadAction::Move(..)));
        assert_eq!(pad.update(0, 0., 0., false, now + Duration::from_millis(600)), PadAction::Idle);
        assert!(pad.waiting_for_retouch());
        assert_eq!(pad.cancel(), PadAction::Drag(false));
        for (count, x, blocked) in [(1, 35., false), (2, 20., false), (1, 20., true)] {
            pad.update(1, 20., 24., false, now);
            pad.update(count, x, 24., blocked, now + Duration::from_millis(100));
            assert!(!pad.hold());
            assert_eq!(pad.cancel(), PadAction::Idle);
        }
    }

    #[test]
    fn jitter_on_a_resize_border_does_not_move_the_pointer_before_press() {
        let mut pad = Touchpad::default();
        let t = Instant::now();
        pad.update(1, 20., 20., false, t);
        assert_eq!(pad.update(1, 23., 18., false, t), PadAction::Idle);
        assert!(pad.hold());
        assert_eq!(pad.update(1, 19., 21., false, t), PadAction::Idle);
        assert_eq!(pad.update(1, 28., 24., false, t), PadAction::Move(8., 4.));
        assert_eq!(pad.update(2, 99., 20., false, t), PadAction::Idle);
        assert_eq!(pad.update(1, 170., 16., false, t), PadAction::Idle);
        assert_eq!(pad.update(1, 171., 19., false, t), PadAction::Move(1., 3.));
        assert_eq!(pad.cancel(), PadAction::Drag(false));
        assert_eq!(pad.cancel(), PadAction::Idle);
    }

    #[test]
    fn only_a_stationary_second_tap_generates_a_second_click() {
        let mut pad = Touchpad::default();
        let t = Instant::now();
        for twice in [false, true] {
            assert_eq!(pad.update(1, 10., 20., false, t), PadAction::Idle);
            assert_eq!(pad.update(0, 0., 0., false, t), PadAction::Drag(true));
            assert!(pad.tap_held());
            if twice {
                assert_eq!(pad.update(1, 14., 24., false, t), PadAction::Idle);
                assert_eq!(pad.update(0, 0., 0., false, t), PadAction::FinishDoubleTap);
            } else {
                assert_eq!(pad.cancel(), PadAction::Drag(false));
            }
            assert!(!pad.tap_held());
            assert_eq!(pad.cancel(), PadAction::Idle);
        }
    }

    #[test]
    fn double_tap_drag_releases_on_cancellation() {
        let mut pad = Touchpad::default();
        let time = Instant::now();
        assert_eq!(pad.update(1, 30.0, 30.0, false, time), PadAction::Idle);
        assert_eq!(pad.update(0, 30.0, 30.0, false, time), PadAction::Drag(true));
        assert_eq!(
            pad.update(1, 31.0, 30.0, false, time),
            PadAction::Idle
        );
        assert_eq!(
            pad.update(1, 60.0, 31.0, false, time),
            PadAction::Move(29.0, 1.0)
        );
        assert_eq!(pad.cancel(), PadAction::Drag(false));
    }

    #[test]
    fn drag_retouch_rebases_without_dropping_or_jumping() {
        let mut pad = Touchpad::default();
        let time = Instant::now();
        let again = time + Duration::from_millis(150);
        pad.update(1, 1.0, 1.0, false, time);
        assert_eq!(pad.update(0, 0.0, 0.0, false, time), PadAction::Drag(true));
        assert_eq!(pad.update(1, 2.0, 1.0, false, again), PadAction::Idle);
        pad.update(1, 200.0, 1.0, false, again);
        assert_eq!(pad.update(0, 0.0, 0.0, false, again), PadAction::Idle);
        assert!(pad.waiting_for_retouch());
        assert_eq!(pad.update(1, 5.0, 1.0, false, again), PadAction::Idle);
        assert_eq!(pad.update(1, 20.0, 1.0, false, again), PadAction::Move(15.0, 0.0));
        pad.update(0, 0.0, 0.0, false, again);
        assert_eq!(pad.cancel(), PadAction::Drag(false));
        assert_eq!(pad.cancel(), PadAction::Idle);
    }

    #[test]
    fn blocked_motion_resumes_with_no_jump_and_cannot_tap() {
        let mut pad = Touchpad::default();
        let time = Instant::now();
        let _ = pad.update(1, 12.0, 8.0, true, time);
        assert_eq!(pad.update(1, 25.0, 80.0, false, time), PadAction::Idle);
        assert_eq!(
            pad.update(1, 28.0, 80.0, false, time),
            PadAction::Move(3.0, 0.0)
        );
        assert_eq!(pad.update(0, 28.0, 80.0, false, time), PadAction::Idle);
    }

    #[test]
    fn coordinate_rebase_preserves_two_finger_scroll_and_tap() {
        let mut pad = Touchpad::default();
        let time = Instant::now();
        let _ = pad.update(1, 10.0, 10.0, false, time);
        assert_eq!(pad.update(2, 45.0, 60.0, false, time), PadAction::Idle);
        assert_eq!(pad.update(1, 10.0, 10.0, false, time), PadAction::Idle);
        assert_eq!(pad.update(0, 10.0, 10.0, false, time), PadAction::Tap(273));
        let _ = pad.update(2, 45.0, 60.0, false, time);
        assert_eq!(
            pad.update(2, 45.0, 76.0, false, time),
            PadAction::Scroll(0.0, 16.0)
        );
        assert_eq!(pad.update(0, 45.0, 76.0, false, time), PadAction::Idle);
    }
}
