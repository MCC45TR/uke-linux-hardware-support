// SPDX-License-Identifier: MIT

use std::time::{Duration, Instant};

use super::Snapshot;

const BOOT_KEY_HOLD: Duration = Duration::from_secs(2);
const SCREEN_ON: Duration = Duration::from_secs(15);
const MAX_POLL_MS: i32 = 1000;

pub(super) fn valid_full_seconds(seconds: i32) -> bool {
    (1..=9999 * 60).contains(&seconds)
}

#[derive(Clone, Default)]
pub(super) struct Observation {
    pub(super) percent: Option<i32>,
    pub(super) present: Option<i32>,
    pub(super) online: Option<i32>,
    pub(super) status: Vec<u8>,
    pub(super) health: Vec<u8>,
    pub(super) power_uw: Option<i32>,
    pub(super) voltage_uv: Option<i32>,
    pub(super) current_ua: Option<i32>,
    pub(super) temperature_decic: Option<i32>,
    pub(super) full_seconds: Option<i32>,
    pub(super) charge_full_uah: Option<i32>,
}

// The Uke gauge reports no time to full. Estimate it in a straight line from
// the energy still missing and the charging power, as UPower does for the
// desktop: (100 - percent) % of charge_full at the present voltage.
fn estimate_full_seconds(percent: i32, charge_full_uah: i32, voltage_uv: i32, power_uw: i64) -> Option<i32> {
    if !(0..100).contains(&percent) || charge_full_uah <= 0 || voltage_uv <= 0 || power_uw <= 0 {
        return None;
    }
    let missing_uwh = i128::from(100 - percent) * i128::from(charge_full_uah) * i128::from(voltage_uv) / 100 / 1_000_000;
    i32::try_from(missing_uwh * 3600 / i128::from(power_uw)).ok()
}

impl Observation {
    pub(super) fn snapshot(self) -> Snapshot {
        let percent = self.percent.filter(|percent| (0..=100).contains(percent));
        let valid = percent.is_some() && self.present == Some(1) && !self.status.is_empty() && !self.health.is_empty();
        let power = self.power_uw.map(i64::from).or_else(|| {
            let voltage = self.voltage_uv.filter(|voltage| *voltage > 0)?;
            let current = self.current_ua?;
            Some(i64::from(voltage) * i64::from(current) / 1_000_000)
        });
        Snapshot {
            valid,
            input_known: matches!(self.online, Some(0 | 1)),
            online: self.online == Some(1),
            power_estimated: power.is_some(),
            percent: percent.filter(|_| valid).unwrap_or(0),
            status: self.status,
            health: self.health,
            power_uw: power,
            temperature_decic: self.temperature_decic.map(i64::from),
            full_seconds: self.full_seconds
                .filter(|seconds| valid_full_seconds(*seconds))
                .or_else(|| estimate_full_seconds(percent?, self.charge_full_uah?, self.voltage_uv?, power?))
                .filter(|seconds| valid_full_seconds(*seconds)).map(i64::from),
            ..Snapshot::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Key {
    Power,
    VolumeUp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum KeyEvent {
    Pressed(Key),
    Released(Key),
    EventsDropped,
}

pub(super) struct ChargingSession {
    screen_until: Option<Instant>,
    pressed: [Option<(usize, Instant)>; 2],
    volume_start: Option<usize>,
    unplugged: Option<Instant>,
    blank: bool,
}

impl ChargingSession {
    pub(super) fn new() -> Self {
        Self { screen_until: None, pressed: [None; 2], volume_start: None, unplugged: None, blank: false }
    }

    pub(super) fn key_event(&mut self, source: usize, event: KeyEvent, now: Instant) -> bool {
        match event {
            KeyEvent::Pressed(key) => {
                let pressed = &mut self.pressed[key as usize];
                if pressed.is_some() {
                    return false;
                }
                *pressed = Some((source, now + BOOT_KEY_HOLD));
                if key == Key::Power {
                    self.screen_until = Some(now + SCREEN_ON);
                    return self.blank;
                }
                self.volume_start = None;
            }
            KeyEvent::Released(key) => {
                let pressed = &mut self.pressed[key as usize];
                if let Some((device, deadline)) = *pressed {
                    if device == source {
                        *pressed = None;
                        if key == Key::VolumeUp && now >= deadline {
                            // The bootloader interprets Volume Up held during reboot as recovery.
                            self.volume_start = Some(source);
                        }
                    }
                }
            }
            KeyEvent::EventsDropped => {
                for pressed in &mut self.pressed {
                    if pressed.is_some_and(|(device, _)| device == source) {
                        *pressed = None;
                    }
                }
                if self.volume_start == Some(source) {
                    self.volume_start = None;
                }
            }
        }
        false
    }

    pub(super) fn boot_requested(&self, now: Instant) -> bool {
        self.volume_start.is_some() || self.power_deadline().is_some_and(|deadline| now >= deadline)
    }

    fn power_deadline(&self) -> Option<Instant> {
        if self.pressed[Key::VolumeUp as usize].is_some() {
            return None;
        }
        self.pressed[Key::Power as usize].map(|(_, deadline)| deadline)
    }

    pub(super) fn poll_timeout_ms(&self, now: Instant) -> i32 {
        self.power_deadline().into_iter()
            .chain(self.screen_until)
            .map(|deadline| deadline.saturating_duration_since(now).as_nanos().div_ceil(1_000_000))
            .min().unwrap_or(MAX_POLL_MS as u128).min(MAX_POLL_MS as u128) as i32
    }

    pub(super) fn poweroff_requested(&mut self, sample: &Snapshot, now: Instant) -> bool {
        if !sample.input_known || sample.online {
            self.unplugged = None;
            return false;
        }
        let since = *self.unplugged.get_or_insert(now);
        now.saturating_duration_since(since) >= Duration::from_secs(3)
    }

    pub(super) fn screen_ready(&mut self, now: Instant) {
        self.screen_until = Some(now + SCREEN_ON);
        self.blank = false;
    }

    pub(super) fn should_blank(&mut self, now: Instant) -> bool {
        if self.screen_until.is_some_and(|deadline| now >= deadline) {
            self.screen_until = None;
            return !self.blank;
        }
        false
    }

    pub(super) fn blanked(&mut self, enabled: bool) {
        self.blank = enabled;
    }

    pub(super) fn is_blank(&self) -> bool {
        self.blank
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_time_to_full_in_a_straight_line_when_the_gauge_has_none() {
        // Values KDE showed on a Pad 7 at 84 %: 35.37 Wh full, 7.79 W, 43.6 min.
        let charging = Observation {
            percent: Some(84), present: Some(1), online: Some(1), status: b"Charging".to_vec(),
            health: b"Good".to_vec(), power_uw: Some(7_786_130), voltage_uv: Some(4_292_791),
            charge_full_uah: Some(8_240_000), ..Observation::default()
        };
        assert_eq!(charging.clone().snapshot().full_seconds, Some(2616));
        let reported = Observation { full_seconds: Some(600), ..charging.clone() };
        assert_eq!(reported.snapshot().full_seconds, Some(600));
        let unknown = Observation { full_seconds: Some(-1), ..charging.clone() };
        assert_eq!(unknown.snapshot().full_seconds, Some(2616));
        for missing in [
            Observation { percent: Some(100), ..charging.clone() },
            Observation { power_uw: Some(-3_215_111), ..charging.clone() },
            Observation { charge_full_uah: None, ..charging.clone() },
            Observation { voltage_uv: None, ..charging.clone() },
        ] {
            assert_eq!(missing.snapshot().full_seconds, None);
        }
    }

    #[test]
    fn keeps_unknown_source_and_missing_pack_independent_of_valid_reported_power() {
        let sample = Observation {
            percent: Some(85), present: Some(1), online: Some(2), status: b"Charging".to_vec(),
            health: b"Good".to_vec(), voltage_uv: Some(8_000_000), current_ua: Some(-400_000),
            full_seconds: Some(600_000), ..Observation::default()
        }.snapshot();
        assert!(sample.valid && sample.power_estimated && !sample.input_known && !sample.online);
        assert_eq!(sample.power_uw, Some(-3_200_000));
        assert_eq!(sample.full_seconds, None);
        let malformed = Observation { percent: Some(101), present: Some(0), online: Some(0), ..Observation::default() }.snapshot();
        assert!(!malformed.valid && malformed.input_known && !malformed.online);
        assert_eq!(malformed.power_uw, None);
    }

    #[test]
    fn requests_only_confirmed_unplug_shutdown_and_a_continuous_two_second_power_press() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut session = ChargingSession::new();
        assert_eq!(session.poll_timeout_ms(now), 1000);
        let offline = Observation { online: Some(0), ..Observation::default() }.snapshot();
        assert!(!session.poweroff_requested(&offline, now));
        assert!(!session.poweroff_requested(&Snapshot::default(), at(2999)));
        assert!(!session.poweroff_requested(&offline, at(3000)));
        assert!(!session.poweroff_requested(&offline, at(5999)));
        assert!(session.poweroff_requested(&offline, at(6000)));
        session.screen_ready(now);
        assert!(!session.should_blank(at(14_999)));
        assert!(session.should_blank(at(15_000)));
        assert!(!session.should_blank(at(15_001)));
        session.blanked(true);
        assert!(session.key_event(1, KeyEvent::Pressed(Key::Power), at(16_000)));
        assert!(!session.boot_requested(at(17_999)));
        session.key_event(1, KeyEvent::Released(Key::Power), at(16_100));
        assert!(!session.boot_requested(at(18_000)));
        session.blanked(false);
        assert!(!session.should_blank(at(30_999)));
        assert!(session.should_blank(at(31_000)));
        session.blanked(true);
        assert!(!session.key_event(2, KeyEvent::Pressed(Key::VolumeUp), at(32_000)));
        assert_eq!(session.poll_timeout_ms(at(33_750)), 1000);
        session.key_event(1, KeyEvent::EventsDropped, at(33_999));
        assert!(!session.boot_requested(at(34_000)));
        session.key_event(2, KeyEvent::Released(Key::VolumeUp), at(34_000));
        assert!(session.boot_requested(at(34_000)));
        session.key_event(2, KeyEvent::EventsDropped, at(34_000));
        assert!(!session.boot_requested(at(34_500)));
        session.key_event(2, KeyEvent::Pressed(Key::VolumeUp), at(35_000));
        session.key_event(2, KeyEvent::Released(Key::VolumeUp), at(36_999));
        assert!(!session.boot_requested(at(37_000)));
        session.key_event(1, KeyEvent::Pressed(Key::Power), at(38_000));
        assert_eq!(session.poll_timeout_ms(at(39_750)), 250);
        assert_eq!(session.poll_timeout_ms(at(39_999) + Duration::from_micros(500)), 1);
        assert!(session.boot_requested(at(40_000)));
    }
}
