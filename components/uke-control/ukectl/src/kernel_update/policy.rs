// SPDX-License-Identifier: MIT
// Preserve the retained seamless-policy.hpp and rollback-policy.hpp decisions.

use super::transaction::{require, Phase, Update};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Rollback {
    #[default]
    Enforced,
    Permissive,
    Off,
}

impl Rollback {
    pub(crate) fn parse(value: &str) -> Result<Self, &'static str> {
        match value {
            "enforced" => Ok(Self::Enforced),
            "permissive" => Ok(Self::Permissive),
            "off" => Ok(Self::Off),
            _ => Err("Expected rollback mode enforced, permissive or off"),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Enforced => "enforced",
            Self::Permissive => "permissive",
            Self::Off => "off",
        }
    }

    pub(crate) fn saved(value: Option<&str>) -> Result<Self, &'static str> {
        match value {
            None | Some("mode=enforced\n") => Ok(Self::Enforced),
            Some("mode=permissive\n") => Ok(Self::Permissive),
            Some("mode=off\n") => Ok(Self::Off),
            _ => Err("Invalid rollback policy; expected canonical mode=enforced, permissive or off"),
        }
    }

    pub(crate) fn retry(self, explicit: bool) -> bool {
        explicit && self != Self::Enforced
    }

    pub(crate) fn skip_acceptance(self, matches_baseline_or_trial: bool) -> Result<bool, &'static str> {
        if self != Self::Off {
            return Ok(false);
        }
        require(matches_baseline_or_trial, "Off-mode boot does not match the protected baseline or trial")?;
        Ok(true)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SeamlessStage {
    Current,
    Apply,
    Pending,
    Older,
    Deferred,
    RotateTrial,
}

fn kernel_version(release: &str) -> Result<[u64; 4], &'static str> {
    let release = release.strip_suffix("-unstable").or_else(|| release.strip_suffix("-kvm")).unwrap_or(release);
    let mut fields = [0; 4];
    let mut value = release;
    for (index, delimiter) in ['.', '.', '-'].into_iter().enumerate() {
        let (head, tail) = value.split_once(delimiter).ok_or("Malformed automatic kernel version")?;
        require(!head.is_empty(), "Malformed automatic kernel version")?;
        fields[index] = version_number(head)?;
        value = tail;
    }
    require(!value.is_empty(), "Malformed automatic kernel version")?;
    fields[3] = version_number(value)?;
    Ok(fields)
}

fn version_number(value: &str) -> Result<u64, &'static str> {
    const INVALID: &str = "Malformed automatic kernel number";
    require(value.bytes().all(|byte| byte.is_ascii_digit()), INVALID)?;
    value.parse().map_err(|_| INVALID)
}

pub(crate) fn pending_development_reboot(mode: Rollback, saved: &Update, staged_boot: &str, boot: &str, running: &str) -> bool {
    mode != Rollback::Enforced && saved.phase == Phase::Trial
        && !staged_boot.is_empty() && staged_boot == boot
        && saved.candidate.as_deref().is_some_and(|candidate| !candidate.is_empty() && candidate != running)
}

pub(crate) fn seamless_stage(
    mode: Rollback,
    saved: &Update,
    staged_boot: &str,
    boot: &str,
    running: &str,
    selected: &str,
) -> Result<SeamlessStage, &'static str> {
    if pending_development_reboot(mode, saved, staged_boot, boot, running) {
        return Ok(SeamlessStage::Pending);
    }
    if selected == running {
        return Ok(SeamlessStage::Current);
    }
    require(saved.failed.as_deref() != Some(selected), "Previously failed automatic candidate refused")?;
    if kernel_version(selected)? < kernel_version(running)? {
        return Ok(SeamlessStage::Older);
    }
    if mode != Rollback::Off || saved.phase == Phase::Stable {
        return Ok(SeamlessStage::Apply);
    }
    if saved.phase == Phase::Trial && saved.candidate.as_deref() == Some(running)
        && !boot.is_empty() && staged_boot != boot
    {
        return Ok(SeamlessStage::RotateTrial);
    }
    Ok(SeamlessStage::Deferred)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::transaction::Slot;
    use crate::install_profile::Profile;

    #[test]
    fn preserves_development_trials_and_blocks_automatic_downgrades_and_retries() {
        let first = "7.3.6-9999-unstable";
        let second = "7.3.6-10000-unstable";
        let third = "7.3.7-1-unstable";
        let mut saved = Update {
            profile: Profile::Userdata,
            good: Slot::B,
            good_release: first.into(),
            phase: Phase::Trial,
            candidate: Some(second.into()),
            failed: None,
        };
        assert_eq!(seamless_stage(Rollback::Off, &saved, "current", "current", first, third), Ok(SeamlessStage::Pending));
        assert_eq!(seamless_stage(Rollback::Off, &saved, "staged", "current", second, third), Ok(SeamlessStage::RotateTrial));
        assert_eq!(seamless_stage(Rollback::Off, &saved, "staged", "current", first, third), Ok(SeamlessStage::Deferred));
        assert_eq!(seamless_stage(Rollback::Enforced, &saved, "", "", second, first), Ok(SeamlessStage::Older));
        assert_eq!(seamless_stage(Rollback::Enforced, &saved, "", "", first, second), Ok(SeamlessStage::Apply));
        assert_eq!(seamless_stage(Rollback::Enforced, &saved, "", "", first, first), Ok(SeamlessStage::Current));
        saved.failed = Some(third.into());
        assert!(seamless_stage(Rollback::Off, &saved, "", "", first, third).is_err());
        assert!(kernel_version("7.3.1-18446744073709551616-unstable").is_err());
        assert!(kernel_version("7.3.1-7200.1-unstable").is_err());
        assert_eq!(kernel_version("7.3.6-47-kvm"), kernel_version("7.3.6-47"));
    }

    #[test]
    fn retains_exact_user_rollback_modes_and_requires_matching_off_mode_boot() {
        assert_eq!(Rollback::saved(None), Ok(Rollback::Enforced));
        assert_eq!(Rollback::saved(Some("mode=off\n")), Ok(Rollback::Off));
        assert!(Rollback::saved(Some("mode=off")).is_err());
        assert!(Rollback::saved(Some("mode=off\nmode=enforced\n")).is_err());
        assert_eq!(Rollback::parse(Rollback::Permissive.name()), Ok(Rollback::Permissive));
        assert!(!Rollback::Enforced.retry(true));
        assert!(Rollback::Permissive.retry(true));
        assert!(!Rollback::Off.retry(false));
        assert_eq!(Rollback::Off.skip_acceptance(true), Ok(true));
        assert!(Rollback::Off.skip_acceptance(false).is_err());
        assert_eq!(Rollback::Permissive.skip_acceptance(true), Ok(false));
    }
}
