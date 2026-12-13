// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::boot_notice::valid_boot_id;
use crate::install_profile::stored::{bounded_read, Directory};

use super::record::{digest, Observation, Record};
use super::transaction::{release_token, Phase};

const SELECTION: &CStr = c"fallback-selection.json";
const RETURN: &CStr = c"fallback-return.json";

#[derive(Clone, Copy, Debug, Deserialize, Ord, PartialOrd, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    WatchdogArmed,
    Initramfs,
    RootReady,
    UserspaceHealth,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cause {
    CriticalHealth,
    StartupHealth,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Report {
    pub(crate) attempted_slot: char,
    pub(crate) attempted_kernel: String,
    pub(crate) returned_slot: char,
    pub(crate) returned_kernel: String,
    pub(crate) cause: Cause,
    #[serde(default)]
    pub(crate) last_stage: Option<Stage>,
    image: String,
    staging_boot: String,
    observed_boot: String,
}

impl Report {
    fn from_trial(trial: &Record, boot: &str, cause: Cause) -> Option<Self> {
        if trial.policy.phase != Phase::Trial || !valid_boot_id(boot) {
            return None;
        }
        let good = trial.policy.good;
        Some(Self {
            attempted_slot: ['a', 'b'][good.opposite().index()],
            attempted_kernel: trial.policy.candidate.clone()?,
            returned_slot: ['a', 'b'][good.index()],
            returned_kernel: trial.policy.good_release.clone(),
            cause,
            last_stage: None,
            image: trial.candidate_image.clone()?,
            staging_boot: trial.staged_boot.clone()?,
            observed_boot: boot.into(),
        })
    }

    fn valid(&self) -> bool {
        matches!((self.attempted_slot, self.returned_slot), ('a', 'b') | ('b', 'a'))
            && release_token(&self.attempted_kernel)
            && release_token(&self.returned_kernel)
            && self.attempted_kernel != self.returned_kernel
            && digest(&self.image)
            && valid_boot_id(&self.staging_boot)
            && valid_boot_id(&self.observed_boot)
            && self.staging_boot != self.observed_boot
    }

    fn load(state: &Directory, name: &CStr) -> io::Result<Option<Self>> {
        let Some(file) = state.optional_file(name, libc::O_RDONLY)? else { return Ok(None); };
        let report: Self = serde_json::from_slice(&bounded_read(&file, 2048)?).map_err(io::Error::other)?;
        if !report.valid() {
            return Err(io::Error::other("Invalid fallback report"));
        }
        Ok(Some(report))
    }

    fn save(&self, state: &Directory, name: &CStr, temporary: &CStr) -> io::Result<()> {
        if !self.valid() {
            return Err(io::Error::other("Invalid fallback report"));
        }
        state.optional_file(name, libc::O_RDONLY)?;
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        state.write(name, temporary, &bytes)
    }

    fn same_trial(&self, other: &Self) -> bool {
        self.attempted_slot == other.attempted_slot
            && self.attempted_kernel == other.attempted_kernel
            && self.returned_slot == other.returned_slot
            && self.returned_kernel == other.returned_kernel
            && self.image == other.image
            && self.staging_boot == other.staging_boot
    }

    fn stage_in_log(&self, log: &[u8]) -> Option<Stage> {
        let expected = format!("{} {} _{}", self.staging_boot, self.attempted_kernel, self.attempted_slot);
        log.split(|&byte| byte == b'\n').filter_map(|line| {
            let line = std::str::from_utf8(line).ok()?;
            let (_, marker) = line.split_once("UKE boot trial: ")?;
            let (identity, stage) = marker.rsplit_once(' ')?;
            if identity != expected {
                return None;
            }
            match stage {
                "watchdog-armed" => Some(Stage::WatchdogArmed),
                "initramfs" => Some(Stage::Initramfs),
                "root-ready" => Some(Stage::RootReady),
                _ => None,
            }
        }).max()
    }

    fn retained_stage(&self) -> Option<Stage> {
        ["/sys/fs/pstore", "/var/lib/systemd/pstore"].into_iter().filter_map(|path| {
            let directory = Directory::open(Path::new(path), false).ok()?;
            let file = directory.optional_file(c"console-ramoops-0", libc::O_RDONLY).ok()??;
            let log = bounded_read(&file, 2 * 1024 * 1024).ok()?;
            self.stage_in_log(&log)
        }).max()
    }

    pub(crate) fn latest(state: &Directory) -> io::Result<Option<Self>> {
        Self::load(state, RETURN)
    }

    pub(super) fn selected(state: &Directory, trial: &Record, boot: &str, critical: bool) -> io::Result<()> {
        let cause = if critical { Cause::CriticalHealth } else { Cause::StartupHealth };
        if let Some(mut report) = Self::from_trial(trial, boot, cause) {
            report.last_stage = Some(Stage::UserspaceHealth);
            report.save(state, SELECTION, c"fallback-selection.json.new")?;
        }
        Ok(())
    }

    pub(super) fn returned(state: &Directory, trial: &Record, current: Observation<'_>) -> io::Result<()> {
        let Some(mut report) = Self::from_trial(trial, current.boot, Cause::Unknown) else { return Ok(()); };
        if current.slot != trial.policy.good || current.release != report.returned_kernel
            || current.image != trial.good_image || report.staging_boot == current.boot {
            return Ok(());
        }
        if let Some(selection) = Self::load(state, SELECTION).unwrap_or_else(|error| {
            eprintln!("Could not read fallback selection: {error}");
            None
        }) {
            if selection.observed_boot != report.observed_boot && selection.same_trial(&report) {
                report.cause = selection.cause;
                report.last_stage = selection.last_stage;
            }
        }
        if report.last_stage.is_none() {
            report.last_stage = report.retained_stage();
        }
        report.save(state, RETURN, c"fallback-return.json.new")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_other_trials_slots_releases_and_partial_markers() {
        let report = Report {
            attempted_slot: 'b',
            attempted_kernel: "7.3.6-53-unstable".into(),
            returned_slot: 'a',
            returned_kernel: "7.3.6-48-unstable".into(),
            image: "a".repeat(64),
            staging_boot: "25fe6520-5c76-4ee4-8695-aed198b8fa99".into(),
            observed_boot: "ca978814-ca1b-4dca-bfac-231b39a23dc4".into(),
            cause: Cause::Unknown,
            last_stage: None,
        };
        assert!(report.valid());
        let log = format!(
            "[ 1.1] UKE boot trial: {} {} _b watchdog-armed\n\
             [ 1.2] UKE boot trial: {} {} _a root-ready\n\
             [ 1.3] UKE boot trial: {} {} _b root-ready-extra\n\
             [ 1.4] UKE boot trial: {} {} _b initramfs\n\
             [ 1.5] UKE boot trial: {} {} _b root-ready\n\
             [ 1.6] UKE boot trial: {} old-release _b root-ready\n",
            report.staging_boot, report.attempted_kernel,
            report.staging_boot, report.attempted_kernel,
            report.staging_boot, report.attempted_kernel,
            report.staging_boot, report.attempted_kernel,
            report.observed_boot, report.attempted_kernel,
            report.staging_boot,
        );
        assert_eq!(report.stage_in_log(log.as_bytes()), Some(Stage::Initramfs));
        let mut previous = report.clone();
        previous.staging_boot.clone_from(&report.observed_boot);
        assert!(!report.same_trial(&previous));
    }
}
