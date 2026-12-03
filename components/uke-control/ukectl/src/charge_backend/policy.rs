// SPDX-License-Identifier: MIT

use super::records::{digest, Context, State};
use super::{Result, Stamp};

pub(super) const LEASE_RANGE: std::ops::RangeInclusive<u64> = 15_000_000_000..=30_000_000_000;

#[derive(Clone, Copy, Default)]
pub(super) struct ThermalRange {
    pub(super) minimum_mc: i32,
    pub(super) maximum_mc: i32,
}

#[derive(Clone)]
pub(super) struct Band {
    pub(super) minimum_decic: i32,
    pub(super) maximum_decic: i32,
    pub(super) maximum_ua: u32,
    pub(super) maximum_uv: u32,
}

#[derive(Clone)]
pub(super) struct Profile {
    pub(super) qualified: bool,
    pub(super) may_enable: bool,
    pub(super) standard_clients: bool,
    pub(super) current_control: bool,
    pub(super) ack_bytes: u32,
    pub(super) usb_type: u32,
    pub(super) cap_resume_percent: u32,
    pub(super) temperature_min: i32,
    pub(super) temperature_max: i32,
    pub(super) voltage_min_uv: u32,
    pub(super) voltage_max_uv: u32,
    pub(super) current_abs_max_ua: u32,
    pub(super) minimum_ua: u32,
    pub(super) maximum_ua: u32,
    pub(super) slow_ua: u32,
    pub(super) restore_ua: u32,
    pub(super) source_budget_ua: u32,
    pub(super) increase_step_ua: u32,
    pub(super) expires_ns: u64,
    pub(super) reviewed_ns: u64,
    pub(super) lease_ns: u64,
    pub(super) increase_dwell_ns: u64,
    pub(super) measurement_max_age_ns: u64,
    pub(super) bands: Vec<Band>,
    pub(super) external_thermal: [ThermalRange; 3],
    pub(super) evidence: String,
    pub(super) reason: &'static str,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            qualified: false, may_enable: false, standard_clients: false, current_control: false,
            ack_bytes: 0, usb_type: 0, cap_resume_percent: 0, temperature_min: 0, temperature_max: 0,
            voltage_min_uv: 0, voltage_max_uv: 0, current_abs_max_ua: 0, minimum_ua: 0,
            maximum_ua: 0, slow_ua: 0, restore_ua: 0, source_budget_ua: 0, increase_step_ua: 0,
            expires_ns: 0, reviewed_ns: 0, lease_ns: 0, increase_dwell_ns: 0,
            measurement_max_age_ns: 0, bands: Vec::new(), external_thermal: [ThermalRange::default(); 3],
            evidence: String::new(), reason: "control_unqualified",
        }
    }
}

#[derive(Debug)]
pub(super) struct Admission {
    pub(super) profile_qualified: bool,
    pub(super) threshold_ready: bool,
    pub(super) automatic_ready: bool,
    pub(super) standard_client_ready: bool,
    pub(super) reason: &'static str,
}

impl Admission {
    fn refused(profile_qualified: bool, reason: &'static str) -> Self {
        Self { profile_qualified, threshold_ready: false, automatic_ready: false,
            standard_client_ready: false, reason }
    }
}

pub(super) fn inspect_admission(context: &Context, profile: &Profile) -> Admission {
    let state = &context.state;
    if !state.protection_compiled {
        return Admission::refused(false, "control_protection_backend_unavailable");
    }
    let now = context.boottime_ns;
    if !context.provider_verified || !state.compiled || state.stamp.instance == 0 || now == 0 {
        return Admission::refused(false, "control_provider_unqualified");
    }
    if !profile.qualified || !digest(&profile.evidence) {
        return Admission::refused(false, profile.reason);
    }
    if profile.expires_ns <= now || profile.reviewed_ns == 0 || profile.reviewed_ns > now
        || profile.reviewed_ns <= state.invalidation_ns || !LEASE_RANGE.contains(&profile.lease_ns)
    {
        return Admission::refused(false, "control_profile_expired_or_invalidated");
    }
    if state.live {
        if state.evidence != profile.evidence || !state.standard_clients {
            return Admission::refused(true, "control_live_lease_not_borrowable");
        }
        if profile.current_control && !(state.current_compiled && state.current_admitted) {
            return Admission::refused(true, "control_current_not_admitted");
        }
    } else if state.expires_ns > now {
        return Admission::refused(true, "control_unexpired_inactive_lease");
    }
    if profile.current_control && !state.current_compiled {
        return Admission::refused(true, "control_current_not_compiled");
    }
    Admission {
        profile_qualified: true, threshold_ready: true, automatic_ready: profile.current_control,
        standard_client_ready: profile.standard_clients, reason: "control_admission_preflight_passed",
    }
}

fn fresh(now: u64, at: u64, maximum_age: u64) -> bool {
    at != 0 && now.checked_sub(at).is_some_and(|age| age <= maximum_age)
}

pub(super) fn current_ceiling(profile: &Profile, state: &State, now: u64) -> Result<u32> {
    if !(profile.qualified && profile.current_control && state.live && state.current_verified
        && state.current_admitted && state.measurement_valid)
        || state.evidence != profile.evidence || state.current_ua < profile.minimum_ua || now == 0
        || now >= profile.expires_ns || now >= state.expires_ns
        || !fresh(now, state.measurement_ns, profile.measurement_max_age_ns)
        || !fresh(now, state.current_verified_ns, profile.measurement_max_age_ns) || state.error != 0
    {
        return Err("control_current_observations_unqualified");
    }
    if !(profile.voltage_min_uv..=profile.voltage_max_uv).contains(&state.voltage_uv)
        || state.measured_current_ua.unsigned_abs() > profile.current_abs_max_ua
    {
        return Err("control_current_measurement_outside_limits");
    }
    let band = profile.bands.iter().find(|band| {
        (band.minimum_decic..band.maximum_decic).contains(&state.temperature_decic)
    }).ok_or("control_current_temperature_outside_bands")?;
    let ceiling = band.maximum_ua.min(profile.maximum_ua).min(profile.source_budget_ua);
    if state.voltage_uv > band.maximum_uv || ceiling == 0 || ceiling < profile.minimum_ua {
        return Err("control_current_band_inhibits_changes");
    }
    Ok(ceiling)
}

#[derive(Default)]
pub(super) struct Automatic {
    previous_ns: u64,
    stable_since: u64,
    stamp: Stamp,
    evidence: String,
    ceiling: u32,
    baseline: u32,
}

impl Automatic {
    pub(super) fn propose(&mut self, profile: &Profile, state: &State, now: u64) -> Result<u32> {
        let ceiling = current_ceiling(profile, state, now).inspect_err(|_| *self = Self::default())?;
        if self.previous_ns == 0 || now <= self.previous_ns || now - self.previous_ns > profile.lease_ns
            || self.stamp != state.stamp || self.evidence != profile.evidence || ceiling != self.ceiling
            || state.current_ua != self.baseline || state.measured_current_ua < 0
        {
            self.stable_since = now;
        }
        self.stamp = state.stamp;
        self.evidence.clone_from(&profile.evidence);
        self.previous_ns = now;
        self.ceiling = ceiling;
        self.baseline = state.current_ua;
        if ceiling < state.current_ua {
            return Ok(ceiling);
        }
        if state.measured_current_ua < 0 || now - self.stable_since < profile.increase_dwell_ns {
            return Ok(state.current_ua);
        }
        self.stable_since = now;
        Ok((u64::from(state.current_ua) + u64::from(profile.increase_step_ua)).min(u64::from(ceiling)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SECOND: u64 = 1_000_000_000;

    fn fixture() -> (Context, Profile) {
        let evidence = "a".repeat(64);
        let context = Context {
            provider_verified: true, boottime_ns: 10 * SECOND,
            state: State {
                protection_compiled: true, compiled: true, current_compiled: true,
                stamp: Stamp { instance: 1, ..Stamp::default() }, ..State::default()
            },
            ..Context::default()
        };
        let profile = Profile {
            qualified: true, standard_clients: true, current_control: true, voltage_min_uv: 3_000_000,
            voltage_max_uv: 4_400_000, current_abs_max_ua: 2_000_000, minimum_ua: 200_000, maximum_ua: 1_500_000,
            source_budget_ua: 1_000_000, increase_step_ua: 100_000, expires_ns: 100 * SECOND, reviewed_ns: SECOND,
            lease_ns: 30 * SECOND, increase_dwell_ns: 3 * SECOND, measurement_max_age_ns: 10 * SECOND,
            bands: vec![Band { minimum_decic: 100, maximum_decic: 400, maximum_ua: 1_200_000, maximum_uv: 4_300_000 }],
            evidence, ..Profile::default()
        };
        (context, profile)
    }

    #[test]
    fn preflight_refuses_invalidated_reviews_and_foreign_or_inactive_lease_ownership() {
        let (mut context, profile) = fixture();
        let ready = inspect_admission(&context, &profile);
        assert!(ready.profile_qualified && ready.threshold_ready && ready.automatic_ready && ready.standard_client_ready);
        context.state.expires_ns = context.boottime_ns + SECOND;
        assert_eq!(inspect_admission(&context, &profile).reason, "control_unexpired_inactive_lease");
        context.state.live = true;
        assert_eq!(inspect_admission(&context, &profile).reason, "control_live_lease_not_borrowable");
        context.state.evidence.clone_from(&profile.evidence);
        context.state.standard_clients = true;
        assert_eq!(inspect_admission(&context, &profile).reason, "control_current_not_admitted");
        context.state.invalidation_ns = SECOND;
        assert_eq!(inspect_admission(&context, &profile).reason, "control_profile_expired_or_invalidated");
    }

    #[test]
    fn current_updates_require_fresh_evidence_and_increase_only_after_stable_dwell() {
        let (context, mut profile) = fixture();
        let mut state = State {
            live: true, expires_ns: 99 * SECOND, current_ua: 500_000, current_admitted: true,
            current_verified: true, measurement_valid: true, current_verified_ns: 10 * SECOND, measurement_ns: 10 * SECOND,
            measured_current_ua: 300_000, voltage_uv: 4_000_000, temperature_decic: 250, evidence: profile.evidence.clone(),
            ..context.state
        };
        assert_eq!(current_ceiling(&profile, &state, 10 * SECOND), Ok(1_000_000));
        let mut automatic = Automatic::default();
        assert_eq!(automatic.propose(&profile, &state, 10 * SECOND), Ok(500_000));
        assert_eq!(automatic.propose(&profile, &state, 12 * SECOND), Ok(500_000));
        assert_eq!(automatic.propose(&profile, &state, 13 * SECOND), Ok(600_000));
        state.measured_current_ua = -100_000;
        assert_eq!(automatic.propose(&profile, &state, 18 * SECOND), Ok(500_000));
        profile.source_budget_ua = 300_000;
        assert_eq!(automatic.propose(&profile, &state, 19 * SECOND), Ok(300_000));
        assert_eq!(automatic.propose(&profile, &state, 21 * SECOND), Err("control_current_observations_unqualified"));
        state.measurement_ns = 22 * SECOND;
        state.current_verified_ns = 22 * SECOND;
        state.temperature_decic = 400;
        assert_eq!(automatic.propose(&profile, &state, 22 * SECOND), Err("control_current_temperature_outside_bands"));
    }
}
