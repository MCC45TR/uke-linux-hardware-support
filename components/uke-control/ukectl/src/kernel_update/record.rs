// SPDX-License-Identifier: MIT
// Userdata A/B record format and checkpoint witnesses from userdata-update.hpp.

use std::ffi::{CStr, CString};
use std::io;

use crate::boot_notice::valid_boot_id;
use crate::install_profile::{stored::{bounded_read, Directory}, Profile};

use super::policy::Rollback;
use super::policy_store::fields;
use super::transaction::{release_token, require, Phase, Slot, Update};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Record {
    pub(crate) policy: Update,
    pub(crate) good_image: String,
    pub(crate) candidate_image: Option<String>,
    pub(crate) staged_boot: Option<String>,
    pub(crate) approved: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Observation<'a> {
    pub(crate) slot: Slot,
    pub(crate) release: &'a str,
    pub(crate) image: &'a str,
    pub(crate) boot: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Selection {
    Unchanged,
    Trial,
    CancelTrial,
    ReturnToGood,
    Rollback,
}

pub(crate) fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl Record {
    fn validate(&self) -> Result<(), &'static str> {
        self.policy.validate()?;
        require(digest(&self.good_image), "Invalid accepted image digest")?;
        let stable = self.policy.phase == Phase::Stable;
        require(self.policy.failed.as_deref().is_none_or(release_token) && (!stable || self.policy.candidate.is_none()),
            "Invalid stable/failed release state")?;
        require(
            if stable { self.candidate_image.is_none() } else { self.candidate_image.as_deref().is_some_and(digest) },
            "Invalid candidate image digest",
        )?;
        require(
            if stable { self.staged_boot.is_none() } else { self.staged_boot.as_deref().is_some_and(valid_boot_id) },
            "Invalid staging boot identity",
        )?;
        require(self.approved || self.policy.phase != Phase::CurrentSlotTrial, "Unapproved checkpoints cannot authorize in-place trials")
    }

    pub(crate) fn encode(&self) -> Result<String, &'static str> {
        self.validate()?;
        let preamble = if self.approved { "format=1\n" } else { "format=2\nbaseline_approved=0\n" };
        Ok(format!(
            "{preamble}good_slot={}\ngood_release={}\ngood_image={}\nphase={}\ncandidate={}\ncandidate_image={}\nfailed={}\nstaged_boot_id={}\n",
            self.policy.good.index(), self.policy.good_release, self.good_image, self.policy.phase.name(),
            self.policy.candidate.as_deref().unwrap_or("-"), self.candidate_image.as_deref().unwrap_or("-"),
            self.policy.failed.as_deref().unwrap_or("-"), self.staged_boot.as_deref().unwrap_or("-"),
        ))
    }

    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        let values = fields(bytes, false)?;
        let get = |key: &[u8]| values.get(key).copied().ok_or_else(|| io::Error::other("Missing userdata state field"));
        let checkpoint = values.get(b"format".as_slice()).copied() == Some(b"2");
        if values.len() != if checkpoint { 10 } else { 9 } {
            return Err(io::Error::other("Unexpected userdata state fields"));
        }
        let slot = match (get(b"format")?, get(b"good_slot")?) {
            (b"1" | b"2", b"0") => Slot::A,
            (b"1" | b"2", b"1") => Slot::B,
            _ => return Err(io::Error::other("Invalid userdata state version/slot")),
        };
        if checkpoint && get(b"baseline_approved")? != b"0" {
            return Err(io::Error::other("Invalid userdata state version/slot"));
        }
        let text = |key: &[u8]| -> io::Result<String> {
            String::from_utf8(get(key)?.to_vec()).map_err(io::Error::other)
        };
        let optional = |key: &[u8]| -> io::Result<Option<String>> {
            let value = text(key)?;
            Ok((value != "-").then_some(value))
        };
        let record = Self {
            policy: Update {
                profile: Profile::Userdata,
                good: slot,
                good_release: text(b"good_release")?,
                phase: Phase::parse(get(b"phase")?).map_err(io::Error::other)?,
                candidate: optional(b"candidate")?,
                failed: optional(b"failed")?,
            },
            good_image: text(b"good_image")?,
            candidate_image: optional(b"candidate_image")?,
            staged_boot: optional(b"staged_boot_id")?,
            approved: !checkpoint,
        };
        if record.encode().map_err(io::Error::other)?.as_bytes() != bytes {
            return Err(io::Error::other("Noncanonical userdata update state"));
        }
        Ok(record)
    }

    pub(crate) fn load(dir: &Directory, name: &CStr) -> io::Result<Option<Self>> {
        dir.optional_file(name, libc::O_RDONLY)?
            .map(|file| bounded_read(&file, 8191).and_then(|bytes| Self::decode(&bytes))).transpose()
    }

    pub(crate) fn save(&self, dir: &Directory, name: &CStr) -> io::Result<()> {
        let bytes = self.encode().map_err(io::Error::other)?;
        // The shared writer opens both the existing file and the stage by
        // descriptor. An interrupted stage is reused only if its descriptor is trusted.
        dir.optional_file(name, libc::O_RDONLY)?;
        let mut stage = name.to_bytes().to_vec();
        stage.extend_from_slice(b".new");
        let stage = CString::new(stage).map_err(io::Error::other)?;
        dir.write(name, &stage, bytes.as_bytes())?;
        if Self::load(dir, name)?.as_ref() != Some(self) {
            return Err(io::Error::other("Userdata state readback differs"));
        }
        Ok(())
    }

    fn good_matches(&self, current: Observation<'_>) -> bool {
        current.slot == self.policy.good && current.release == self.policy.good_release && current.image == self.good_image
    }

    fn trial_matches(&self, current: Observation<'_>) -> bool {
        self.policy.candidate.as_deref() == Some(current.release)
            && self.candidate_image.as_deref() == Some(current.image)
            && self.staged_boot.as_deref() != Some(current.boot)
    }

    pub(crate) fn booted_trial(&self, current: Observation<'_>) -> Result<bool, &'static str> {
        self.validate()?;
        require(valid_boot_id(current.boot), "Invalid fallback boot identity")?;
        if self.policy.phase != Phase::Trial {
            return Ok(false);
        }
        if current.slot == self.policy.good {
            require(self.good_matches(current), "Fallback baseline identity differs")?;
            return Ok(false);
        }
        require(self.trial_matches(current), "Fallback requires the booted, recorded alternating trial")?;
        Ok(true)
    }

    /// Identifies a candidate for the read-only pending-trial checks in staging.
    pub(super) fn is_same_boot_trial(&self, boot: &str, running: &str, candidate: &str) -> bool {
        self.policy.phase == Phase::Trial && self.approved && valid_boot_id(boot)
            && self.staged_boot.as_deref() == Some(boot) && self.policy.good_release == running
            && candidate != running && self.policy.candidate.as_deref() == Some(candidate)
    }

    pub(crate) fn awaiting_reboot(&self, current: Observation<'_>) -> Result<bool, &'static str> {
        self.validate()?;
        require(valid_boot_id(current.boot), "Invalid pending-trial boot identity")?;
        if self.policy.phase != Phase::Trial || current.slot != self.policy.good || self.staged_boot.as_deref() != Some(current.boot) {
            return Ok(false);
        }
        require(self.good_matches(current), "Pending-trial baseline identity differs")?;
        Ok(true)
    }

    pub(crate) fn accepting_trial(&self, current: Observation<'_>) -> Result<bool, &'static str> {
        if self.policy.phase != Phase::CurrentSlotTrial {
            return self.booted_trial(current);
        }
        self.validate()?;
        require(current.slot == self.policy.good && valid_boot_id(current.boot), "Current-slot acceptance identity differs")?;
        if current.release == self.policy.good_release {
            require(current.image == self.good_image, "Current-slot baseline Image differs")?;
            return Ok(false);
        }
        require(self.trial_matches(current), "Acceptance requires the booted, recorded current-slot trial")?;
        Ok(true)
    }

    pub(super) fn ordinary_trial(&self, current: Observation<'_>, image: &str) -> Result<Self, &'static str> {
        require(self.approved && self.booted_trial(current)?,
            "Ordinary continuation requires the protected alternating trial")?;
        require(digest(image) && image != current.image && image != self.good_image,
            "Ordinary continuation image differs from the expected trial transition")?;
        let mut pending = self.clone();
        pending.candidate_image = Some(image.to_owned());
        // The ordinary image must boot in a new session before normal acceptance.
        pending.staged_boot = Some(current.boot.to_owned());
        pending.validate()?;
        Ok(pending)
    }

    pub(crate) fn current_trial(&self, current: Observation<'_>, next_release: &str, next_image: &str) -> Result<Self, &'static str> {
        require(digest(current.image) && digest(next_image) && current.image != next_image && current.image == self.good_image,
            "Current boot bytes differ from the accepted baseline")?;
        require(valid_boot_id(current.boot), "Malformed current-slot staging boot identity")?;
        let mut next = self.clone();
        next.policy.stage_current(current.slot, current.release, next_release)?;
        next.candidate_image = Some(next_image.into());
        next.staged_boot = Some(current.boot.into());
        next.validate()?;
        Ok(next)
    }

    pub(crate) fn require_restore(&self, current: Observation<'_>, target_release: &str, target_image: &str) -> Result<(), &'static str> {
        self.validate()?;
        require(self.policy.phase == Phase::CurrentSlotTrial && current.slot == Slot::B && self.policy.good == Slot::B
            && self.policy.candidate.as_deref() == Some(current.release) && self.policy.good_release == target_release,
            "Restore requires the running current-slot trial and its accepted B release")?;
        require(digest(current.image) && digest(target_image) && current.image != target_image
            && self.candidate_image.as_deref() == Some(current.image) && self.good_image == target_image,
            "Restore images differ from the recorded trial and accepted baseline")?;
        require(valid_boot_id(current.boot) && self.staged_boot.as_deref() != Some(current.boot),
            "Restore requires a booted trial, not the staging boot")
    }

    fn discard_trial(&mut self) {
        self.policy.phase = Phase::Stable;
        self.policy.candidate = None;
        self.candidate_image = None;
        self.staged_boot = None;
    }

    pub(super) fn stage_inactive(
        &self, mode: Rollback, current: Observation<'_>, release: &str, image: &str, explicit: bool,
    ) -> Result<Self, &'static str> {
        require(self.good_matches(current), "Running boot bytes differ from the baseline")?;
        require(self.approved || mode != Rollback::Enforced, "Unapproved checkpoint requires off or permissive policy")?;
        require(digest(image) && valid_boot_id(current.boot), "Malformed candidate or staging boot identity")?;
        let mut next = self.clone();
        next.policy.stage(current.slot, current.release, release, mode.retry(explicit))?;
        next.candidate_image = Some(image.into());
        next.staged_boot = Some(current.boot.into());
        next.validate()?;
        Ok(next)
    }

    pub(super) fn replace_development_trial(
        &self, current: Observation<'_>, retained_image: &str, release: &str, image: &str,
    ) -> Result<Self, &'static str> {
        self.validate()?;
        require(current.slot == Slot::A && self.policy.good == Slot::B && self.policy.phase == Phase::Trial,
            "Replacement requires a running A trial with a recorded B baseline")?;
        require(current.release.ends_with("-unstable") && self.booted_trial(current)? && retained_image == self.good_image,
            "Running trial or retained B image differs from the protected record")?;
        require(release_token(release) && release.ends_with("-unstable") && release != current.release
            && self.policy.failed.as_deref() != Some(release) && self.policy.good_release != release
            && digest(image) && image != current.image && image != retained_image,
            "A distinct, nonfailed unstable candidate is required")?;
        let mut next = self.clone();
        next.policy.phase = Phase::Staging;
        next.policy.candidate = Some(release.into());
        next.candidate_image = Some(image.into());
        next.staged_boot = Some(current.boot.into());
        next.validate()?;
        Ok(next)
    }

    pub(super) fn after_health(prior: Option<&Self>, current: Observation<'_>) -> Result<Self, &'static str> {
        require(valid_boot_id(current.boot), "Invalid acceptance boot identity")?;
        let mut next = match prior {
            Some(saved) => saved.clone(),
            None => Self {
                policy: Update {
                    profile: Profile::Userdata, good: current.slot, good_release: current.release.into(),
                    phase: Phase::Stable, candidate: None, failed: None,
                },
                good_image: current.image.into(), candidate_image: None, staged_boot: None, approved: true,
            },
        };
        if next.accepting_trial(current)? {
            next.policy.accept(current.slot, current.release, true)?;
            next.approved = true;
            next.good_image = current.image.into();
        } else {
            require(next.good_matches(current), "Accepted baseline identity differs")?;
            if matches!(next.policy.phase, Phase::Trial | Phase::CurrentSlotTrial) {
                require(next.staged_boot.as_deref() != Some(current.boot), "Verified trial is awaiting a reboot")?;
                next.policy.returned(current.slot, current.release)?;
            }
        }
        next.discard_trial();
        next.validate()?;
        Ok(next)
    }

    pub(super) fn is_running_baseline(&self, current: Observation<'_>) -> bool {
        self.good_matches(current)
    }

    pub(crate) fn rotate(&self, mode: Rollback, current: Observation<'_>) -> Result<Self, &'static str> {
        require(mode == Rollback::Off, "Unaccepted checkpoint rotation requires rollback-off")?;
        require(self.booted_trial(current)?, "Rotation requires the booted matching alternating trial")?;
        let mut next = self.clone();
        next.policy.good = current.slot;
        next.policy.good_release = current.release.into();
        next.good_image = current.image.into();
        next.approved = false;
        next.discard_trial();
        next.validate()?;
        Ok(next)
    }

    pub(crate) fn interrupted_stage(&self, mode: Rollback, current: Observation<'_>) -> Result<Option<Self>, &'static str> {
        self.validate()?;
        if mode != Rollback::Off {
            return Ok(None);
        }
        let incomplete = matches!(self.policy.phase, Phase::Staging | Phase::Verified);
        let returned = self.policy.phase == Phase::Trial && current.slot == self.policy.good
            && valid_boot_id(current.boot) && self.staged_boot.as_deref() != Some(current.boot);
        if !incomplete && !returned {
            return Ok(None);
        }
        require(self.good_matches(current), "Interrupted stage requires the unchanged running baseline")?;
        let mut next = self.clone();
        if returned {
            next.policy.failed = next.policy.candidate.take();
        }
        next.discard_trial();
        next.validate()?;
        Ok(Some(next))
    }

    pub(crate) fn supersede(&self, current: Observation<'_>, replacement: &str) -> Result<Self, &'static str> {
        require(self.awaiting_reboot(current)?, "Only an unbooted trial in this boot can be superseded")?;
        require(release_token(replacement) && replacement != current.release
            && self.policy.candidate.as_deref() != Some(replacement) && self.policy.failed.as_deref() != Some(replacement),
            "Invalid replacement trial release")?;
        let mut next = self.clone();
        next.discard_trial();
        next.validate()?;
        Ok(next)
    }

    pub(crate) fn select_existing(
        &self,
        current: Observation<'_>,
        selected: Slot,
        target: Slot,
        target_release: &str,
        images: [&str; 2],
    ) -> Result<(Selection, Self), &'static str> {
        self.validate()?;
        require(release_token(target_release), "Target kernel release is invalid")?;
        let stable = self.policy.phase == Phase::Stable;
        require(stable || self.policy.phase == Phase::Trial,
            "Finish or recover the existing kernel transition before selecting a slot")?;
        require(images.iter().all(|image| digest(image)) && images[current.slot.index()] == current.image,
            "Invalid boot Image observations")?;
        require(images[self.policy.good.index()] == self.good_image, "Accepted rollback image differs from its recorded identity")?;
        if !stable {
            require(self.candidate_image.as_deref() == Some(images[self.policy.good.opposite().index()]),
                "Pending candidate image differs from its record")?;
        }

        let good_running = self.good_matches(current);
        require(good_running || self.booted_trial(current)?, "Running kernel does not match the recorded good kernel or trial")?;
        let awaiting = self.awaiting_reboot(current)?;
        require(!stable || selected == current.slot, "Stable approval and next boot selection disagree")?;
        if target == selected {
            let reviewed = if target == self.policy.good { Some(self.policy.good_release.as_str()) } else { self.policy.candidate.as_deref() };
            require(reviewed == Some(target_release), "Selected slot no longer contains the reviewed kernel")?;
            return Ok((Selection::Unchanged, self.clone()));
        }

        let mut next = self.clone();
        let selection = if stable {
            require(good_running && target == current.slot.opposite(), "Only the other verified slot can start a trial")?;
            next.policy.stage(current.slot, current.release, target_release, false)?;
            next.policy.verified()?;
            next.policy.arm()?;
            next.candidate_image = Some(images[target.index()].into());
            next.staged_boot = Some(current.boot.into());
            Selection::Trial
        } else {
            require(target == self.policy.good && target_release == self.policy.good_release,
                "A pending trial can only be retained or returned to its recorded accepted slot")?;
            if awaiting {
                next.discard_trial();
                Selection::CancelTrial
            } else if good_running {
                next.policy.returned(current.slot, current.release)?;
                next.discard_trial();
                Selection::ReturnToGood
            } else {
                Selection::Rollback
            }
        };
        next.validate()?;
        Ok((selection, next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    const GOOD: &str = "7.3.6-47-unstable";
    const NEXT: &str = "7.3.6-48-unstable";
    const GOOD_IMAGE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const NEXT_IMAGE: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const OLD_BOOT: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    const NEW_BOOT: &str = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";

    #[test]
    fn routes_only_the_identical_approved_same_boot_trial_to_pending_verification() {
        let current = Observation { slot: Slot::B, release: GOOD, image: GOOD_IMAGE, boot: OLD_BOOT };
        let base = baseline();
        assert!(!base.is_same_boot_trial(OLD_BOOT, GOOD, NEXT));
        let mut trial = base.stage_inactive(Rollback::Enforced, current, NEXT, NEXT_IMAGE, false).unwrap();
        assert!(!trial.is_same_boot_trial(OLD_BOOT, GOOD, NEXT));
        trial.policy.verified().unwrap();
        trial.policy.arm().unwrap();
        assert!(trial.is_same_boot_trial(OLD_BOOT, GOOD, NEXT));
        assert!(!trial.is_same_boot_trial(NEW_BOOT, GOOD, NEXT));
        assert!(!trial.is_same_boot_trial(OLD_BOOT, NEXT, NEXT));
        assert!(!trial.is_same_boot_trial(OLD_BOOT, GOOD, "7.3.6-49-unstable"));
        trial.approved = false;
        assert!(!trial.is_same_boot_trial(OLD_BOOT, GOOD, NEXT));
    }

    #[test]
    fn stages_only_the_matched_baseline_and_keeps_approval_policy_separate() {
        let current = Observation { slot: Slot::B, release: GOOD, image: GOOD_IMAGE, boot: OLD_BOOT };
        let mut saved = baseline();
        assert!(saved.stage_inactive(Rollback::Enforced, Observation { image: NEXT_IMAGE, ..current }, NEXT,
            NEXT_IMAGE, false).is_err());
        saved.approved = false;
        assert!(saved.stage_inactive(Rollback::Enforced, current, NEXT, NEXT_IMAGE, false).is_err());
        saved.policy.failed = Some(NEXT.into());
        assert!(saved.stage_inactive(Rollback::Off, current, NEXT, NEXT_IMAGE, false).is_err());
        let candidate = saved.stage_inactive(Rollback::Off, current, NEXT, NEXT_IMAGE, true).unwrap();
        assert_eq!(candidate.policy.phase, Phase::Staging);
        assert_eq!(candidate.good_image, GOOD_IMAGE);
        assert_eq!(candidate.candidate_image.as_deref(), Some(NEXT_IMAGE));
        assert!(!candidate.approved);
    }

    #[test]
    fn acceptance_keeps_an_unapproved_checkpoint_and_only_promotes_the_booted_trial() {
        let good = Observation { slot: Slot::B, release: GOOD, image: GOOD_IMAGE, boot: OLD_BOOT };
        let trial = Observation { slot: Slot::A, release: NEXT, image: NEXT_IMAGE, boot: NEW_BOOT };
        let saved = alternating();
        assert!(Record::after_health(Some(&saved), good).is_err());
        let returned = Record::after_health(Some(&saved), Observation { boot: NEW_BOOT, ..good }).unwrap();
        assert_eq!(returned.policy.failed.as_deref(), Some(NEXT));
        assert_eq!(returned.good_image, GOOD_IMAGE);
        let accepted = Record::after_health(Some(&saved), trial).unwrap();
        assert_eq!(accepted.policy.good, Slot::A);
        assert_eq!(accepted.good_image, NEXT_IMAGE);
        assert!(accepted.approved);
        let mut unapproved = baseline();
        unapproved.approved = false;
        assert_eq!(Record::after_health(Some(&unapproved), good).unwrap(), unapproved);
        assert!(Record::after_health(Some(&saved), Observation { image: GOOD_IMAGE, ..trial }).is_err());
    }

    #[test]
    fn ordinary_continuation_preserves_fallback_until_the_new_image_actually_boots() {
        const ORDINARY_BOOT: &str = "cccccccc-cccc-cccc-cccc-cccccccccccc";
        let normal = "c".repeat(64);
        for good in [Slot::A, Slot::B] {
            let mut saved = alternating();
            saved.policy.good = good;
            let trial = Observation { slot: good.opposite(), release: NEXT, image: NEXT_IMAGE, boot: NEW_BOOT };
            assert!(saved.ordinary_trial(Observation { boot: OLD_BOOT, ..trial }, &normal).is_err());
            assert!(saved.ordinary_trial(trial, NEXT_IMAGE).is_err());
            assert!(saved.ordinary_trial(trial, GOOD_IMAGE).is_err());
            let pending = saved.ordinary_trial(trial, &normal).unwrap();
            assert_eq!(pending.policy, saved.policy);
            assert_eq!(pending.good_image, GOOD_IMAGE);
            assert_eq!(pending.candidate_image.as_deref(), Some(normal.as_str()));
            assert!(Record::after_health(Some(&pending), trial).is_err());
            let rewritten = Observation { image: &normal, ..trial };
            assert!(Record::after_health(Some(&pending), rewritten).is_err());
            let rebooted = Observation { boot: ORDINARY_BOOT, ..rewritten };
            let accepted = Record::after_health(Some(&pending), rebooted).unwrap();
            assert_eq!(accepted.policy.good, trial.slot);
            assert_eq!(accepted.good_image, normal);
            let fallback = Observation { slot: good, release: GOOD, image: GOOD_IMAGE, boot: ORDINARY_BOOT };
            let returned = Record::after_health(Some(&pending), fallback).unwrap();
            assert_eq!(returned.policy.good, good);
            assert_eq!(returned.good_image, GOOD_IMAGE);
            assert_eq!(returned.policy.failed.as_deref(), Some(NEXT));
        }
    }

    #[test]
    fn replacement_preserves_the_b_baseline_and_requires_a_booted_a_trial() {
        let saved = alternating();
        let trial = Observation { slot: Slot::A, release: NEXT, image: NEXT_IMAGE, boot: NEW_BOOT };
        let release = "7.3.6-49-unstable";
        let digest = "c".repeat(64);
        assert!(saved.replace_development_trial(Observation { boot: OLD_BOOT, ..trial }, GOOD_IMAGE, release, &digest).is_err());
        assert!(saved.replace_development_trial(trial, NEXT_IMAGE, release, &digest).is_err());
        assert!(saved.replace_development_trial(trial, GOOD_IMAGE, NEXT, &digest).is_err());
        let replacement = saved.replace_development_trial(trial, GOOD_IMAGE, release, &digest).unwrap();
        assert_eq!(replacement.policy.phase, Phase::Staging);
        assert_eq!(replacement.policy.good, Slot::B);
        assert_eq!(replacement.good_image, GOOD_IMAGE);
        assert_eq!(replacement.candidate_image.as_deref(), Some(digest.as_str()));
    }

    fn baseline() -> Record {
        Record {
            policy: Update {
                profile: Profile::Userdata,
                good: Slot::B,
                good_release: GOOD.into(),
                phase: Phase::Stable,
                candidate: None,
                failed: None,
            },
            good_image: GOOD_IMAGE.into(),
            candidate_image: None,
            staged_boot: None,
            approved: true,
        }
    }

    fn alternating() -> Record {
        let mut record = baseline();
        record.policy.stage(Slot::B, GOOD, NEXT, false).unwrap();
        record.policy.verified().unwrap();
        record.policy.arm().unwrap();
        record.candidate_image = Some(NEXT_IMAGE.into());
        record.staged_boot = Some(OLD_BOOT.into());
        record
    }

    #[test]
    fn roundtrips_only_exact_approval_records_and_refuses_untrusted_pending_files() {
        let staged = alternating();
        let expected = format!(
            "format=1\ngood_slot=1\ngood_release={GOOD}\ngood_image={GOOD_IMAGE}\nphase=trial\ncandidate={NEXT}\ncandidate_image={NEXT_IMAGE}\nfailed=-\nstaged_boot_id={OLD_BOOT}\n",
        );
        assert_eq!(staged.encode().unwrap(), expected);
        assert_eq!(Record::decode(expected.as_bytes()).unwrap(), staged);
        assert!(Record::decode(expected.trim_end().as_bytes()).is_err());
        assert!(Record::decode(expected.replace("phase=trial", "phase=stable").as_bytes()).is_err());
        assert!(Record::decode(expected.replace(OLD_BOOT, &OLD_BOOT.to_ascii_uppercase()).as_bytes()).is_err());
        assert!(Record::decode(expected.replace("failed=-", "failed=-\nextra=1").as_bytes()).is_err());

        let scratch = Scratch::new();
        let dir = scratch.directory();
        let name = c"userdata-update.state";
        assert!(Record::load(&dir, name).unwrap().is_none());
        fs::write(scratch.0.join("outside"), b"keep").unwrap();
        symlink("outside", scratch.0.join("userdata-update.state.new")).unwrap();
        assert!(staged.save(&dir, name).is_err());
        assert_eq!(fs::read(scratch.0.join("outside")).unwrap(), b"keep");
        fs::remove_file(scratch.0.join("userdata-update.state.new")).unwrap();
        fs::write(scratch.0.join("userdata-update.state.new"), b"interrupted").unwrap();
        staged.save(&dir, name).unwrap();
        assert_eq!(Record::load(&dir, name).unwrap(), Some(staged));
    }

    #[test]
    fn uses_running_boot_identity_for_rotation_restore_and_interrupted_stage() {
        let staged = alternating();
        let good = Observation { slot: Slot::B, release: GOOD, image: GOOD_IMAGE, boot: OLD_BOOT };
        let trial = Observation { slot: Slot::A, release: NEXT, image: NEXT_IMAGE, boot: NEW_BOOT };
        assert_eq!(staged.awaiting_reboot(good), Ok(true));
        assert_eq!(staged.booted_trial(trial), Ok(true));
        assert!(staged.booted_trial(Observation { boot: OLD_BOOT, ..trial }).is_err());
        assert!(staged.interrupted_stage(Rollback::Off, good).unwrap().is_none());
        let returned = staged.interrupted_stage(Rollback::Off, Observation { boot: NEW_BOOT, ..good }).unwrap().unwrap();
        assert_eq!(returned.policy.failed.as_deref(), Some(NEXT));
        assert_eq!(returned.policy.phase, Phase::Stable);
        assert!(staged.supersede(good, NEXT).is_err());
        assert!(staged.supersede(good, "7.3.6-49-unstable").unwrap().policy.candidate.is_none());

        assert!(staged.rotate(Rollback::Enforced, trial).is_err());
        let rotated = staged.rotate(Rollback::Off, trial).unwrap();
        assert!(!rotated.approved);
        assert_eq!(rotated.policy.good, Slot::A);
        let encoded = rotated.encode().unwrap();
        assert!(encoded.starts_with("format=2\nbaseline_approved=0\n"));
        assert_eq!(Record::decode(encoded.as_bytes()).unwrap(), rotated);

        let in_place = baseline().current_trial(good, NEXT, NEXT_IMAGE).unwrap();
        let active = Observation { slot: Slot::B, ..trial };
        assert!(in_place.require_restore(Observation { boot: OLD_BOOT, ..active }, GOOD, GOOD_IMAGE).is_err());
        assert_eq!(in_place.accepting_trial(active), Ok(true));
        assert_eq!(in_place.require_restore(active, GOOD, GOOD_IMAGE), Ok(()));
        let mut unapproved = in_place;
        unapproved.approved = false;
        assert!(unapproved.encode().is_err());
    }

    #[test]
    fn selects_reviewed_slots_and_distinguishes_cancellation_from_failed_boot() {
        let images = [NEXT_IMAGE, GOOD_IMAGE];
        let good = Observation { slot: Slot::B, release: GOOD, image: GOOD_IMAGE, boot: OLD_BOOT };
        let trial = Observation { slot: Slot::A, release: NEXT, image: NEXT_IMAGE, boot: NEW_BOOT };
        let stable = baseline();
        assert_eq!(stable.select_existing(good, Slot::B, Slot::B, GOOD, images),
            Ok((Selection::Unchanged, stable.clone())));
        assert!(stable.select_existing(good, Slot::A, Slot::B, GOOD, images).is_err());
        assert!(stable.select_existing(good, Slot::B, Slot::B, NEXT, images).is_err());
        let (kind, staged) = stable.select_existing(good, Slot::B, Slot::A, NEXT, images).unwrap();
        assert_eq!(kind, Selection::Trial);
        assert_eq!(staged, alternating());
        assert_eq!(staged.select_existing(good, Slot::A, Slot::B, GOOD, images),
            Ok((Selection::CancelTrial, stable)));
        let (kind, returned) = staged.select_existing(
            Observation { boot: NEW_BOOT, ..good }, Slot::A, Slot::B, GOOD, images,
        ).unwrap();
        assert_eq!(kind, Selection::ReturnToGood);
        assert_eq!(returned.policy.failed.as_deref(), Some(NEXT));
        assert!(returned.staged_boot.is_none() && returned.candidate_image.is_none());
        assert!(returned.select_existing(good, Slot::B, Slot::A, NEXT, images).is_err());
        assert_eq!(staged.select_existing(trial, Slot::A, Slot::B, GOOD, images),
            Ok((Selection::Rollback, staged.clone())));
        assert!(staged.select_existing(
            Observation { boot: OLD_BOOT, ..trial }, Slot::A, Slot::B, GOOD, images,
        ).is_err());
        assert!(staged.select_existing(good, Slot::A, Slot::B, GOOD, [GOOD_IMAGE; 2]).is_err());
    }
}
