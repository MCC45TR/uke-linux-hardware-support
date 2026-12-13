// SPDX-License-Identifier: MIT
// Canonical super-root boot policy from the retained super-profile.hpp.

const ROOT: &str = "senemos.root=userdata";
const SUPER: &str = "senemos.super=seed4-v1";
const VRR: &str = "msm.o82_vrr_test_min_hz=30";
const SLOT_A: &str = "androidboot.slot_suffix=_a";
const SLOT_B: &str = "androidboot.slot_suffix=_b";
const BOOT_TRIAL: &str = "senemos.boot_trial=";
const DESCRIPTOR: &[u8] = b"super-root-v1;role=rescue;root=dm-uke-rescue;readonly;noresume;seed=4GiB";
const BOOT_TRIAL_DESCRIPTOR: &[u8] = b"boot-trial-v1;userdata;slot-uuid;gunyah-watchdog";

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Profile {
    userdata: bool,
    super_root: bool,
    vrr: bool,
    slot: Option<bool>,
    trial: Option<String>,
}

impl Profile {
    pub(super) fn format(&self) -> String {
        if !self.userdata {
            return String::new();
        }
        let mut text = ROOT.to_owned();
        for argument in [
            self.super_root.then_some(SUPER),
            self.vrr.then_some(VRR),
            self.slot.map(|b| if b { SLOT_B } else { SLOT_A }),
        ].into_iter().flatten() {
            text.push(' ');
            text.push_str(argument);
        }
        if let Some(trial) = &self.trial {
            text.push(' ');
            text.push_str(BOOT_TRIAL);
            text.push_str(trial);
        }
        text
    }

    pub(super) fn parse(command: &[u8]) -> Result<Self, &'static str> {
        if command.len() >= 1536 || command.contains(&0) {
            return Err("Invalid boot command length");
        }
        if command.is_empty() {
            return Ok(Self::default());
        }
        let command = std::str::from_utf8(command).map_err(|_| "Unexpected boot command line")?;
        let mut arguments = command.split_ascii_whitespace();
        if arguments.next() != Some(ROOT) {
            return Err("Unexpected boot root selector");
        }
        let mut profile = Self { userdata: true, ..Self::default() };
        for argument in arguments {
            match argument {
                SUPER if !profile.super_root => profile.super_root = true,
                VRR if !profile.vrr => profile.vrr = true,
                SLOT_A | SLOT_B if profile.slot.is_none() => profile.slot = Some(argument == SLOT_B),
                SUPER => return Err("Duplicate super profile"),
                VRR => return Err("Duplicate VRR selector"),
                SLOT_A | SLOT_B => return Err("Duplicate boot slot annotation"),
                _ => {
                    let trial = argument.strip_prefix(BOOT_TRIAL)
                        .filter(|trial| valid_boot_id(trial))
                        .filter(|_| profile.slot.is_some() && profile.trial.is_none())
                        .ok_or("Unexpected boot command line")?;
                    profile.trial = Some(trial.to_owned());
                }
            }
        }
        if profile.format() != command {
            return Err("Noncanonical boot command line");
        }
        Ok(profile)
    }

    pub(super) fn admit(&self, kernel: &[u8]) -> Result<(), &'static str> {
        if (self.super_root || self.slot.is_some()) && !capable(kernel) {
            return Err("Kernel lacks the exact unique aligned seed4 boot capability");
        }
        if self.trial.is_some() && !has_note(kernel, 4, BOOT_TRIAL_DESCRIPTOR) {
            return Err("Kernel lacks the exact unique aligned userdata boot trial capability");
        }
        Ok(())
    }

    #[cfg(feature = "backend")]
    pub(super) fn userdata(&self) -> bool {
        self.userdata
    }

    #[cfg(feature = "backend")]
    pub(super) fn super_root(&self) -> bool {
        self.super_root
    }

    #[cfg(feature = "backend")]
    pub(super) fn annotate(&mut self, second_slot: bool) -> Result<(), &'static str> {
        if self.trial.is_some() {
            self.slot_matches(second_slot)?;
        }
        self.slot = Some(second_slot);
        Ok(())
    }

    #[cfg(feature = "backend")]
    pub(super) fn take_trial(&mut self) -> Option<String> {
        self.trial.take()
    }

    #[cfg(feature = "backend")]
    pub(super) fn vrr(&self) -> bool {
        self.vrr
    }

    #[cfg(feature = "backend")]
    pub(super) fn slot_matches(&self, second_slot: bool) -> Result<(), &'static str> {
        if self.slot.is_some_and(|slot| slot != second_slot) {
            return Err("Boot slot annotation differs from its physical destination");
        }
        Ok(())
    }
}

pub(crate) fn valid_boot_id(value: &str) -> bool {
    value.len() == 36 && value.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
        }
    })
}

#[cfg(test)]
pub(super) fn capability_note() -> Vec<u8> {
    elf_note(3, DESCRIPTOR)
}

fn elf_note(kind: u8, descriptor: &[u8]) -> Vec<u8> {
    let mut note = vec![4, 0, 0, 0, (descriptor.len() + 1) as u8, 0, 0, 0, kind, 0x45, 0x4b, 0x55, b'U', b'K', b'E', 0];
    note.extend_from_slice(descriptor);
    note.push(0);
    note.resize(note.len().next_multiple_of(4), 0);
    note
}

#[cfg(all(test, feature = "backend"))]
pub(super) fn test_trial_note() -> Vec<u8> {
    elf_note(4, BOOT_TRIAL_DESCRIPTOR)
}

pub(super) fn capable(kernel: &[u8]) -> bool {
    has_note(kernel, 3, DESCRIPTOR)
}

fn has_note(kernel: &[u8], kind: u8, descriptor: &[u8]) -> bool {
    let note = elf_note(kind, descriptor);
    let found = kernel.windows(note.len()).position(|bytes| bytes == note.as_slice());
    let Some(offset) = found.filter(|offset| offset % 4 == 0) else { return false };
    let mut texts = kernel.windows(descriptor.len()).enumerate()
        .filter(|(_, bytes)| *bytes == descriptor);
    texts.next().is_some_and(|(position, _)| position == offset + 16) && texts.next().is_none()
}

#[cfg(feature = "backend")]
pub(super) fn userdata_wrapper(
    kernel: &[u8],
    filesystem: crate::install_profile::Filesystem,
    root_selector: Option<&str>,
    vrr: bool,
    super_root: bool,
    slot: Option<bool>,
) -> Result<Profile, &'static str> {
    use crate::install_profile::Filesystem::F2fs;
    use super::transaction::require;

    let version2 = root_selector == Some("uke-elfnote-v2");
    if vrr || filesystem != F2fs || version2 {
        require(version2 || root_selector == Some("uke-elfnote-v1"),
            "Signed manifest lacks the userdata root-selector capability")?;
        require(filesystem == F2fs || version2, "This kernel cannot boot the installed userdata filesystem")?;
        let note = root_selector_note(version2);
        let mut matches = kernel.windows(note.len()).enumerate()
            .filter_map(|(offset, bytes)| (bytes == note.as_slice()).then_some(offset));
        require(matches.next().is_some_and(|offset| offset % 4 == 0) && matches.next().is_none(),
            "Kernel lacks a unique aligned userdata root-selector capability note")?;
    }

    let slot = slot.filter(|_| capable(kernel));
    let profile = Profile { userdata: true, super_root, vrr, slot, trial: None };
    profile.admit(kernel)?;
    Ok(profile)
}

#[cfg(feature = "backend")]
fn root_selector_note(version2: bool) -> Vec<u8> {
    const V1: &[u8] = b"root-selector-v1;userdata=f2fs;slot=a,b;vrr-min=0,30";
    const V2: &[u8] = b"root-selector-v2;userdata=f2fs,ext4,xfs,btrfs;slot=a,b;vrr-min=0,30";
    let descriptor = if version2 { V2 } else { V1 };
    elf_note(1, descriptor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_canonical_profiles_with_a_unique_aligned_capability() {
        let command = b"senemos.root=userdata senemos.super=seed4-v1 msm.o82_vrr_test_min_hz=30 androidboot.slot_suffix=_b";
        let profile = Profile::parse(command).unwrap();
        assert!(profile.super_root && profile.vrr && profile.slot == Some(true));
        assert!(Profile::parse(b"senemos.root=userdata androidboot.slot_suffix=_a senemos.super=seed4-v1").is_err());
        assert!(Profile::parse(b"senemos.root=userdata  senemos.super=seed4-v1").is_err());
        assert!(Profile::parse(b"senemos.root=userdata androidboot.slot_suffix=_a androidboot.slot_suffix=_a").is_err());
        let note = capability_note();
        let mut kernel = vec![0; 96];
        kernel.extend_from_slice(&note);
        assert_eq!(profile.admit(&kernel), Ok(()));
        kernel.extend_from_slice(DESCRIPTOR);
        assert!(profile.admit(&kernel).is_err());
        assert!(profile.admit(&[&[0u8][..], note.as_slice()].concat()).is_err());
        assert!(Profile::parse(b"senemos.root=userdata").unwrap().admit(&[]).is_ok());
    }

    #[cfg(feature = "backend")]
    #[test]
    fn preserves_old_f2fs_wrappers_and_requires_unique_v2_for_btrfs() {
        use crate::install_profile::Filesystem::{Btrfs, F2fs};
        let v2 = Some("uke-elfnote-v2");
        let legacy = userdata_wrapper(&[], F2fs, None, false, false, Some(true)).unwrap();
        assert_eq!(legacy.format(), ROOT);
        assert!(userdata_wrapper(&[], F2fs, None, true, false, None).is_err());
        assert!(userdata_wrapper(&root_selector_note(false), Btrfs, Some("uke-elfnote-v1"), false, false, None).is_err());
        let mut kernel = root_selector_note(true);
        assert!(userdata_wrapper(&kernel, Btrfs, v2, true, true, Some(true)).is_err());
        kernel.extend(capability_note());
        let profile = userdata_wrapper(&kernel, Btrfs, v2, true, true, Some(true)).unwrap();
        assert_eq!(profile.format(), format!("{ROOT} {SUPER} {VRR} {SLOT_B}"));
        assert!(userdata_wrapper(&[&[0][..], &kernel].concat(), F2fs, v2, false, false, None).is_err());
        kernel.extend(root_selector_note(true));
        assert!(userdata_wrapper(&kernel, F2fs, v2, false, false, None).is_err());
    }
}
