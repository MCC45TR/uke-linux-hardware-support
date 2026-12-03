// SPDX-License-Identifier: MIT

use std::collections::VecDeque;

use super::{finite, positive, Observation, Qualification};

const NS_PER_SECOND: u64 = 1_000_000_000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Estimate {
    pub(crate) seconds: Option<f64>,
    pub(crate) reason: &'static str,
    pub(crate) confidence: &'static str,
}

impl Default for Estimate {
    fn default() -> Self { Self::unknown("no_qualified_measurement") }
}

impl Estimate {
    fn unknown(reason: &'static str) -> Self {
        Self { seconds: None, reason, confidence: "unknown" }
    }

    fn duration(seconds: f64, method: &'static str) -> Self {
        if !seconds.is_finite() || seconds < 0.0 || seconds >= i64::MAX as f64 {
            return Self::unknown("estimate_out_of_range");
        }
        Self { seconds: Some(seconds), reason: method, confidence: "low" }
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    charge_uas: f64,
    seconds: f64,
}

pub(crate) struct Forecast {
    window: VecDeque<Observation>,
    charge_curve: [Band; 100],
    qualification: Option<Qualification>,
}

impl Default for Forecast {
    fn default() -> Self {
        Self { window: VecDeque::new(), charge_curve: [Band::default(); 100], qualification: None }
    }
}

impl Forecast {
    pub(crate) fn reset(&mut self) {
        self.window.clear();
        self.charge_curve.fill(Band::default());
        self.qualification = None;
    }

    pub(crate) fn observe(&mut self, sample: &Observation, qualification: &Qualification) {
        let Some(current) = finite(sample.current_ua)
            .filter(|_| sample.valid && qualification.current && !sample.fault && !sample.hold)
        else {
            self.reset();
            return;
        };
        if self.qualification.as_ref().is_some_and(|old| old != qualification)
            || self.window.back().is_some_and(|last| !continuous(last, sample, current))
        {
            self.reset();
        }
        if let Some(last) = self.window.back().filter(|_| current > 0.0 && !sample.conditions.is_empty()) {
            record_charge(&mut self.charge_curve, last, sample, current);
        }
        self.qualification = Some(qualification.clone());
        self.window.push_back(sample.clone());
        if self.window.len() > 12 {
            self.window.pop_front();
        }
    }

    fn current(&self, sample: &Observation, qualification: &Qualification) -> bool {
        let Some(last) = self.window.back() else { return false; };
        self.qualification.as_ref() == Some(qualification)
            && sample.boottime_ns == last.boottime_ns
            && sample.monotonic_ns == last.monotonic_ns
            && sample.battery_id == last.battery_id
            && sample.boot_id == last.boot_id
            && sample.epoch == last.epoch
            && sample.current_ua == last.current_ua
            && sample.voltage_uv == last.voltage_uv
            && sample.soc == last.soc
            && sample.energy_uwh == last.energy_uwh
            && sample.learned_full_uah == last.learned_full_uah
            && sample.design_full_uah == last.design_full_uah
            && sample.conditions == last.conditions
    }

    fn convergence(&self) -> Option<u64> {
        if self.window.len() < 3 { return None; }
        let elapsed = self.window.back()?.boottime_ns - self.window.front()?.boottime_ns;
        (elapsed >= 30 * NS_PER_SECOND).then_some(elapsed)
    }

    pub(crate) fn empty(&self, sample: &Observation, qualification: &Qualification) -> Estimate {
        let unqualified = Estimate::unknown("no_qualified_measurement");
        let reserve = finite(qualification.reserve_uwh).filter(|value| *value >= 0.0);
        let Some((energy, reserve)) = positive(sample.energy_uwh).zip(reserve) else {
            return unqualified;
        };
        if !(sample.valid && qualification.current && qualification.voltage && qualification.energy) {
            return unqualified;
        }
        if sample.fault || sample.hold || !self.current(sample, qualification) {
            return Estimate::unknown("observation_not_current");
        }
        let Some(elapsed) = self.convergence() else {
            return Estimate::unknown("converging");
        };
        let mut energy_uws = 0.0;
        let mut previous_power = 0.0;
        let mut previous_time = self.window[0].boottime_ns;
        for observation in &self.window {
            let current = finite(observation.current_ua).filter(|value| *value < 0.0);
            let Some((voltage, current)) = positive(observation.voltage_uv).zip(current) else {
                return Estimate::unknown("not_net_discharging");
            };
            let power = -voltage * current / 1_000_000.0;
            let duration = seconds(observation.boottime_ns - previous_time);
            energy_uws += (previous_power + power) / 2.0 * duration;
            previous_power = power;
            previous_time = observation.boottime_ns;
        }
        let power = energy_uws / seconds(elapsed);
        if !power.is_finite() || power <= 0.0 {
            return Estimate::unknown("rate_unavailable");
        }
        Estimate::duration(3600.0 * (energy - reserve).max(0.0) / power, "net_battery_power_with_reserve")
    }

    pub(crate) fn target(&self, sample: &Observation, qualification: &Qualification, target_soc: f64) -> Estimate {
        let unqualified = Estimate::unknown("no_qualified_measurement");
        let soc = sample.soc.filter(|soc| (0.0..=100.0).contains(soc));
        let Some((mut soc, learned)) = soc.zip(positive(sample.learned_full_uah)) else {
            return unqualified;
        };
        if !(sample.valid && qualification.current && qualification.learned_capacity && qualification.capacity_basis
            && qualification.target_effective && sample.effective_target == Some(target_soc)
            && (0.0..=100.0).contains(&target_soc))
        {
            return unqualified;
        }
        if sample.hold || sample.fault {
            return Estimate::unknown("paused_or_fault");
        }
        if soc >= target_soc {
            return Estimate::duration(0.0, "target_reached");
        }
        if positive(sample.current_ua).is_none() {
            return Estimate::unknown("not_net_charging");
        }
        if !self.current(sample, qualification) {
            return Estimate::unknown("observation_not_current");
        }
        if self.convergence().is_none() {
            return Estimate::unknown("converging");
        }
        let qualified_curve = !sample.conditions.is_empty() && sample.conditions == qualification.charge_curve_conditions;
        let mut duration = 0.0;
        while soc < target_soc {
            let index = soc as usize;
            let band = self.charge_curve[index];
            let qualified = qualification.qualified_charge_curve_ua[index].filter(|_| qualified_curve);
            let rate = positive(qualified).or_else(|| {
                let available = band.seconds > 0.0 && band.charge_uas > 0.0;
                if available { positive(Some(band.charge_uas / band.seconds)) } else { None }
            });
            let Some(rate) = rate else {
                return Estimate::unknown("charge_curve_incomplete");
            };
            let next = target_soc.min(soc.floor() + 1.0);
            duration += 3600.0 * learned * (next - soc) / (100.0 * rate);
            soc = next;
        }
        Estimate::duration(duration, "qualified_or_observed_soc_charge_curve")
    }
}

fn seconds(nanos: u64) -> f64 {
    nanos as f64 / 1e9
}

fn continuous(last: &Observation, sample: &Observation, current: f64) -> bool {
    let dt = sample.boottime_ns.saturating_sub(last.boottime_ns);
    let dm = sample.monotonic_ns.saturating_sub(last.monotonic_ns);
    let Some(prior) = last.current_ua else { return false; };
    let declining_while_charging = current > 0.0 && finite(sample.soc).zip(finite(last.soc))
        .is_some_and(|(current, last)| current < last);
    sample.epoch == last.epoch && sample.boot_id == last.boot_id && sample.battery_id == last.battery_id
        && sample.conditions == last.conditions && sample.learned_full_uah == last.learned_full_uah
        && (1..=60 * NS_PER_SECOND).contains(&dt) && dm != 0 && dt.abs_diff(dm) <= NS_PER_SECOND
        && prior * current >= 0.0 && (current - prior).abs() <= prior.abs().max(1.0) * 0.5
        && !declining_while_charging
}

fn record_charge(curve: &mut [Band; 100], last: &Observation, sample: &Observation, current: f64) {
    let Some(previous) = positive(last.current_ua) else { return; };
    let Some((start, end)) = finite(last.soc).zip(finite(sample.soc)) else { return; };
    if start < 0.0 || end >= 100.0 || end < start { return; }
    let dt = seconds(sample.boottime_ns - last.boottime_ns);
    let width = end - start;
    let mut soc = start;
    loop {
        let next = end.min(soc.floor() + 1.0);
        let (a, b) = if width > 0.0 { ((soc - start) / width, (next - start) / width) } else { (0.0, 1.0) };
        let duration = dt * (b - a);
        let charge = (previous + (current - previous) * (a + b) / 2.0) * duration;
        let band = &mut curve[soc as usize];
        band.charge_uas += charge;
        band.seconds += duration;
        if !band.charge_uas.is_finite() || !band.seconds.is_finite() {
            *band = Band::default();
        }
        soc = next;
        if soc >= end { break; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qualification() -> Qualification {
        Qualification {
            current: true, voltage: true, energy: true, learned_capacity: true, capacity_basis: true,
            target_effective: true, reserve_uwh: Some(1_000_000.0), ..Qualification::default()
        }
    }

    fn sample(at: u64, current: f64) -> Observation {
        Observation {
            valid: true, battery_id: "pack".into(), boot_id: "boot".into(), epoch: "epoch".into(),
            conditions: "profile:contract:thermal:load".into(),
            boottime_ns: at * NS_PER_SECOND, monotonic_ns: at * NS_PER_SECOND,
            current_ua: Some(current), voltage_uv: Some(4_000_000.0), learned_full_uah: Some(8_000_000.0),
            design_full_uah: Some(8_800_000.0), energy_uwh: Some(19_000_000.0), soc: Some(79.0),
            effective_target: Some(80.0), ..Observation::default()
        }
    }

    #[test]
    fn forecasts_discharge_only_after_convergence_and_on_the_latest_sample() {
        let qualified = qualification();
        let mut forecast = Forecast::default();
        for at in [1, 2, 3] {
            forecast.observe(&sample(at, -500_000.0), &qualified);
        }
        assert_eq!(forecast.empty(&sample(3, -500_000.0), &qualified).reason, "converging");
        let complete = sample(31, -500_000.0);
        forecast.observe(&complete, &qualified);
        assert_eq!(forecast.empty(&complete, &qualified).seconds, Some(32_400.0));
        let changed = Observation { energy_uwh: Some(20_000_000.0), ..complete.clone() };
        assert_eq!(forecast.empty(&changed, &qualified).reason, "observation_not_current");
        let changed = Qualification { reserve_uwh: Some(2_000_000.0), ..qualified.clone() };
        assert_eq!(forecast.empty(&complete, &changed).reason, "observation_not_current");
        let suspended = Observation {
            boottime_ns: 100 * NS_PER_SECOND, monotonic_ns: 32 * NS_PER_SECOND, ..complete
        };
        forecast.observe(&suspended, &qualified);
        assert_eq!(forecast.empty(&suspended, &qualified).reason, "converging");
    }

    #[test]
    fn observed_charge_rates_are_time_weighted_across_polling_intervals() {
        let qualified = qualification();
        let mut sparse = Forecast::default();
        let mut uneven = Forecast::default();
        let at = |t| sample(t, 500_000.0 + 1000.0 * t as f64);
        for time in [1, 31, 61] {
            sparse.observe(&at(time), &qualified);
        }
        for time in [1, 2, 15, 31, 32, 45, 61] {
            uneven.observe(&at(time), &qualified);
        }
        let sparse = sparse.target(&at(61), &qualified, 80.0);
        let uneven = uneven.target(&at(61), &qualified, 80.0);
        assert!((sparse.seconds.unwrap() - uneven.seconds.unwrap()).abs() < 1e-9);
    }

    #[test]
    fn charge_curve_requires_matching_conditions_and_keeps_existing_reason_codes() {
        let mut qualified = qualification();
        qualified.charge_curve_conditions = sample(1, 500_000.0).conditions;
        qualified.qualified_charge_curve_ua[79] = Some(1_000_000.0);
        qualified.qualified_charge_curve_ua[80] = Some(500_000.0);
        let mut forecast = Forecast::default();
        for at in [1, 16, 31] {
            forecast.observe(&sample(at, 500_000.0), &qualified);
        }
        let sample = Observation { effective_target: Some(81.0), ..sample(31, 500_000.0) };
        assert_eq!(forecast.target(&sample, &qualified, 81.0).seconds, Some(864.0));
        let hold = Observation { hold: true, ..sample.clone() };
        assert_eq!(forecast.target(&hold, &qualified, 81.0).reason, "paused_or_fault");
        qualified.charge_curve_conditions = "different-contract".into();
        assert_eq!(forecast.target(&sample, &qualified, 81.0).reason, "observation_not_current");
    }
}
