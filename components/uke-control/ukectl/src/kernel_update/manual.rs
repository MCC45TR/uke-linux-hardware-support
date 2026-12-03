// SPDX-License-Identifier: MIT
// Guarded selection of an already installed userdata boot image.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::path::Path;

use crate::install_profile::{stored::{lock_file, Directory}, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_write, bundle, device, firmware, gpt_slots, guard::ProtectedWrite, metadata, package, policy_store, slot};
use super::record::{Observation, Record, Selection};
use super::transaction::{release_token, require, Slot};
use super::ufs_lun::BootLun;

type Result<T> = std::result::Result<T, String>;
const STATE_FILE: &CStr = c"userdata.state";

fn label(slot: Slot) -> char {
    match slot { Slot::A => 'A', Slot::B => 'B' }
}

fn read_record(state: &Directory) -> Result<Record> {
    Record::load(state, STATE_FILE).map_err(|error| error.to_string())?
        .ok_or_else(|| "Userdata approval record is missing".into())
}

fn check_boot_files(files: [&File; 2], images: [&[u8]; 2]) -> Result<()> {
    for (file, image) in files.into_iter().zip(images) {
        require(boot_write::matches(file, image).unwrap_or(false), "Boot image changed during slot selection")?;
    }
    Ok(())
}

pub(super) fn select_existing(requested: &str, expected: &str, apply: bool) -> Result<()> {
    require(matches!(requested, "a" | "b" | "next"), "Slot must be a, b or next")?;
    require(release_token(expected), "Reviewed target kernel release is required")?;
    require(unsafe { libc::geteuid() } == 0, "Root privileges are required")?;
    require(device::board(Path::new("/")), "Exact Uke/SM7675 identity required")?;
    let state = Directory::open(Path::new("/var/lib/senemos/kernel-update"), false).map_err(|error| error.to_string())?;
    let lock = state.file(c"lock", libc::O_RDWR).map_err(|error| error.to_string())?;
    lock_file(&lock, false).map_err(|_| "Another kernel update is active")?;
    let prior = read_record(&state)?;

    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    firmware::managed(expected, apply)?;
    let first = device::boot_partition(&devices.slots[0], false)?;
    let second = device::boot_partition(&devices.slots[1], false)?;
    let files = [&first, &second];
    let [first_image, second_image] = [device::read_boot(&first)?, device::read_boot(&second)?];
    let images = [first_image.as_slice(), second_image.as_slice()];
    let modules = Path::new("/usr/lib/modules");
    let running_release = device::running_release()?;
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let running = slot::identify(&cmdline, images, &bundle::installed_image(modules, &running_release)?)?;
    let boot = device::boot_id()?;
    let hashes = [sha256(images[0])?, sha256(images[1])?];
    let current = Observation { slot: running, release: &running_release, image: &hashes[running.index()], boot: &boot };

    let lun = BootLun::open(&devices.root)?;
    let selected = lun.query()?;
    let target = match requested { "a" => Slot::A, "b" => Slot::B, _ => running.opposite() };
    let (kind, next) = prior.select_existing(current, selected, target, expected, [&hashes[0], &hashes[1]])?;
    let disks = device::metadata_disks(sys, &devices.root, false)?;
    let mut boot_flags = None;
    for disk in &disks {
        let parts = &disk.disk.parts;
        gpt_slots::require_selected(parts, selected)?;
        if parts.contains_key(gpt_slots::boot(prior.policy.good.opposite())) {
            let good = parts.get(gpt_slots::boot(prior.policy.good)).ok_or("Unpaired boot GPT")?;
            require(boot_flags.replace(good.attrs).is_none(), "Ambiguous boot GPT")?;
        }
    }
    let boot_flags = boot_flags.ok_or("Boot GPT is unavailable")?;
    require(boot_flags & gpt_slots::SUCCESS != 0 && boot_flags & gpt_slots::UNBOOTABLE == 0,
        "The rollback slot must retain its successful-boot flag")?;
    if kind == Selection::Unchanged {
        println!("Slot {} is already selected for the next boot ({expected}). No slot change or reboot.", label(target));
        return Ok(());
    }

    println!("Verifying installed target kernel, modules, accepted rollback and early firmware…");
    let config = Directory::open(Path::new("/etc/senemos"), false).map_err(|error| error.to_string())?;
    let vrr = policy_store::vrr(&config).map_err(|error| error.to_string())?;
    {
        let path = Path::new("/usr/lib/senemos/kernel-updates").join(expected);
        let signed = bundle::validate(&path, modules, Profile::Userdata, &running_release, false, package::rpm)?;
        boot_image::verify_userdata_wrapper(&signed.image, images[target.index()], devices.filesystem,
            signed.root_selector.as_deref(), vrr, target)?;
    }
    device::verify_early_firmware(sys)?;

    let mut edits = Vec::with_capacity(disks.len());
    for disk in &disks {
        let parts = &disk.disk.parts;
        let changes = if kind == Selection::Trial { gpt_slots::prepare(parts, selected, false)? }
            else { gpt_slots::fallback(parts, selected)? };
        edits.push(metadata::Edit { name: &disk.name, disk: &disk.disk, changes });
    }
    let plan = metadata::Transaction::plan(edits)?;
    require(plan.names().next().is_some(), "No consistent slot metadata transition was found")?;
    let purpose = match kind {
        Selection::Trial => "start a verified kernel trial",
        Selection::CancelTrial => "cancel the unbooted trial and retain the accepted kernel",
        _ => "return to the recorded accepted kernel",
    };
    println!("Running slot: {} ({running_release})\nNext boot: slot {} ({expected})\nOperation: {purpose}",
        label(running), label(target));
    if !apply {
        println!("Preview completed; no slot metadata or approval record was written.");
        return Ok(());
    }

    let _guard = ProtectedWrite::begin(&state, 32 * 1024 * 1024)?;
    let selection = CString::new(format!("{expected}-{}", hashes[target.index()])).map_err(|error| error.to_string())?;
    let selection = state.child(&selection, Some(0o700)).and_then(|dir| dir.ok_or(io::ErrorKind::NotFound.into()))
        .map_err(|error| error.to_string())?;
    let backups = selection.child(c"manual-selection", Some(0o700)).and_then(|dir| dir.ok_or(io::ErrorKind::NotFound.into()))
        .map_err(|error| error.to_string())?;
    plan.execute(&backups, metadata::BackupName::Observed,
        Some(metadata::Selection { endpoint: &lun, before: selected, target }),
        || {
            require(read_record(&state)? == prior, "Approval record changed during slot selection")?;
            check_boot_files(files, images)?;
            next.save(&state, STATE_FILE).map_err(|error| error.to_string())
        },
        || {
            require(lun.query()? == target, "Selected UFS boot LUN changed before completion")?;
            check_boot_files(files, images)
        },
        || {
            let saved = read_record(&state)?;
            if saved == prior { return Ok(()) }
            require(saved == next, "Approval record changed outside this transaction")?;
            prior.save(&state, STATE_FILE).map_err(|error| error.to_string())
        },
    )?;
    println!("Selected slot {} for the next boot. Reboot when ready; no reboot was requested.", label(target));
    Ok(())
}
