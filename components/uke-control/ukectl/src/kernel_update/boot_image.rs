// SPDX-License-Identifier: MIT
// Strict Android v4 image admission from Uke's retained kernel-update.cpp.

use super::boot_profile::Profile;

pub const BOOT_CAPACITY: usize = 96 * 1024 * 1024;
pub(super) const HEADER_PAGE: usize = 4096;
const COMMAND_LINE: usize = 44;
const V4_SIGNATURE_SIZE: usize = 1580;

fn require(condition: bool, reason: &'static str) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(reason)
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("validated boot image field"))
}

fn wide(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("validated ARM64 image field"))
}

fn zeroes(bytes: &[u8]) -> bool {
    bytes.iter().all(|&byte| byte == 0)
}

pub fn kernel(image: &[u8]) -> Result<&[u8], &'static str> {
    inspect(image).map(|(kernel, _)| kernel)
}

pub(super) fn inspect(image: &[u8]) -> Result<(&[u8], Profile), &'static str> {
    require(image.len() == BOOT_CAPACITY && image.starts_with(b"ANDROID!"), "Expected complete 96 MiB Android boot image")?;
    validate_payload(image)
}

fn header_profile(image: &[u8]) -> Result<Profile, &'static str> {
    require(image.len() >= HEADER_PAGE && image.starts_with(b"ANDROID!"), "Missing Android boot header")?;
    require(word(image, 40) == 4 && word(image, 20) == 1584 && word(image, 12) == 0 && word(image, V4_SIGNATURE_SIZE) == 0,
        "Only kernel-only boot v4 is supported")?;
    require(zeroes(&image[24..40]), "Reserved boot fields changed")?;
    let command = &image[COMMAND_LINE..V4_SIGNATURE_SIZE];
    let length = command.iter().position(|&byte| byte == 0).ok_or("Unterminated boot command line")?;
    let profile = Profile::parse(&command[..length])?;
    require(zeroes(&image[COMMAND_LINE + length..HEADER_PAGE]), "Unexpected boot header data")?;
    Ok(profile)
}

fn validate_payload(image: &[u8]) -> Result<(&[u8], Profile), &'static str> {
    let profile = header_profile(image)?;
    let length = word(image, 8) as usize;
    require((64..=image.len() - HEADER_PAGE).contains(&length), "Invalid kernel length")?;
    let (kernel, padding) = image[HEADER_PAGE..].split_at(length);
    let declared_length = wide(kernel, 16);
    require(kernel.starts_with(b"MZ") && word(kernel, 56) == 0x644d_5241
        && wide(kernel, 24) & !14 == 0 && wide(kernel, 8) <= 0x20_0000
        && (length as u64..=1024 * 1024 * 1024).contains(&declared_length),
        "Supported little-endian ARM64 EFI Image required")?;
    require(zeroes(&kernel[32..56]), "Reserved ARM64 header fields changed")?;
    let pe = word(kernel, 60) as usize;
    require((64..=length - 24).contains(&pe) && word(kernel, pe) == 0x4550 && kernel[pe + 4..pe + 6] == [0x64, 0xaa],
        "ARM64 EFI PE header required")?;
    require(zeroes(padding), "Unexpected AVB/signature/trailing payload")?;
    profile.admit(kernel)?;
    Ok((kernel, profile))
}

#[cfg(feature = "backend")]
pub(crate) fn annotate_slot(image: &mut [u8], slot: super::transaction::Slot) -> Result<(), &'static str> {
    use super::transaction::Slot;

    let (payload, mut profile) = inspect(image)?;
    require(profile.userdata(), "Slot annotation requires a userdata boot profile")?;
    profile.annotate(slot == Slot::B)?;
    profile.admit(payload)?;
    let length = payload.len();
    // Changing only this header sub-slice leaves the embedded Image untouched.
    set_command(image, &profile);
    require(kernel(image)?.len() == length, "Slot annotation changed the package Image")
}

#[cfg(feature = "backend")]
pub(super) fn derive_slot_file(
    input: &std::path::Path, output: &std::path::Path, slot: super::transaction::Slot,
) -> Result<(), String> {
    use std::io::Write;
    use crate::install_profile::stored::Directory;
    use super::{boot_write, bundle};

    require(unsafe { libc::geteuid() } == 0, "Root privileges are required")?;
    let parent = output.parent().ok_or("Missing output directory")?;
    let name = output.file_name().ok_or("Missing output file name")?;
    let name = std::ffi::CString::new(name.as_encoded_bytes()).map_err(|error| error.to_string())?;
    let dir = Directory::open(parent, false).map_err(|error| error.to_string())?;
    require(dir.optional_file(&name, libc::O_RDONLY).map_err(|error| error.to_string())?.is_none(),
        "Derived boot output already exists")?;
    let image = bundle::trusted_file(input).map_err(|error| error.to_string())?;
    let mut image = bundle::trusted_bytes(image, BOOT_CAPACITY)?;
    annotate_slot(&mut image, slot)?;
    let pending = dir.temporary(".derived-slot-").map_err(|error| error.to_string())?;
    pending.file().write_all(&image).map_err(|error| error.to_string())?;
    pending.commit_once(&name).map_err(|error| error.to_string())?;
    let written = dir.file(&name, libc::O_RDONLY).map_err(|error| error.to_string())?;
    require(written.metadata().is_ok_and(|stat| stat.len() == image.len() as u64)
        && boot_write::matches(&written, &image).unwrap_or(false), "Derived boot file readback differs")?;
    println!("Slot-specific boot file verified; kernel Image preserved; no device operation");
    Ok(())
}

#[cfg(feature = "backend")]
fn set_command(image: &mut [u8], profile: &Profile) {
    let command = profile.format();
    let field = &mut image[COMMAND_LINE..V4_SIGNATURE_SIZE];
    field.fill(0);
    field[..command.len()].copy_from_slice(command.as_bytes());
}

#[cfg(feature = "backend")]
pub(super) fn prepare_userdata(
    image: &mut [u8],
    filesystem: crate::install_profile::Filesystem,
    root_selector: Option<&str>,
    vrr: bool,
    super_root: bool,
    slot: Option<super::transaction::Slot>,
) -> Result<(), &'static str> {
    let profile = userdata_profile(image, filesystem, root_selector, vrr, super_root, slot)?;
    set_command(image, &profile);
    Ok(())
}

#[cfg(feature = "backend")]
pub(super) fn verify_userdata_wrapper(
    signed: &[u8],
    installed: &[u8],
    filesystem: crate::install_profile::Filesystem,
    root_selector: Option<&str>,
    vrr: bool,
    target: super::transaction::Slot,
) -> Result<(), &'static str> {
    let (_, profile) = inspect(installed)?;
    profile.slot_matches(target == super::transaction::Slot::B)?;
    let expected = userdata_profile(signed, filesystem, root_selector, vrr, profile.super_root(), Some(target))?;
    require(profile == expected && signed[..COMMAND_LINE] == installed[..COMMAND_LINE]
        && signed[V4_SIGNATURE_SIZE..] == installed[V4_SIGNATURE_SIZE..],
        "Target boot wrapper does not match the installed signed userdata bundle")
}

#[cfg(feature = "backend")]
pub(super) fn ordinary_header_after_trial(
    signed: &[u8],
    installed: &[u8],
    filesystem: crate::install_profile::Filesystem,
    root_selector: Option<&str>,
    target: super::transaction::Slot,
    cmdline: &str,
) -> Result<Option<[u8; HEADER_PAGE]>, &'static str> {
    use super::transaction::Slot;

    let mut profile = header_profile(installed)?;
    profile.slot_matches(target == Slot::B)?;
    let mut tokens = cmdline.split_ascii_whitespace()
        .filter_map(|token| token.strip_prefix("gunyah_wdt.boot_trial="));
    let token = tokens.next();
    let Some(trial) = profile.take_trial() else {
        require(token.is_none(), "Running watchdog arguments do not match the ordinary boot image")?;
        return Ok(None);
    };
    inspect(installed)?;
    let slot = if target == Slot::A { "a" } else { "b" };
    let running_trial = token.and_then(|token| token.split_once('/'));
    require(running_trial == Some((slot, trial.as_str())) && tokens.next().is_none(),
        "Running watchdog trial identity differs from the installed boot header")?;
    require(super::slot::current(cmdline)? == target
        && super::slot::super_requested(cmdline)? == profile.super_root(),
        "Running slot or root policy differs from the installed trial")?;
    let expected = userdata_profile(signed, filesystem, root_selector, profile.vrr(), profile.super_root(), Some(target))?;
    require(profile == expected && signed[..COMMAND_LINE] == installed[..COMMAND_LINE]
        && signed[V4_SIGNATURE_SIZE..] == installed[V4_SIGNATURE_SIZE..],
        "Trial boot wrapper does not match the installed signed userdata bundle")?;

    let mut header = [0; HEADER_PAGE];
    header.copy_from_slice(&installed[..HEADER_PAGE]);
    set_command(&mut header, &expected);
    Ok(Some(header))
}

#[cfg(feature = "backend")]
fn userdata_profile(
    image: &[u8],
    filesystem: crate::install_profile::Filesystem,
    root_selector: Option<&str>,
    vrr: bool,
    super_root: bool,
    slot: Option<super::transaction::Slot>,
) -> Result<Profile, &'static str> {
    let (payload, stored) = inspect(image)?;
    require(stored.format() == "senemos.root=userdata", "Canonical installed userdata wrapper required")?;
    super::boot_profile::userdata_wrapper(payload, filesystem, root_selector, vrr, super_root,
        slot.map(|slot| slot == super::transaction::Slot::B))
}

#[cfg(feature = "backend")]
pub(super) fn check_userdata_wrapper(
    image: &[u8], filesystem: crate::install_profile::Filesystem, root_selector: Option<&str>, vrr: bool, super_root: bool,
) -> Result<(), &'static str> {
    userdata_profile(image, filesystem, root_selector, vrr, super_root, None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(image: &mut [u8], offset: usize, value: u32) {
        image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn verifies_kernel_header_and_rejects_reserved_and_trailing_fields() {
        let mut fixture = [0; HEADER_PAGE + 128];
        fixture[..8].copy_from_slice(b"ANDROID!");
        put(&mut fixture, 8, 96);
        put(&mut fixture, 20, 1584);
        put(&mut fixture, 40, 4);
        let sample = &mut fixture[HEADER_PAGE..];
        sample[..2].copy_from_slice(b"MZ");
        put(sample, 16, 96);
        put(sample, 56, 0x644d_5241);
        put(sample, 60, 64);
        put(sample, 64, 0x4550);
        sample[68..70].copy_from_slice(&[0x64, 0xaa]);
        assert_eq!(validate_payload(&fixture).unwrap().0.len(), 96);
        assert_eq!(kernel(&fixture), Err("Expected complete 96 MiB Android boot image"));

        fixture[24] = 1;
        assert_eq!(validate_payload(&fixture).unwrap_err(), "Reserved boot fields changed");
        fixture[24] = 0;
        fixture[COMMAND_LINE + 1] = 1;
        assert_eq!(validate_payload(&fixture).unwrap_err(), "Unexpected boot header data");
        fixture[COMMAND_LINE + 1] = 0;
        fixture[HEADER_PAGE + 32] = 1;
        assert_eq!(validate_payload(&fixture).unwrap_err(), "Reserved ARM64 header fields changed");
        fixture[HEADER_PAGE + 32] = 0;
        fixture[HEADER_PAGE + 68] = 0;
        assert_eq!(validate_payload(&fixture).unwrap_err(), "ARM64 EFI PE header required");
        fixture[HEADER_PAGE + 68] = 0x64;
        fixture[HEADER_PAGE + 96] = 1;
        assert_eq!(validate_payload(&fixture).unwrap_err(), "Unexpected AVB/signature/trailing payload");
    }

    #[cfg(feature = "backend")]
    fn userdata_image(trial_capable: bool) -> Vec<u8> {
        use super::super::boot_profile::{capability_note, test_trial_note};

        let mut image = vec![0; BOOT_CAPACITY];
        image[..8].copy_from_slice(b"ANDROID!");
        put(&mut image, 8, 320);
        put(&mut image, 20, 1584);
        put(&mut image, 40, 4);
        let command = b"senemos.root=userdata";
        image[COMMAND_LINE..COMMAND_LINE + command.len()].copy_from_slice(command);
        let sample = &mut image[HEADER_PAGE..HEADER_PAGE + 320];
        sample[..2].copy_from_slice(b"MZ");
        put(sample, 16, 320);
        put(sample, 56, 0x644d_5241);
        put(sample, 60, 64);
        put(sample, 64, 0x4550);
        sample[68..70].copy_from_slice(&[0x64, 0xaa]);
        let note = capability_note();
        sample[96..96 + note.len()].copy_from_slice(&note);
        if trial_capable {
            let trial = test_trial_note();
            sample[192..192 + trial.len()].copy_from_slice(&trial);
        }
        image
    }

    #[cfg(feature = "backend")]
    #[test]
    fn annotation_changes_only_the_command_line_and_refuses_wrong_slot() {
        use crate::{install_profile::Filesystem::F2fs, kernel_update::transaction::Slot};

        let mut image = userdata_image(false);
        let original = kernel(&image).unwrap().to_vec();
        let mut installed = image.clone();
        prepare_userdata(&mut installed, F2fs, None, false, false, Some(Slot::B)).unwrap();
        verify_userdata_wrapper(&image, &installed, F2fs, None, false, Slot::B).unwrap();
        assert!(verify_userdata_wrapper(&image, &installed, F2fs, None, false, Slot::A).is_err());
        installed[16] ^= 1;
        assert!(verify_userdata_wrapper(&image, &installed, F2fs, None, false, Slot::B).is_err());
        installed[16] ^= 1;
        annotate_slot(&mut image, Slot::B).unwrap();
        assert_eq!(image, installed);
        let (payload, profile) = inspect(&installed).unwrap();
        assert_eq!(payload, original);
        assert!(profile.slot_matches(false).is_err());
        assert!(profile.slot_matches(true).is_ok());
        assert!(profile.format().ends_with(" androidboot.slot_suffix=_b"));
    }

    #[cfg(feature = "backend")]
    #[test]
    fn reconstructs_the_signed_ordinary_header_in_both_trial_slots() {
        use crate::{install_profile::Filesystem::F2fs, kernel_update::transaction::Slot};

        const ID: &str = "25fe6520-5c76-4ee4-8695-aed198b8fa99";
        let signed = userdata_image(true);
        let mut installed = signed.clone();
        for (slot, suffix) in [(Slot::A, "a"), (Slot::B, "b")] {
            installed[..HEADER_PAGE].copy_from_slice(&signed[..HEADER_PAGE]);
            prepare_userdata(&mut installed, F2fs, None, false, false, Some(slot)).unwrap();
            let expected = installed[..HEADER_PAGE].to_vec();
            let cmdline = format!("root=PARTLABEL=userdata rw androidboot.slot_suffix=_{suffix}");
            assert_eq!(ordinary_header_after_trial(&signed, &installed, F2fs, None, slot, &cmdline), Ok(None));
            let wrapper = format!("senemos.root=userdata androidboot.slot_suffix=_{suffix} senemos.boot_trial={ID}");
            set_command(&mut installed, &Profile::parse(wrapper.as_bytes()).unwrap());
            let trial = format!("{cmdline} gunyah_wdt.boot_trial={suffix}/{ID}");
            let check = |argument: &str| ordinary_header_after_trial(&signed, &installed, F2fs, None, slot, argument);
            assert_eq!(check(&trial).unwrap().unwrap().as_slice(), expected.as_slice());
            assert!(check(&cmdline).is_err());
            assert!(check(&format!("{trial} gunyah_wdt.boot_trial={suffix}/{ID}")).is_err());
            assert!(check(&trial.replace(ID, "eeeeeeee-eeee-eeee-eeee-eeeeeeeeeeee")).is_err());
            let wrong_slot = if slot == Slot::A { "b" } else { "a" };
            assert!(check(&format!("{cmdline} gunyah_wdt.boot_trial={wrong_slot}/{ID}")).is_err());
            assert!(annotate_slot(&mut installed, slot.opposite()).is_err());
            installed[16] ^= 1;
            assert!(ordinary_header_after_trial(&signed, &installed, F2fs, None, slot, &trial).is_err());
            installed[16] ^= 1;
            installed[HEADER_PAGE + 319] ^= 1;
            assert!(ordinary_header_after_trial(&signed, &installed, F2fs, None, slot, &trial).is_err());
            installed[HEADER_PAGE + 319] ^= 1;
        }
        drop(installed);
        drop(signed);

        let mut unsupported = userdata_image(false);
        let wrapper = format!("senemos.root=userdata androidboot.slot_suffix=_a senemos.boot_trial={ID}");
        set_command(&mut unsupported, &Profile::parse(wrapper.as_bytes()).unwrap());
        assert!(kernel(&unsupported).is_err());
        assert!(Profile::parse(format!("senemos.root=userdata senemos.boot_trial={ID}").as_bytes()).is_err());
    }
}
