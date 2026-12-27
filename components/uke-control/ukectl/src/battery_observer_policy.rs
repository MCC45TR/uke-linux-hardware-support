// SPDX-License-Identifier: MIT

use std::time::{Duration, Instant};

pub(crate) struct Demand {
    last_activity: Instant,
    last_collection: Option<Instant>,
    requested: bool,
}

impl Demand {
    pub(crate) fn new(now: Instant) -> Self {
        Self { last_activity: now, last_collection: None, requested: false }
    }

    pub(crate) fn activity(&mut self, now: Instant) {
        self.last_activity = now;
    }

    pub(crate) fn request(&mut self, now: Instant) {
        self.activity(now);
        self.requested = true;
    }

    pub(crate) fn collect(&mut self, now: Instant, collecting: bool) -> bool {
        let requested = std::mem::take(&mut self.requested);
        let expired = self.last_collection.is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(30));
        requested && !collecting && expired
    }

    pub(crate) fn collected(&mut self, now: Instant) {
        self.last_collection = Some(now);
    }

    pub(crate) fn idle(&self, now: Instant, collecting: bool) -> bool {
        !collecting && self.remaining(now).is_zero()
    }

    pub(crate) fn remaining(&self, now: Instant) -> Duration {
        Duration::from_secs(60).saturating_sub(now.saturating_duration_since(self.last_activity))
    }
}

pub(crate) fn pack_supplier_hint(manufacturer: &[u8], model: &[u8]) -> &'static str {
    let mut nvt = false;
    let mut sunwoda = false;
    for value in [manufacturer, model] {
        if value.len() > 128 || !value.iter().all(|byte| (b' '..=b'~').contains(byte)) {
            return "unknown";
        }
        for token in value.split(|byte| !byte.is_ascii_alphanumeric()) {
            nvt |= token.eq_ignore_ascii_case(b"NVT");
            sunwoda |= token.eq_ignore_ascii_case(b"SUNWODA");
        }
    }
    match (nvt, sunwoda) {
        (true, true) => "conflicting",
        (true, false) => "nvt",
        (false, true) => "sunwoda",
        (false, false) => "unknown",
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) struct FixedSource {
    pub(crate) voltage_uv: u32,
    pub(crate) current_ua: u32,
    pub(crate) pps: bool,
    pub(crate) epr: bool,
}

#[cfg(test)]
pub(crate) struct SourceLimits<'a> {
    pub(crate) qualified: bool,
    pub(crate) firmware_owner_verified: bool,
    pub(crate) sink: bool,
    pub(crate) cable_verified: bool,
    pub(crate) generation: u64,
    pub(crate) cable_ua: u32,
    pub(crate) board_ua: u32,
    pub(crate) path_ua: u32,
    pub(crate) profile_ua: u32,
    pub(crate) thermal_ua: u32,
    pub(crate) power_uw: u64,
    pub(crate) allowed_vbus_uv: &'a [u32],
}

#[cfg(test)]
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct FixedChoice {
    pub(crate) voltage_uv: u32,
    pub(crate) current_ua: u32,
    pub(crate) generation: u64,
}

// The advisory result carries the qualified generation for its caller.
#[cfg(test)]
pub(crate) fn fixed_choice(sources: &[FixedSource], limits: &SourceLimits<'_>, generation: u64) -> Option<FixedChoice> {
    if !(limits.qualified && limits.firmware_owner_verified && limits.sink && limits.cable_verified)
        || generation != limits.generation || limits.power_uw == 0
    {
        return None;
    }
    let power_numerator = limits.power_uw.checked_mul(1_000_000)?;
    let current_cap = [limits.cable_ua, limits.board_ua, limits.path_ua, limits.profile_ua, limits.thermal_ua]
        .into_iter().min().unwrap();
    let mut best_power = 0;
    let mut choice = None;
    for source in sources {
        let voltage = source.voltage_uv;
        if voltage == 0 || source.pps || source.epr || !limits.allowed_vbus_uv.contains(&voltage) {
            continue;
        }
        let current_cap = u64::from(current_cap.min(source.current_ua));
        let current = current_cap.min(power_numerator / u64::from(voltage));
        let power = u64::from(voltage) * current / 1_000_000;
        if power > best_power {
            best_power = power;
            // The current cannot exceed the limits expressed as u32.
            choice = Some(FixedChoice { voltage_uv: voltage, current_ua: current as u32, generation });
        }
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_remains_requested_coalesced_and_idle() {
        let now = Instant::now();
        let mut demand = Demand::new(now);
        assert!(!demand.collect(now, false));
        demand.request(now);
        assert!(demand.collect(now, false));
        demand.collected(now);
        let second_29 = now + Duration::from_secs(29);
        demand.request(second_29);
        assert!(!demand.collect(second_29, false));
        let second_30 = now + Duration::from_secs(30);
        assert!(!demand.collect(second_30, false));
        demand.request(second_30);
        assert!(!demand.collect(second_30, true));
        demand.request(second_30);
        assert!(demand.collect(second_30, false));
        let second_90 = now + Duration::from_secs(90);
        assert!(!demand.idle(second_90 - Duration::from_nanos(1), false));
        assert!(!demand.idle(second_90, true));
        assert!(demand.idle(second_90, false));
    }

    #[test]
    fn pack_hints_require_bounded_exact_ascii_tokens() {
        assert_eq!(pack_supplier_hint(b"brand (nVt)", b"pack"), "nvt");
        assert_eq!(pack_supplier_hint(b"brand", b"pack-SUNWODA"), "sunwoda");
        assert_eq!(pack_supplier_hint(b"NVT", b"sunwoda"), "conflicting");
        assert_eq!(pack_supplier_hint(b"XNVT123", b"sunwoda2"), "unknown");
        assert_eq!(pack_supplier_hint(b"NVT", b"bad\0"), "unknown");
        assert_eq!(pack_supplier_hint(&[b'A'; 129], b"sunwoda"), "unknown");
    }

    #[test]
    fn fixed_source_choices_remain_bounded_by_every_qualified_input() {
        let source = FixedSource { voltage_uv: 5_000_000, current_ua: 3_000_000, pps: false, epr: false };
        let sources = [
            FixedSource { voltage_uv: 9_000_000, pps: true, ..source },
            FixedSource { voltage_uv: 9_000_000, epr: true, ..source },
            FixedSource { voltage_uv: 12_000_000, ..source },
            source,
        ];
        let mut limits = SourceLimits {
            qualified: true, firmware_owner_verified: true, sink: true, cable_verified: true,
            generation: 7, cable_ua: 3_000_000, board_ua: 2_600_000, path_ua: 2_500_000,
            profile_ua: 2_400_000, thermal_ua: 2_300_000, power_uw: 10_000_000,
            allowed_vbus_uv: &[5_000_000, 9_000_000],
        };
        assert_eq!(fixed_choice(&sources, &limits, 7), Some(FixedChoice {
            voltage_uv: 5_000_000, current_ua: 2_000_000, generation: 7,
        }));
        assert_eq!(fixed_choice(&sources, &limits, 8), None);
        limits.thermal_ua = 0;
        assert_eq!(fixed_choice(&sources, &limits, 7), None);
        limits.thermal_ua = 2_300_000;
        limits.firmware_owner_verified = false;
        assert_eq!(fixed_choice(&sources, &limits, 7), None);
        limits.firmware_owner_verified = true;
        limits.power_uw = u64::MAX;
        assert_eq!(fixed_choice(&sources, &limits, 7), None);
    }
}
