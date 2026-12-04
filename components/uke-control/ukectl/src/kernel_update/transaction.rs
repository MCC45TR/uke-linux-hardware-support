// SPDX-License-Identifier: MIT
// Preserve the state transitions in the retained installation-policy.hpp.

use crate::install_profile::Profile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Slot {
    A,
    B,
}

impl Slot {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
        }
    }

    pub(crate) fn opposite(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    Stable,
    Staging,
    Verified,
    Trial,
    CurrentSlotTrial,
}

impl Phase {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Staging => "staging",
            Self::Verified => "verified",
            Self::Trial => "trial",
            Self::CurrentSlotTrial => "current-slot-trial",
        }
    }

    pub(crate) fn parse(value: &[u8]) -> Result<Self, &'static str> {
        match value {
            b"stable" => Ok(Self::Stable),
            b"staging" => Ok(Self::Staging),
            b"verified" => Ok(Self::Verified),
            b"trial" => Ok(Self::Trial),
            b"current-slot-trial" => Ok(Self::CurrentSlotTrial),
            _ => Err("Unknown userdata update phase"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Update {
    pub(crate) profile: Profile,
    pub(crate) good: Slot,
    pub(crate) good_release: String,
    pub(crate) phase: Phase,
    pub(crate) candidate: Option<String>,
    pub(crate) failed: Option<String>,
}

pub(crate) fn release_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 127
        && !value.starts_with('.')
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

pub(super) fn require(valid: bool, message: &'static str) -> Result<(), &'static str> {
    valid.then_some(()).ok_or(message)
}

impl Update {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        require(self.profile == Profile::Userdata, "Alternating updates disabled for Linux root")?;
        require(release_token(&self.good_release), "Invalid accepted kernel release")?;
        require(self.phase != Phase::CurrentSlotTrial || self.good == Slot::B, "Current-slot trials require an accepted B baseline")?;
        require(self.phase == Phase::Stable || self.candidate.as_deref().is_some_and(|value| {
            release_token(value) && value != self.good_release
        }), "Invalid candidate release")
    }

    pub(crate) fn stage(&mut self, running: Slot, release: &str, candidate: &str, retry_failed: bool) -> Result<Slot, &'static str> {
        self.validate()?;
        require(release_token(release) && release_token(candidate), "Invalid kernel release")?;
        require(self.phase == Phase::Stable, "A kernel transaction is already outstanding")?;
        require(running == self.good && release == self.good_release, "Running slot does not match the accepted baseline")?;
        require(candidate != release && (retry_failed || self.failed.as_deref() != Some(candidate)), "Same or previously failed release refused")?;
        self.candidate = Some(candidate.into());
        self.phase = Phase::Staging;
        Ok(running.opposite())
    }

    pub(crate) fn verified(&mut self) -> Result<(), &'static str> {
        self.validate()?;
        require(self.phase == Phase::Staging, "Only a staging transaction can be verified")?;
        self.phase = Phase::Verified;
        Ok(())
    }

    pub(crate) fn arm(&mut self) -> Result<Slot, &'static str> {
        self.validate()?;
        require(self.phase == Phase::Verified, "Verify the inactive image before selecting it")?;
        self.phase = Phase::Trial;
        Ok(self.good.opposite())
    }

    pub(crate) fn stage_current(&mut self, running: Slot, release: &str, candidate: &str) -> Result<(), &'static str> {
        self.validate()?;
        require(self.phase == Phase::Stable && running == Slot::B && self.good == running && release == self.good_release,
            "Current-slot staging requires the stable running B baseline")?;
        require(release_token(candidate) && candidate != release && self.failed.as_deref() != Some(candidate),
            "Same, malformed or previously failed release refused")?;
        self.candidate = Some(candidate.into());
        self.phase = Phase::CurrentSlotTrial;
        Ok(())
    }

    pub(crate) fn accept(&mut self, running: Slot, release: &str, healthy: bool) -> Result<(), &'static str> {
        self.validate()?;
        let matches_slot = (self.phase == Phase::Trial && running == self.good.opposite())
            || (self.phase == Phase::CurrentSlotTrial && running == self.good);
        let candidate = self.candidate.as_deref().filter(|&candidate| matches_slot && release == candidate && healthy)
            .ok_or("Only the matching healthy trial may be accepted")?;
        self.good_release = candidate.into();
        self.good = running;
        self.candidate = None;
        self.phase = Phase::Stable;
        Ok(())
    }

    pub(crate) fn returned(&mut self, running: Slot, release: &str) -> Result<(), &'static str> {
        self.validate()?;
        require(matches!(self.phase, Phase::Trial | Phase::CurrentSlotTrial) && running == self.good && release == self.good_release,
            "Fallback must match the accepted baseline")?;
        self.failed = self.candidate.take();
        self.phase = Phase::Stable;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn baseline(slot: Slot) -> Update {
        Update {
            profile: Profile::Userdata,
            good: slot,
            good_release: "7.3.6-47-unstable".into(),
            phase: Phase::Stable,
            candidate: None,
            failed: None,
        }
    }

    #[test]
    fn admits_verified_alternating_trials_and_keeps_the_baseline_on_refusal() {
        let mut state = baseline(Slot::B);
        let initial = state.clone();
        let stable = "7.3.6-47-unstable";
        let next = "7.3.6-48-unstable";
        assert!(state.stage(Slot::A, stable, next, false).is_err());
        assert_eq!(state, initial);
        assert_eq!(state.stage(Slot::B, stable, next, false), Ok(Slot::A));
        assert!(state.arm().is_err());
        state.verified().unwrap();
        assert_eq!(state.arm(), Ok(Slot::A));
        assert!(state.accept(Slot::B, next, true).is_err());
        assert!(state.accept(Slot::A, next, false).is_err());
        assert_eq!(state.good, Slot::B);
        assert_eq!(state.good_release, stable);
        state.accept(Slot::A, next, true).unwrap();
        assert_eq!(state.good, Slot::A);
        assert_eq!(state.good_release, next);
        assert_eq!(state.phase, Phase::Stable);
        assert!(state.candidate.is_none());
    }

    #[test]
    fn preserves_current_slot_guard_and_records_failed_release_on_fallback() {
        let stable = "7.3.6-47-unstable";
        let candidate = "7.3.6-48-unstable";
        let mut slot_a = baseline(Slot::A);
        assert!(slot_a.stage_current(Slot::A, stable, candidate).is_err());
        let mut slot_b = baseline(Slot::B);
        slot_b.stage_current(Slot::B, stable, candidate).unwrap();
        assert!(slot_b.returned(Slot::A, stable).is_err());
        slot_b.returned(Slot::B, stable).unwrap();
        assert_eq!(slot_b.failed.as_deref(), Some(candidate));
        assert!(slot_b.stage(Slot::B, stable, candidate, false).is_err());
        assert_eq!(slot_b.stage(Slot::B, stable, candidate, true), Ok(Slot::A));
    }
}
