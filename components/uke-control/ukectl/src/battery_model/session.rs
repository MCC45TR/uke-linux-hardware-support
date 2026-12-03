// SPDX-License-Identifier: MIT

use std::path::PathBuf;

use super::checkpoint::{load_checkpoint, save_checkpoint};
use super::forecast::{Estimate, Forecast};
use super::{engineering, positive, retention, Efc, EfcState, Engineering, Observation, Qualification};

pub(crate) struct ModelResult {
    pub(crate) capacity_retention_percent: Option<f64>,
    pub(crate) observed_efc: Option<f64>,
    pub(crate) electrical: Engineering,
    pub(crate) to_empty: Estimate,
    pub(crate) to_target: Estimate,
    pub(crate) to_full: Estimate,
    pub(crate) covered_seconds: f64,
    pub(crate) uncovered_seconds: f64,
    pub(crate) reason: &'static str,
    pub(crate) checkpoint: &'static str,
}

pub(crate) struct ModelSession {
    forecast: Forecast,
    efc: Efc,
    directory: Option<PathBuf>,
    qualification: Option<Qualification>,
    checkpoint_status: &'static str,
    restored: bool,
    dirty: bool,
    saved_ns: u64,
}

impl ModelSession {
    pub(crate) fn new(directory: Option<PathBuf>) -> Self {
        Self {
            forecast: Forecast::default(), efc: Efc::new(EfcState::default()),
            directory, qualification: None, checkpoint_status: "memory_only",
            restored: false, dirty: false, saved_ns: 0,
        }
    }

    pub(crate) fn flush(&mut self) {
        let Some(directory) = self.directory.as_deref().filter(|_| self.dirty) else { return; };
        if save_checkpoint(directory, self.efc.state()).is_ok() {
            self.saved_ns = self.efc.state().last_boottime_ns;
            self.dirty = false;
            self.checkpoint_status = "saved";
        } else {
            self.checkpoint_status = "write_failed";
        }
    }

    pub(crate) fn observe(&mut self, sample: &Observation, qualification: &Qualification) -> ModelResult {
        if self.qualification.as_ref() != Some(qualification) {
            self.forecast.reset();
            self.efc.break_continuity();
            self.qualification = Some(qualification.clone());
        }
        self.forecast.observe(sample, qualification);
        let mut result = ModelResult {
            electrical: engineering(sample, qualification),
            capacity_retention_percent: retention(sample, qualification),
            observed_efc: None,
            to_empty: self.forecast.empty(sample, qualification),
            to_target: Estimate::default(),
            to_full: Estimate::default(),
            covered_seconds: 0.0,
            uncovered_seconds: 0.0,
            reason: if !sample.valid { "snapshot_invalid" }
                else if !qualification.current { "profile_unqualified" }
                else if sample.fault { "battery_fault" }
                else { "qualified_model_inputs" },
            checkpoint: "disabled_unqualified",
        };
        if let Some(target) = sample.effective_target {
            result.to_target = self.forecast.target(sample, qualification, target);
            if target == 100.0 {
                result.to_full = result.to_target.clone();
            } else {
                result.to_full.reason = "effective_target_below_full";
            }
        } else {
            result.to_target.reason = "effective_target_unknown";
            result.to_full.reason = "effective_target_unknown";
        }

        let reference = positive(qualification.efc_reference_uah).filter(|_| {
            qualification.current && qualification.capacity_basis && !sample.battery_id.is_empty()
                && !sample.boot_id.is_empty() && !sample.epoch.is_empty()
        });
        let Some(reference) = reference else {
            self.efc.break_continuity();
            return result;
        };
        if !self.restored {
            if let Some(directory) = &self.directory {
                self.checkpoint_status = match load_checkpoint(directory) {
                    Some(saved) => {
                        self.efc = Efc::new(saved);
                        "restored"
                    }
                    None => "no_usable_checkpoint",
                };
            }
            self.restored = true;
        }
        let state = self.efc.state();
        let sequence = state.sequence;
        let unusable = if state.battery_id == sample.battery_id && state.reference_uah != reference {
            Some("reference_change_requires_new_period")
        } else if sequence == u64::MAX {
            Some("history_sequence_exhausted")
        } else {
            None
        };
        if let Some(reason) = unusable {
            self.efc.break_continuity();
            result.reason = reason;
            result.checkpoint = self.checkpoint_status;
            return result;
        }
        self.efc.observe(sample, qualification, reference);
        self.dirty |= self.efc.state().sequence != sequence;
        if self.directory.is_some() && (self.saved_ns == 0 || sample.boottime_ns < self.saved_ns
            || sample.boottime_ns - self.saved_ns >= 300_000_000_000)
        {
            self.flush();
        }
        if sample.valid && !sample.fault {
            result.observed_efc = self.efc.cycles();
        }
        result.covered_seconds = self.efc.state().covered_seconds;
        result.uncovered_seconds = self.efc.state().uncovered_seconds;
        result.checkpoint = self.checkpoint_status;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_model::checkpoint::tests::Scratch;

    fn sample(seconds: u64) -> Observation {
        Observation {
            valid: true, battery_id: "a1".into(), boot_id: "b1".into(), epoch: "1".into(),
            boottime_ns: seconds * 1_000_000_000, monotonic_ns: seconds * 1_000_000_000,
            current_ua: Some(-1_000_000.0), voltage_uv: Some(4_000_000.0),
            learned_full_uah: Some(8_000_000.0), design_full_uah: Some(10_000_000.0),
            ..Observation::default()
        }
    }

    #[test]
    fn flushes_on_the_existing_cadence_and_accounts_for_process_restart_gaps() {
        let scratch = Scratch::new();
        let qualified = Qualification {
            current: true, capacity_basis: true, learned_capacity: true, efc_reference_uah: Some(1_000_000.0),
            ..Qualification::default()
        };
        let mut session = ModelSession::new(Some(scratch.0.clone()));
        let first = session.observe(&sample(1), &qualified);
        assert_eq!(first.checkpoint, "saved");
        assert_eq!(first.capacity_retention_percent, Some(80.0));
        assert_eq!(first.electrical.reported_terminal_power_uw, Some(-4_000_000.0));
        assert_eq!(first.to_empty.reason, "no_qualified_measurement");
        assert_eq!(first.to_target.reason, "effective_target_unknown");
        assert_eq!(first.to_full.reason, "effective_target_unknown");
        let second = session.observe(&sample(31), &qualified);
        assert_eq!(second.covered_seconds, 30.0);
        assert!(second.observed_efc.unwrap() > 0.0);
        assert_eq!(load_checkpoint(&scratch.0).unwrap().sequence, 1);
        session.flush();
        assert_eq!(load_checkpoint(&scratch.0).unwrap().sequence, 2);
        let mut resumed = ModelSession::new(Some(scratch.0.clone()));
        let gap = resumed.observe(&sample(61), &qualified);
        assert_eq!(gap.covered_seconds, 30.0);
        assert_eq!(gap.uncovered_seconds, 30.0);
        assert_eq!(gap.observed_efc, second.observed_efc);
        let changed = Qualification { efc_reference_uah: Some(2_000_000.0), ..qualified.clone() };
        assert_eq!(resumed.observe(&sample(91), &changed).reason, "reference_change_requires_new_period");
        assert_eq!(load_checkpoint(&scratch.0).unwrap().sequence, 3);
    }
}
