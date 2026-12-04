// SPDX-License-Identifier: MIT

pub(crate) mod checkpoint;
pub(crate) mod forecast;
pub(crate) mod profile;
pub(crate) mod session;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Qualification {
    pub(crate) current: bool,
    pub(crate) voltage: bool,
    pub(crate) energy: bool,
    pub(crate) learned_capacity: bool,
    pub(crate) capacity_basis: bool,
    pub(crate) target_effective: bool,
    pub(crate) reserve_uwh: Option<f64>,
    pub(crate) efc_reference_uah: Option<f64>,
    pub(crate) profile: String,
    pub(crate) series_cells: u32,
    pub(crate) parallel_cells: u32,
    pub(crate) nominal_pack_voltage_uv: Option<f64>,
    pub(crate) charge_curve_conditions: String,
    pub(crate) qualified_charge_curve_ua: [Option<f64>; 100],
}

impl Default for Qualification {
    fn default() -> Self {
        Self {
            current: false, voltage: false, energy: false, learned_capacity: false, capacity_basis: false,
            target_effective: false, reserve_uwh: None, efc_reference_uah: None, profile: "uke-unqualified".into(),
            series_cells: 0, parallel_cells: 0, nominal_pack_voltage_uv: None,
            charge_curve_conditions: String::new(), qualified_charge_curve_ua: [None; 100],
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Observation {
    pub(crate) valid: bool,
    pub(crate) hold: bool,
    pub(crate) fault: bool,
    pub(crate) boottime_ns: u64,
    pub(crate) monotonic_ns: u64,
    pub(crate) battery_id: String,
    pub(crate) boot_id: String,
    pub(crate) epoch: String,
    pub(crate) conditions: String,
    pub(crate) current_ua: Option<f64>,
    pub(crate) voltage_uv: Option<f64>,
    pub(crate) energy_uwh: Option<f64>,
    pub(crate) learned_full_uah: Option<f64>,
    pub(crate) design_full_uah: Option<f64>,
    pub(crate) soc: Option<f64>,
    pub(crate) effective_target: Option<f64>,
    pub(crate) vendor_soh: Option<f64>,
    pub(crate) hardware_cycles: Option<f64>,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Engineering {
    pub(crate) reported_terminal_power_uw: Option<f64>,
    pub(crate) signed_c_rate_per_hour: Option<f64>,
    pub(crate) usable_energy_uwh: Option<f64>,
    pub(crate) nominal_full_energy_uwh: Option<f64>,
    pub(crate) average_series_cell_voltage_uv: Option<f64>,
    pub(crate) equal_share_cell_current_ua: Option<f64>,
    pub(crate) equal_share_cell_full_uah: Option<f64>,
    pub(crate) pack_basis_qualified: bool,
}

fn finite(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite())
}

fn positive(value: Option<f64>) -> Option<f64> {
    finite(value).filter(|number| *number > 0.0)
}

pub(crate) fn engineering(observation: &Observation, qualification: &Qualification) -> Engineering {
    let mut result = Engineering::default();
    if !observation.valid {
        return result;
    }
    let voltage = positive(observation.voltage_uv);
    let current = finite(observation.current_ua);
    let learned = positive(observation.learned_full_uah);
    if let Some((voltage, current)) = voltage.zip(current) {
        result.reported_terminal_power_uw = finite(Some((voltage / 1_000_000.0) * current));
    }
    let capacity_qualified = qualification.learned_capacity && qualification.capacity_basis;
    if qualification.current && capacity_qualified {
        result.signed_c_rate_per_hour = finite(current.zip(learned).map(|(current, full)| current / full));
    }
    if qualification.energy {
        let reserve = finite(qualification.reserve_uwh).filter(|value| *value >= 0.0);
        result.usable_energy_uwh = positive(observation.energy_uwh).zip(reserve)
            .map(|(energy, reserve)| (energy - reserve).max(0.0));
    }
    let series = qualification.series_cells;
    let parallel = qualification.parallel_cells;
    result.pack_basis_qualified = (1..=32).contains(&series) && (1..=32).contains(&parallel) && series * parallel <= 64;
    if result.pack_basis_qualified {
        if qualification.voltage {
            result.average_series_cell_voltage_uv = voltage.map(|value| value / f64::from(series));
        }
        if qualification.current {
            result.equal_share_cell_current_ua = current.map(|value| value / f64::from(parallel));
        }
        if capacity_qualified {
            result.equal_share_cell_full_uah = learned.map(|value| value / f64::from(parallel));
            if let Some((voltage, full)) = positive(qualification.nominal_pack_voltage_uv).zip(learned) {
                result.nominal_full_energy_uwh = finite(Some((voltage / 1_000_000.0) * full));
            }
        }
    }
    result
}

pub(crate) fn reported_full_to_design_percent(observation: &Observation) -> Option<f64> {
    if !observation.valid {
        return None;
    }
    let learned = positive(observation.learned_full_uah)?;
    let design = positive(observation.design_full_uah)?;
    finite(Some(100.0 * learned / design))
}

pub(crate) fn retention(observation: &Observation, qualification: &Qualification) -> Option<f64> {
    if !qualification.learned_capacity || !qualification.capacity_basis {
        return None;
    }
    reported_full_to_design_percent(observation)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct EfcState {
    pub(crate) sequence: u64,
    pub(crate) last_boottime_ns: u64,
    pub(crate) last_monotonic_ns: u64,
    pub(crate) battery_id: String,
    pub(crate) boot_id: String,
    pub(crate) epoch: String,
    pub(crate) reference_uah: f64,
    pub(crate) discharge_uah: f64,
    pub(crate) covered_seconds: f64,
    pub(crate) uncovered_seconds: f64,
    pub(crate) last_current_ua: Option<f64>,
}

pub(crate) struct Efc {
    state: EfcState,
}

impl Efc {
    pub(crate) fn new(mut state: EfcState) -> Self {
        // The interval between the saved cursor and this process is unobserved.
        state.last_current_ua = None;
        Self { state }
    }

    pub(crate) fn state(&self) -> &EfcState { &self.state }

    pub(crate) fn break_continuity(&mut self) {
        self.state.last_current_ua = None;
    }

    pub(crate) fn cycles(&self) -> Option<f64> {
        let state = &self.state;
        let reference = positive(Some(state.reference_uah))?;
        if state.covered_seconds <= 0.0 {
            return None;
        }
        finite(Some(state.discharge_uah / reference)).filter(|cycles| *cycles >= 0.0)
    }

    pub(crate) fn observe(&mut self, sample: &Observation, qualification: &Qualification, reference_uah: f64) {
        if !qualification.current || !qualification.capacity_basis || sample.battery_id.is_empty()
            || sample.boot_id.is_empty() || sample.epoch.is_empty() || positive(Some(reference_uah)).is_none()
        {
            self.break_continuity();
            return;
        }
        let state = &mut self.state;
        if state.battery_id == sample.battery_id && state.reference_uah != reference_uah {
            state.last_current_ua = None;
            return;
        }
        if state.battery_id != sample.battery_id {
            *state = EfcState {
                sequence: state.sequence, battery_id: sample.battery_id.clone(), reference_uah, ..EfcState::default()
            };
        }
        let same_boot = state.boot_id == sample.boot_id;
        if same_boot && state.last_boottime_ns != 0
            && (sample.boottime_ns <= state.last_boottime_ns || sample.monotonic_ns < state.last_monotonic_ns)
        {
            state.last_current_ua = None;
            return;
        }
        let dt = sample.boottime_ns.saturating_sub(state.last_boottime_ns) as f64 / 1e9;
        let dm = sample.monotonic_ns.saturating_sub(state.last_monotonic_ns) as f64 / 1e9;
        let current = if sample.valid && !sample.fault { finite(sample.current_ua) } else { None };
        let continuous = same_boot && state.epoch == sample.epoch && dt > 0.0 && dt <= 60.0
            && dm > 0.0 && (dt - dm).abs() <= 1.0;
        let interval = current.zip(state.last_current_ua).filter(|_| continuous);
        if let Some((current, prior)) = interval {
            let (a, b) = (-prior, -current);
            let average = if a >= 0.0 && b >= 0.0 {
                (a + b) / 2.0
            } else if a > 0.0 || b > 0.0 {
                let discharge = a.max(b);
                discharge * (discharge / (a - b).abs()) / 2.0
            } else {
                0.0
            };
            let delta = average * dt / 3600.0;
            if delta.is_finite() && (state.discharge_uah + delta).is_finite() {
                state.discharge_uah += delta;
                state.covered_seconds += dt;
            } else {
                state.uncovered_seconds += dt;
            }
        } else if state.last_boottime_ns != 0 && same_boot && dt > 0.0 {
            state.uncovered_seconds += dt;
        }
        state.last_current_ua = current;
        state.last_boottime_ns = sample.boottime_ns;
        state.last_monotonic_ns = sample.monotonic_ns;
        state.boot_id.clone_from(&sample.boot_id);
        state.epoch.clone_from(&sample.epoch);
        state.sequence = state.sequence.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation() -> Observation {
        Observation {
            valid: true, voltage_uv: Some(4_000_000.0), current_ua: Some(-2_000_000.0),
            energy_uwh: Some(19_000_000.0), learned_full_uah: Some(8_000_000.0), design_full_uah: Some(10_000_000.0),
            ..Observation::default()
        }
    }

    #[test]
    fn keeps_reported_readings_separate_from_qualified_pack_estimates() {
        let sample = observation();
        let detached = engineering(&sample, &Qualification::default());
        assert_eq!(detached.reported_terminal_power_uw, Some(-8_000_000.0));
        assert_eq!(detached.signed_c_rate_per_hour, None);
        assert_eq!(detached.average_series_cell_voltage_uv, None);
        assert_eq!(detached.usable_energy_uwh, None);
        assert!(!detached.pack_basis_qualified);

        let mut qualification = Qualification {
            current: true, voltage: true, energy: true, learned_capacity: true, capacity_basis: true,
            reserve_uwh: Some(1_000_000.0), series_cells: 1, parallel_cells: 2, nominal_pack_voltage_uv: Some(3_700_000.0),
            ..Qualification::default()
        };
        let qualified = engineering(&sample, &qualification);
        assert_eq!(qualified.signed_c_rate_per_hour, Some(-0.25));
        assert_eq!(qualified.usable_energy_uwh, Some(18_000_000.0));
        assert_eq!(qualified.nominal_full_energy_uwh, Some(29_600_000.0));
        assert_eq!(qualified.average_series_cell_voltage_uv, Some(4_000_000.0));
        assert_eq!(qualified.equal_share_cell_current_ua, Some(-1_000_000.0));
        assert_eq!(qualified.equal_share_cell_full_uah, Some(4_000_000.0));
        assert!(qualified.pack_basis_qualified);
        qualification.parallel_cells = u32::MAX;
        assert!(!engineering(&sample, &qualification).pack_basis_qualified);
        assert_eq!(engineering(&Observation { valid: false, ..sample }, &qualification), Engineering::default());
    }

    #[test]
    fn preserves_reported_capacity_without_promoting_it_to_qualified_retention() {
        let mut sample = observation();
        let mut qualification = Qualification::default();
        assert_eq!(reported_full_to_design_percent(&sample), Some(80.0));
        assert_eq!(retention(&sample, &qualification), None);
        qualification.learned_capacity = true;
        assert_eq!(retention(&sample, &qualification), None);
        qualification.capacity_basis = true;
        assert_eq!(retention(&sample, &qualification), Some(80.0));
        sample.current_ua = Some(f64::NAN);
        assert_eq!(engineering(&sample, &qualification).reported_terminal_power_uw, None);
        sample.design_full_uah = Some(0.0);
        assert_eq!(reported_full_to_design_percent(&sample), None);
    }

    #[test]
    fn equivalent_cycles_track_only_covered_discharge_intervals() {
        let qualification = Qualification { current: true, capacity_basis: true, ..Qualification::default() };
        let mut meter = Efc::new(EfcState::default());
        let mut sample = Observation {
            valid: true, battery_id: "pack".into(), boot_id: "boot".into(), epoch: "epoch".into(),
            boottime_ns: 1_000_000_000, monotonic_ns: 1_000_000_000, current_ua: Some(-3_600_000.0),
            ..Observation::default()
        };
        let reference = 6_000_000.0;
        meter.observe(&sample, &qualification, reference);
        assert_eq!(meter.cycles(), None);
        sample.boottime_ns += 30_000_000_000;
        sample.monotonic_ns += 30_000_000_000;
        sample.current_ua = Some(3_600_000.0);
        meter.observe(&sample, &qualification, reference);
        assert_eq!(meter.state().discharge_uah, 7_500.0);
        assert_eq!(meter.state().covered_seconds, 30.0);
        assert_eq!(meter.cycles(), Some(7_500.0 / reference));

        let mut restarted = Efc::new(meter.state().clone());
        sample.boottime_ns += 30_000_000_000;
        sample.monotonic_ns += 30_000_000_000;
        sample.current_ua = Some(-3_600_000.0);
        restarted.observe(&sample, &qualification, reference);
        assert_eq!(restarted.state().discharge_uah, 7_500.0);
        assert_eq!(restarted.state().uncovered_seconds, 30.0);
        sample.boottime_ns += 35_000_000_000;
        sample.monotonic_ns += 2_000_000_000;
        restarted.observe(&sample, &qualification, reference);
        assert_eq!(restarted.state().uncovered_seconds, 65.0);
        restarted.observe(&sample, &qualification, reference + 1.0);
        assert_eq!(restarted.state().reference_uah, reference);
        let sequence = restarted.state().sequence;
        sample.battery_id = "replacement-pack".into();
        restarted.observe(&sample, &qualification, reference);
        assert_eq!(restarted.state().discharge_uah, 0.0);
        assert_eq!(restarted.state().sequence, sequence + 1);
    }
}
