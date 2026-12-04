// SPDX-License-Identifier: MIT

use std::fmt::Write;

use super::policy::{Profile, LEASE_RANGE};
use super::records::{digest, preconfigured_cap_context_matches, Context, State};
pub(super) type IoResult<T> = Result<T, String>;

pub(super) trait Io {
    fn state(&mut self) -> IoResult<State>;
    fn write(&mut self, attribute: &'static str, value: &str) -> IoResult<()>;
}

pub(super) fn apply_preconfigured_cap(io: &mut impl Io, context: &Context, online_reduction: bool) -> IoResult<()> {
    if !preconfigured_cap_context_matches(context, context) {
        return Err("preconfigured_cap_context_not_ready".into());
    }
    let attribute = if online_reduction { "uke_charge_apply_existing_cap_online" } else { "uke_charge_apply_existing_cap" };
    io.write(attribute, "1\n")
}

fn same_binding(first: &State, second: &State) -> bool {
    first.compiled && second.compiled && first.stamp.instance != 0 && first.stamp.instance == second.stamp.instance
        && first.stamp.firmware == second.stamp.firmware && first.stamp.source == second.stamp.source
}

pub(super) struct Session<'a, Backend: Io> {
    io: &'a mut Backend,
    profile: Profile,
    binding: State,
    owns_lease: bool,
    write_attempted: bool,
}

impl<'a, Backend: Io> Session<'a, Backend> {
    pub(super) fn new(io: &'a mut Backend, profile: Profile, binding: State) -> Self {
        Self { io, profile, binding, owns_lease: false, write_attempted: false }
    }

    fn admitted(&self, state: &State) -> bool {
        same_binding(state, &self.binding) && state.live && state.evidence == self.profile.evidence
    }

    pub(super) fn admit(&mut self, now: u64) -> IoResult<()> {
        let profile = &self.profile;
        if !profile.qualified || !digest(&profile.evidence) || now == 0 || profile.expires_ns <= now
            || !LEASE_RANGE.contains(&profile.lease_ns)
        {
            return Err("control_profile_unqualified_or_expired".into());
        }
        if profile.external_thermal.iter().any(|range| range.minimum_mc >= range.maximum_mc) {
            return Err("control_external_thermal_limits_invalid".into());
        }
        let state = self.io.state()?;
        if !state.protection_compiled {
            return Err("control_protection_backend_unavailable".into());
        }
        if !same_binding(&state, &self.binding) {
            return Err("control_identity_changed".into());
        }
        if profile.reviewed_ns == 0 || profile.reviewed_ns <= state.invalidation_ns {
            return Err("control_review_invalidated_by_lifecycle".into());
        }
        if state.live {
            if state.evidence != profile.evidence || (!self.owns_lease && !state.standard_clients) {
                return Err("control_lease_other_owner".into());
            }
            if !self.owns_lease {
                if profile.current_control && !(state.current_compiled && state.current_admitted) {
                    return Err("control_current_not_admitted".into());
                }
                return Ok(());
            }
        }
        let expires = now + profile.lease_ns.min(profile.expires_ns - now);
        let stamp = state.stamp;
        let mut lease = format!("2 {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            stamp.instance, stamp.generation, stamp.firmware, stamp.source, expires,
            profile.ack_bytes, profile.usb_type, u8::from(profile.may_enable), u8::from(profile.standard_clients),
            profile.temperature_min, profile.temperature_max, profile.voltage_min_uv, profile.voltage_max_uv,
            profile.current_abs_max_ua, profile.cap_resume_percent, profile.evidence, profile.reviewed_ns);
        for range in profile.external_thermal {
            write!(lease, " {} {}", range.minimum_mc, range.maximum_mc).unwrap();
        }
        lease.push('\n');
        self.owns_lease = true;
        self.io.write("uke_charge_lease", &lease)?;
        let next = self.io.state()?;
        if !self.admitted(&next) {
            return Err("control_admission_not_observed".into());
        }
        if profile.current_control && !next.current_admitted {
            if !next.current_compiled {
                return Err("control_current_not_compiled".into());
            }
            let mut table = format!("1 {} {} {} {} {}", profile.evidence, profile.minimum_ua,
                profile.maximum_ua, profile.source_budget_ua, profile.bands.len());
            for band in &profile.bands {
                write!(table, " {} {} {} {}", band.minimum_decic, band.maximum_decic, band.maximum_ua, band.maximum_uv).unwrap();
            }
            table.push('\n');
            self.io.write("uke_charge_current_profile", &table)?;
            let admitted = self.io.state()?;
            if !self.admitted(&admitted) || !admitted.current_admitted {
                return Err("control_current_admission_not_observed".into());
            }
        }
        Ok(())
    }

    fn threshold_readback(&self, state: &State, now: u64) -> bool {
        self.admitted(state) && state.verified && state.error == 0 && (now..state.expires_ns).contains(&state.verified_ns)
    }

    fn current_readback(&self, state: &State, now: u64) -> bool {
        state.current_verified && (now..state.expires_ns).contains(&state.current_verified_ns)
    }

    pub(super) fn refresh(&mut self, now: u64) -> IoResult<State> {
        self.admit(now)?;
        self.io.write("uke_charge_refresh", "1\n")?;
        let state = self.io.state()?;
        if !self.threshold_readback(&state, now) {
            return Err("control_readback_not_verified".into());
        }
        if self.profile.current_control && !self.current_readback(&state, now) {
            return Err("control_current_readback_not_verified".into());
        }
        Ok(state)
    }

    pub(super) fn current(&mut self, value: u32, now: u64) -> IoResult<State> {
        if !self.profile.current_control || !(self.profile.minimum_ua..=self.profile.maximum_ua).contains(&value) {
            return Err("control_current_value_unqualified".into());
        }
        self.admit(now)?;
        self.write_attempted = true;
        self.io.write("uke_charge_current_ua", &format!("{value}\n"))?;
        let state = self.io.state()?;
        if !self.admitted(&state) || !self.current_readback(&state, now) || state.error != 0 || state.current_ua != value {
            return Err("control_current_readback_mismatch".into());
        }
        Ok(state)
    }

    pub(super) fn thresholds(&mut self, start: u32, end: u32, now: u64) -> IoResult<State> {
        let disable = start == 0 && end == 100;
        if !disable && !crate::charge_thresholds::valid_enabled_thresholds(start, end) {
            return Err("control_threshold_pair_invalid".into());
        }
        self.admit(now)?;
        self.write_attempted = true;
        self.io.write("uke_charge_thresholds", &format!("{start} {end}\n"))?;
        let state = self.io.state()?;
        let matches = if disable { !state.enabled } else { state.enabled && state.start == start && state.end == end };
        if !self.threshold_readback(&state, now) || !matches {
            return Err("control_threshold_readback_mismatch".into());
        }
        Ok(state)
    }

    pub(super) fn enable_moisture(&mut self, now: u64) -> IoResult<()> {
        self.admit(now)?;
        self.write_attempted = true;
        self.io.write("uke_charge_moisture_enable", "1\n")
    }

    pub(super) fn wet_guard(&mut self, now: u64) -> IoResult<()> {
        self.admit(now)?;
        self.write_attempted = true;
        self.io.write("uke_charge_wet_guard", "1\n")
    }

    pub(super) fn protect(&mut self, initialize_disconnected: bool, now: impl Fn() -> IoResult<u64>) -> IoResult<()> {
        // The kernel rechecks source state inside its enable-only operation.
        // A failed initialization still needs the existing input guard.
        let initialization = if initialize_disconnected {
            now().and_then(|time| self.enable_moisture(time))
        } else {
            Ok(())
        };
        now().and_then(|time| self.wet_guard(time))?;
        initialization
    }

    pub(super) fn backend(&mut self) -> &mut Backend { self.io }

    pub(super) fn write_attempted(&self) -> bool { self.write_attempted }

    pub(super) fn revoke(&mut self) -> IoResult<bool> {
        if !self.owns_lease { return Ok(false); }
        self.io.write("uke_charge_lease", "revoke\n")?;
        self.owns_lease = false;
        Ok(true)
    }
}

impl<Backend: Io> Drop for Session<'_, Backend> {
    fn drop(&mut self) { let _ = self.revoke(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charge_backend::policy::ThermalRange;
    use crate::charge_backend::Stamp;
    use std::collections::VecDeque;

    const SECOND: u64 = 1_000_000_000;

    #[derive(Default)]
    struct Mock {
        reads: VecDeque<State>,
        writes: Vec<(&'static str, String)>,
        refuse_lease: bool,
        refused_attribute: Option<&'static str>,
    }

    impl Io for Mock {
        fn state(&mut self) -> IoResult<State> {
            self.reads.pop_front().ok_or_else(|| "fixture state unavailable".into())
        }

        fn write(&mut self, attribute: &'static str, value: &str) -> IoResult<()> {
            self.writes.push((attribute, value.to_owned()));
            if self.refuse_lease && attribute == "uke_charge_lease" && value != "revoke\n" {
                return Err("fixture lease write failed".into());
            }
            if Some(attribute) == self.refused_attribute {
                return Err("fixture protection write failed".into());
            }
            Ok(())
        }
    }

    fn fixture() -> (State, Profile) {
        let state = State {
            protection_compiled: true, compiled: true, current_compiled: true,
            stamp: Stamp { instance: 9, generation: 4, firmware: 8, source: 7 }, ..State::default()
        };
        let profile = Profile {
            qualified: true, may_enable: true, ack_bytes: 12, usb_type: 1,
            temperature_min: 100, temperature_max: 400, voltage_min_uv: 3_000_000, voltage_max_uv: 4_400_000,
            current_abs_max_ua: 3_000_000, cap_resume_percent: 80, lease_ns: 15 * SECOND,
            reviewed_ns: SECOND, expires_ns: 100 * SECOND, evidence: "a".repeat(64),
            external_thermal: [ThermalRange { minimum_mc: -1000, maximum_mc: 50_000 }; 3],
            ..Profile::default()
        };
        (state, profile)
    }

    #[test]
    fn verifies_threshold_readback_and_revokes_only_the_lease_it_requested() {
        let (before, profile) = fixture();
        let now = 3 * SECOND;
        let active = State {
            live: true, evidence: profile.evidence.clone(), expires_ns: now + profile.lease_ns,
            stamp: Stamp { generation: 5, ..before.stamp }, ..before.clone()
        };
        let verified = State {
            verified: true, verified_ns: now, enabled: true, start: 70, end: 80, ..active.clone()
        };
        let mut io = Mock { reads: VecDeque::from([before.clone(), active, verified]), ..Mock::default() };
        {
            let mut session = Session::new(&mut io, profile.clone(), before);
            assert_eq!(session.thresholds(49, 80, now).err().as_deref(), Some("control_threshold_pair_invalid"));
            assert!(!session.write_attempted());
            assert_eq!(session.thresholds(70, 80, now).unwrap().end, 80);
            assert!(session.write_attempted());
        }
        assert_eq!(io.writes, [
            ("uke_charge_lease", format!(
                "2 9 4 8 7 18000000000 12 1 1 0 100 400 3000000 4400000 3000000 80 {} 1000000000 -1000 50000 -1000 50000 -1000 50000\n",
                profile.evidence
            )),
            ("uke_charge_thresholds", "70 80\n".into()),
            ("uke_charge_lease", "revoke\n".into()),
        ]);
    }

    #[test]
    fn borrows_only_matching_standard_lease_and_never_revokes_someone_elses_lease() {
        let (before, mut profile) = fixture();
        let now = 3 * SECOND;
        profile.current_control = true;
        profile.minimum_ua = 200_000;
        profile.maximum_ua = 800_000;
        let active = State {
            live: true, standard_clients: true, current_admitted: true, expires_ns: now + profile.lease_ns,
            evidence: profile.evidence.clone(), ..before.clone()
        };
        let verified = State { current_verified: true, current_verified_ns: now, current_ua: 600_000, ..active.clone() };
        let mut io = Mock { reads: VecDeque::from([active.clone(), verified]), ..Mock::default() };
        {
            let mut session = Session::new(&mut io, profile.clone(), before.clone());
            assert_eq!(session.current(600_000, now).unwrap().current_ua, 600_000);
            assert_eq!(session.revoke(), Ok(false));
        }
        assert_eq!(io.writes, [("uke_charge_current_ua", "600000\n".into())]);
        let foreign = State { evidence: "b".repeat(64), ..active };
        let mut io = Mock { reads: VecDeque::from([foreign]), ..Mock::default() };
        {
            let mut session = Session::new(&mut io, profile, before);
            assert_eq!(session.wet_guard(now), Err("control_lease_other_owner".into()));
        }
        assert!(io.writes.is_empty());
    }

    #[test]
    fn attempts_revocation_after_a_failed_lease_write_and_keeps_existing_cap_fixed() {
        let (before, profile) = fixture();
        let now = 3 * SECOND;
        let mut io = Mock { reads: VecDeque::from([before.clone()]), refuse_lease: true, ..Mock::default() };
        {
            let mut session = Session::new(&mut io, profile, before.clone());
            assert_eq!(session.enable_moisture(now), Err("fixture lease write failed".into()));
        }
        assert_eq!(io.writes.len(), 2);
        assert_eq!(io.writes[1], ("uke_charge_lease", "revoke\n".into()));
        let mut context = Context {
            provider_verified: true, kernel_release: "fixture".into(), boot_id: "boot".into(),
            boottime_ns: now, state: State { enabled: true, start: 70, end: 80, ..before },
        };
        let mut io = Mock::default();
        assert_eq!(apply_preconfigured_cap(&mut io, &context, true), Ok(()));
        context.state.end = 81;
        assert_eq!(apply_preconfigured_cap(&mut io, &context, true), Err("preconfigured_cap_context_not_ready".into()));
        assert_eq!(io.writes, [("uke_charge_apply_existing_cap_online", "1\n".into())]);
    }

    #[test]
    fn initializes_disconnected_detection_and_guards_input_even_after_enable_failure() {
        let (before, profile) = fixture();
        let active = State {
            live: true, standard_clients: true, evidence: profile.evidence.clone(), ..before.clone()
        };
        for (initialize, failure, expected) in [
            (true, None, vec!["uke_charge_moisture_enable", "uke_charge_wet_guard"]),
            (true, Some("uke_charge_moisture_enable"), vec!["uke_charge_moisture_enable", "uke_charge_wet_guard"]),
            (false, None, vec!["uke_charge_wet_guard"]),
            (false, Some("uke_charge_wet_guard"), vec!["uke_charge_wet_guard"]),
        ] {
            let mut io = Mock {
                reads: VecDeque::from([active.clone(), active.clone()]),
                refused_attribute: failure,
                ..Mock::default()
            };
            {
                let mut session = Session::new(&mut io, profile.clone(), before.clone());
                let result = session.protect(initialize, || Ok(3 * SECOND));
                assert_eq!(result.is_err(), failure.is_some());
                assert_eq!(session.revoke(), Ok(false));
            }
            assert_eq!(io.writes.iter().map(|write| write.0).collect::<Vec<_>>(), expected);
        }
    }
}
