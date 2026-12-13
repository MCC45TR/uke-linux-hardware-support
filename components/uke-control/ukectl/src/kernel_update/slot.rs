// SPDX-License-Identifier: MIT
// Running slot identification and super-root checks from the retained updater.

use super::boot_image::inspect;
use super::transaction::{require, Slot};

const BOOT_SLOT: &str = "androidboot.slot_suffix";
const SUFFIX: &str = "androidboot.slot_suffix=";

fn parse_suffix(value: &str) -> Result<Slot, &'static str> {
    match value {
        "_a" => Ok(Slot::A),
        "_b" => Ok(Slot::B),
        _ => Err("Malformed current boot slot"),
    }
}

pub(crate) fn current(cmdline: &str) -> Result<Slot, &'static str> {
    let mut slots = cmdline.split_ascii_whitespace().filter_map(|token| token.strip_prefix(SUFFIX));
    let slot = parse_suffix(slots.next().ok_or("Bootloader-provided current slot required; active is not necessarily current")?)?;
    require(slots.next().is_none(), "Duplicate current boot slot")?;
    Ok(slot)
}

pub(super) fn shared_current(cmdline: &str, bootconfig: &str) -> Result<Slot, &'static str> {
    let cmdline_slot = cmdline.split_ascii_whitespace().any(|token| token.starts_with(SUFFIX))
        .then(|| current(cmdline)).transpose()?;
    let mut config_slot = None;
    for line in bootconfig.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim_ascii() != BOOT_SLOT { continue; }
        require(config_slot.is_none(), "Duplicate current boot slot in bootconfig")?;
        let value = value.trim_ascii();
        let value = value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value);
        config_slot = Some(parse_suffix(value)?);
    }
    if let (Some(command), Some(config)) = (cmdline_slot, config_slot) {
        require(command == config, "Bootloader slot differs between cmdline and bootconfig")?;
    }
    cmdline_slot.or(config_slot).ok_or("Current shared slot requires an Android bootloader observation")
}

fn choose(cmdline: &str, matching: [bool; 2]) -> Result<Slot, &'static str> {
    if cmdline.contains(SUFFIX) {
        let slot = current(cmdline)?;
        require(matching[slot.index()], "Bootloader slot differs from the running package Image")?;
        return Ok(slot);
    }
    match matching {
        [true, false] => Ok(Slot::A),
        [false, true] => Ok(Slot::B),
        _ => Err("Current slot requires a unique matching running Image; active-slot guessing refused"),
    }
}

pub(crate) fn identify(cmdline: &str, images: [&[u8]; 2], running: &[u8]) -> Result<Slot, &'static str> {
    let mut matching = [false, false];
    for (index, image) in images.into_iter().enumerate() {
        if let Ok((kernel, profile)) = inspect(image) {
            profile.slot_matches(index == Slot::B.index())?;
            matching[index] = profile.userdata() && kernel == running;
        }
    }
    choose(cmdline, matching)
}

pub(crate) fn super_requested(cmdline: &str) -> Result<bool, &'static str> {
    require(cmdline.len() <= 8192 && !cmdline.contains('\0'), "Invalid running command line")?;
    let mut super_root = false;
    let mut roots = 0;
    let mut root = "";
    let mut roles = 0;
    let mut rw = 0;
    let mut ro = 0;
    for argument in cmdline.split_ascii_whitespace() {
        if argument.starts_with("senemos.super=") {
            require(argument == "senemos.super=seed4-v1" && !super_root, "Unknown or duplicate running super profile")?;
            super_root = true;
        } else if argument.starts_with("senemos.role=") {
            roles += 1;
        } else if argument.starts_with("root=") {
            roots += 1;
            root = argument;
        } else if argument == "rw" {
            rw += 1;
        } else if argument == "ro" {
            ro += 1;
        }
    }
    if super_root {
        require(roots == 1 && root == "root=PARTLABEL=userdata" && rw == 1 && ro == 0 && roles == 0,
            "Super profile is not a writable normal userdata boot")?;
    }
    Ok(super_root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusts_only_a_matching_bootloader_slot_or_unique_running_package_image() {
        assert_eq!(choose("quiet", [true, false]), Ok(Slot::A));
        assert_eq!(choose("quiet", [false, true]), Ok(Slot::B));
        assert!(choose("quiet", [true, true]).is_err());
        assert!(choose("quiet", [false, false]).is_err());
        assert_eq!(choose("quiet androidboot.slot_suffix=_b", [true, true]), Ok(Slot::B));
        assert!(choose("androidboot.slot_suffix=_b", [true, false]).is_err());
        assert!(choose("androidboot.slot_suffix=_b androidboot.slot_suffix=_b", [true, true]).is_err());
        assert!(choose("fallback-androidboot.slot_suffix=_b", [false, true]).is_err());
    }

    #[test]
    fn shared_slot_requires_consistent_firmware_observations() {
        assert_eq!(shared_current("", "androidboot.slot_suffix = \"_b\"\n"), Ok(Slot::B));
        assert_eq!(shared_current("androidboot.slot_suffix=_a rw", "androidboot.slot_suffix=_a\n"), Ok(Slot::A));
        assert!(shared_current("androidboot.slot_suffix=_a", "androidboot.slot_suffix = \"_b\"").is_err());
        assert!(shared_current("", "androidboot.slot_suffix=_a\nandroidboot.slot_suffix = \"_a\"").is_err());
        assert!(shared_current("androidboot.slot_suffix=_c", "androidboot.slot_suffix=_a").is_err());
        assert!(shared_current("", "other.androidboot.slot_suffix=_b").is_err());
    }

    #[test]
    fn permits_super_root_only_for_a_single_writable_userdata_root() {
        let good = "root=PARTLABEL=userdata rw senemos.super=seed4-v1";
        assert_eq!(super_requested(good), Ok(true));
        assert_eq!(super_requested("root=PARTLABEL=linux ro"), Ok(false));
        for extra in ["ro", "senemos.role=rescue", "senemos.super=seed4-v1", "root=PARTLABEL=userdata", "rw"] {
            assert!(super_requested(&format!("{good} {extra}")).is_err());
        }
    }
}
