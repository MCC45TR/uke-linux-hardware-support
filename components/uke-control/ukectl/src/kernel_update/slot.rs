// SPDX-License-Identifier: MIT
// Running slot identification and super-root checks from the retained updater.

use super::boot_image::inspect;
use super::transaction::{require, Slot};

const SUFFIX: &str = "androidboot.slot_suffix=";

pub(crate) fn current(cmdline: &str) -> Result<Slot, &'static str> {
    let mut slots = cmdline.split_ascii_whitespace().filter_map(|token| token.strip_prefix(SUFFIX));
    let slot = match slots.next() {
        Some("_a") => Slot::A,
        Some("_b") => Slot::B,
        Some(_) => return Err("Malformed current boot slot"),
        None => return Err("Bootloader-provided current slot required; active is not necessarily current"),
    };
    require(slots.next().is_none(), "Duplicate current boot slot")?;
    Ok(slot)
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
    fn permits_super_root_only_for_a_single_writable_userdata_root() {
        let good = "root=PARTLABEL=userdata rw senemos.super=seed4-v1";
        assert_eq!(super_requested(good), Ok(true));
        assert_eq!(super_requested("root=PARTLABEL=linux ro"), Ok(false));
        for extra in ["ro", "senemos.role=rescue", "senemos.super=seed4-v1", "root=PARTLABEL=userdata", "rw"] {
            assert!(super_requested(&format!("{good} {extra}")).is_err());
        }
    }
}
