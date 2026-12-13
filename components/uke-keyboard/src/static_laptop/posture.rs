const MAX_SAMPLE_AGE_US: u64 = 2_000_000;
const EXIT_SETTLE_US: u64 = 3_000_000;
const MAX_TILT_RANGE: f64 = 2.0;
const CLOSE_DEGREES: f64 = 45.0;
const REOPEN_DEGREES: f64 = 40.0;

#[derive(Clone, Copy, Debug)]
pub struct PostureSample {
    pub known: bool,
    pub inclination: f64,
    pub boot_time_us: u64,
}

#[derive(Clone, Copy)]
pub struct LaptopAdmission {
    pub unlocked_local_session: bool,
    pub external_output_present: bool,
    pub typing_keyboard_attached: Option<bool>,
    pub pointer_boundary_ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaptopTransition {
    Keep,
    Enter,
    Restore,
}

#[derive(Default)]
pub struct LaptopPolicy {
    last_sample_us: u64,
    fresh_until_us: Option<u64>,
    needs_flat_sample: bool,
    dismissed: bool,
    manual_entry: bool,
    // First sample and extrema within the current uninterrupted exit interval.
    settled: Option<(u64, f64, f64)>,
}

impl LaptopPolicy {
    pub fn observe(&mut self, sample: PostureSample, now_us: u64) {
        let timestamp = sample.boot_time_us;
        let fresh = timestamp > 0
            && now_us
                .checked_sub(timestamp)
                .is_some_and(|age| age < MAX_SAMPLE_AGE_US);
        if !sample.known || !fresh {
            self.settled = None;
            self.fresh_until_us = None;
            if fresh {
                self.last_sample_us = self.last_sample_us.max(timestamp);
            }
            return;
        }
        if timestamp <= self.last_sample_us {
            return;
        }
        if self.fresh_until_us.is_none_or(|expiry| timestamp >= expiry) {
            self.settled = None;
        }
        self.last_sample_us = timestamp;
        if !(0.0..=180.0).contains(&sample.inclination) {
            self.fresh_until_us = None;
            self.settled = None;
            return;
        }
        let angle = sample.inclination;
        self.settled = if angle > CLOSE_DEGREES {
            let (start, low, high) = self.settled.unwrap_or((timestamp, angle, angle));
            let (low, high) = (low.min(angle), high.max(angle));
            Some(if high - low > MAX_TILT_RANGE {
                (timestamp, angle, angle)
            } else {
                (start, low, high)
            })
        } else {
            None
        };
        if sample.inclination > CLOSE_DEGREES {
            self.needs_flat_sample = true;
        } else if sample.inclination < REOPEN_DEGREES {
            self.needs_flat_sample = false;
        }
        self.fresh_until_us = timestamp.checked_add(MAX_SAMPLE_AGE_US);
    }

    pub fn provider_lost(&mut self) {
        self.settled = None;
        self.last_sample_us = 0;
        self.fresh_until_us = None;
    }

    pub fn fresh_until_us(&self) -> Option<u64> {
        self.fresh_until_us
    }

    pub fn normal_keyboard(&mut self) {
        self.dismissed = true;
        self.manual_entry = false;
    }

    pub(crate) fn request_entry(&mut self) {
        self.dismissed = false;
        self.manual_entry = true;
    }

    pub(crate) fn dismissed(&self) -> bool {
        self.dismissed
    }

    /// `active` describes the applied mode, including any layout awaiting restoration.
    pub fn transition(
        &mut self,
        admission: LaptopAdmission,
        active: bool,
        now_us: u64,
    ) -> LaptopTransition {
        self.transition_with_pad(admission, active, now_us, false)
    }

    pub(crate) fn transition_with_pad(
        &mut self,
        admission: LaptopAdmission,
        active: bool,
        now_us: u64,
        pad_with_keyboard: bool,
    ) -> LaptopTransition {
        if !admission.external_output_present {
            self.dismissed = false;
            self.manual_entry = false;
        }
        if !admission.unlocked_local_session {
            self.manual_entry = false;
        }
        // A deliberate button press may start the deck upright. Once the
        // tablet is put flat again, normal three-second tilt exit resumes.
        if active && !self.needs_flat_sample && self.fresh_until_us.is_some_and(|t| now_us < t) {
            self.manual_entry = false;
        }
        let tilt_exit = self.settled.is_some_and(|(start, _, _)| {
            self.last_sample_us.saturating_sub(start) >= EXIT_SETTLE_US
        });
        let eligible = admission.unlocked_local_session
            && admission.external_output_present
            && admission.typing_keyboard_attached.is_some_and(|attached| !attached || pad_with_keyboard)
            && admission.pointer_boundary_ready
            && (self.manual_entry || if active { !tilt_exit } else { !self.needs_flat_sample })
            && self.fresh_until_us.is_some_and(|expiry| now_us < expiry);
        match (active, eligible && !self.dismissed) {
            (false, true) => LaptopTransition::Enter,
            (true, false) => LaptopTransition::Restore,
            _ => LaptopTransition::Keep,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LaptopTransition::{Enter, Keep, Restore};

    const READY: LaptopAdmission = LaptopAdmission {
        unlocked_local_session: true,
        external_output_present: true,
        typing_keyboard_attached: Some(false),
        pointer_boundary_ready: true,
    };

    fn sample(policy: &mut LaptopPolicy, inclination: f64, time: u64) {
        policy.observe(
            PostureSample {
                known: true,
                inclination,
                boot_time_us: time,
            },
            time,
        );
    }

    #[test]
    fn exits_after_three_stable_seconds_above_45_and_reopens_strictly_below_40() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 45.0, 100);
        assert_eq!(policy.transition(READY, false, 100), Enter);
        sample(&mut policy, 45.01, 101);
        assert_eq!(policy.transition(READY, true, 101), Keep);
        for (second, angle) in [61.0, 65.0, 66.0, 65.1, 66.4].into_iter().enumerate() {
            let now = (second as u64 + 1) * 1_000_000;
            sample(&mut policy, angle, now);
            assert_eq!(policy.transition(READY, true, now), if second < 4 { Keep } else { Restore });
        }
        sample(&mut policy, 40.0, 5_000_100);
        assert_eq!(policy.transition(READY, false, 5_000_100), Keep);
        sample(&mut policy, 39.99, 5_000_101);
        assert_eq!(policy.transition(READY, false, 5_000_101), Enter);
    }

    #[test]
    fn crossing_back_or_losing_continuity_restarts_the_three_seconds() {
        let mut policy = LaptopPolicy::default();
        for (time, angle) in [(1, 65.), (2, 65.), (3, 44.), (4, 65.), (5, 65.), (7, 65.), (8, 65.)] {
            sample(&mut policy, angle, time * 1_000_000);
            assert_eq!(policy.transition(READY, true, time * 1_000_000), Keep);
        }
    }

    #[test]
    fn expires_without_waiting_for_another_frame() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        let expiry = policy.fresh_until_us().unwrap();
        assert_eq!(expiry, 100 + MAX_SAMPLE_AGE_US);
        assert_eq!(policy.transition(READY, true, expiry - 1), Keep);
        assert_eq!(policy.transition(READY, true, expiry), Restore);
    }

    #[test]
    fn invalidation_does_not_admit_a_replayed_earlier_value() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        policy.observe(
            PostureSample {
                known: false,
                inclination: 0.0,
                boot_time_us: 110,
            },
            110,
        );
        assert_eq!(policy.transition(READY, true, 110), Restore);
        policy.observe(
            PostureSample {
                known: true,
                inclination: 10.0,
                boot_time_us: 109,
            },
            111,
        );
        assert_eq!(policy.transition(READY, false, 111), Keep);
        sample(&mut policy, 10.0, 112);
        assert_eq!(policy.transition(READY, false, 112), Enter);
    }

    #[test]
    fn a_lost_provider_invalidates_its_frame_and_preserves_closed_hysteresis() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        policy.provider_lost();
        assert_eq!(policy.transition(READY, true, 101), Restore);
        sample(&mut policy, 50.0, 102);
        policy.provider_lost();
        sample(&mut policy, 42.0, 103);
        assert_eq!(policy.transition(READY, false, 103), Keep);
        sample(&mut policy, 39.0, 104);
        assert_eq!(policy.transition(READY, false, 104), Enter);
    }

    #[test]
    fn pad_requires_known_keyboard_and_all_existing_session_guards() {
        let mut p = LaptopPolicy::default();
        let attached = LaptopAdmission { typing_keyboard_attached: Some(true), ..READY };
        sample(&mut p, 15.0, 100);
        assert_eq!(p.transition(attached, false, 100), Keep);
        assert_eq!(p.transition_with_pad(attached, false, 100, true), Enter);
        assert_eq!(p.transition_with_pad(attached, true, 100, true), Keep);
        for invalid in [
            LaptopAdmission { typing_keyboard_attached: None, ..attached },
            LaptopAdmission { unlocked_local_session: false, ..attached },
            LaptopAdmission { pointer_boundary_ready: false, ..attached },
            LaptopAdmission { external_output_present: false, ..attached },
        ] {
            p.request_entry();
            assert_eq!(p.transition_with_pad(invalid, true, 100, true), Restore);
        }
        p.request_entry();
        assert_eq!(p.transition_with_pad(attached, true, MAX_SAMPLE_AGE_US + 100, true), Restore);
    }

    #[test]
    fn explicit_entry_while_upright_preserves_exit_after_next_flat_sample() {
        let mut p = LaptopPolicy::default();
        sample(&mut p, 75., 100);
        assert_eq!(p.transition(READY, false, 100), Keep);
        p.request_entry();
        assert_eq!(p.transition(READY, false, 101), Enter);
        for i in 1..=4 {
            sample(&mut p, 75., i * 1_000_000);
            assert_eq!(p.transition(READY, true, i * 1_000_000), Keep);
        }
        sample(&mut p, 15., 5_000_000);
        assert_eq!(p.transition(READY, true, 5_000_000), Keep);
        for i in 6..=9 {
            sample(&mut p, 75., i * 1_000_000);
            assert_eq!(p.transition(READY, true, i * 1_000_000), if i == 9 {Restore} else {Keep});
        }
    }

    #[test]
    fn rejects_invalid_angles_and_future_time() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        for (time, inclination) in [
            (101, f64::NAN),
            (102, f64::INFINITY),
            (103, -1.0),
            (104, 181.0),
        ] {
            sample(&mut policy, inclination, time);
            assert_eq!(policy.transition(READY, true, time), Restore);
        }
        policy.observe(
            PostureSample {
                known: true,
                inclination: 10.0,
                boot_time_us: 110,
            },
            109,
        );
        assert_eq!(policy.transition(READY, false, 109), Keep);
    }

    #[test]
    fn keyboard_display_session_and_pointer_admission_can_revoke_a_live_mode() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        for admission in [
            LaptopAdmission {
                typing_keyboard_attached: Some(true),
                ..READY
            },
            LaptopAdmission {
                typing_keyboard_attached: None,
                ..READY
            },
            LaptopAdmission {
                external_output_present: false,
                ..READY
            },
            LaptopAdmission {
                unlocked_local_session: false,
                ..READY
            },
            LaptopAdmission {
                pointer_boundary_ready: false,
                ..READY
            },
        ] {
            assert_eq!(policy.transition(admission, true, 100), Restore);
            assert_eq!(policy.transition(admission, false, 100), Keep);
        }
    }

    #[test]
    fn manual_exit_lasts_until_disconnect_or_explicit_reentry() {
        let mut policy = LaptopPolicy::default();
        sample(&mut policy, 10.0, 100);
        policy.normal_keyboard();
        assert_eq!(policy.transition(READY, true, 101), Restore);
        policy.normal_keyboard();
        assert_eq!(policy.transition(READY, false, 102), Keep);
        sample(&mut policy, 50.0, 103);
        assert_eq!(policy.transition(READY, false, 103), Keep);
        sample(&mut policy, 39.0, 104);
        assert_eq!(policy.transition(READY, false, 104), Keep);
        let locked = LaptopAdmission { unlocked_local_session: false, ..READY };
        assert_eq!(policy.transition(locked, false, 105), Keep);
        assert_eq!(policy.transition(READY, false, 106), Keep);
        policy.request_entry();
        assert_eq!(policy.transition(READY, false, 107), Enter);
        policy.normal_keyboard();
        let disconnected = LaptopAdmission { external_output_present: false, ..READY };
        assert_eq!(policy.transition(disconnected, false, 108), Keep);
        assert_eq!(policy.transition(READY, false, 109), Enter);
    }
}
