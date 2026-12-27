// SPDX-License-Identifier: MIT
// Publish inactive boot images only after the physical slot is quarantined.

use std::ffi::{CStr, CString};
use std::path::Path;

use crate::install_profile::{stored::{bounded_read, Directory}, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_write, bundle, device, gpt_slots, metadata, package, policy_store, slot};
use super::acceptance::Error;
use super::device::MetadataDisk;
use super::gpt_snapshot::Snapshot;
use super::guard::ProtectedWrite;
use super::policy::Rollback;
use super::record::{Observation, Record};
use super::transaction::{require, Phase, Slot};
use super::ufs_lun::BootLun;

type Result<T> = std::result::Result<T, String>;
const STATE: &CStr = c"userdata.state";
const RESERVE: u64 = 32 * 1024 * 1024;

pub(super) struct Request<'a> {
    pub(super) bundle: &'a Path,
    pub(super) apply: bool,
    pub(super) explicit: bool,
    pub(super) power: super::guard::PowerPolicy,
    pub(super) rotate: bool,
}

pub(super) fn record(state: &Directory) -> Result<Record> {
    Record::load(state, STATE).map_err(|error| error.to_string())?
        .ok_or_else(|| "Run the packaged userdata acceptance service before the first automatic update".into())
}

pub(super) fn save(state: &Directory, expected: &Record, next: &Record) -> Result<()> {
    require(record(state)? == *expected, "Approval record changed during slot staging")?;
    next.save(state, STATE).map_err(|error| error.to_string())
}

pub(super) fn restore(state: &Directory, previous: &Record, staged: &Record, replacement: &Record) -> Result<()> {
    let saved = record(state)?;
    if saved == *replacement { return Ok(()); }
    require(saved == *previous || saved == *staged, "Approval record changed outside this transaction")?;
    replacement.save(state, STATE).map_err(|error| error.to_string())
}

pub(super) fn directory(state: &Directory, name: &CStr) -> Result<Directory> {
    state.child(name, Some(0o700)).map_err(|error| error.to_string())?
        .ok_or_else(|| "Missing protected transaction directory".into())
}

pub(super) fn reloaded(disks: &[MetadataDisk], snapshots: &[(&str, Snapshot)]) -> Result<Vec<MetadataDisk>> {
    disks.iter().map(|disk| {
        let expected = snapshots.iter().find(|(name, _)| *name == disk.name)
            .map_or_else(|| disk.disk.observed(), |(_, snapshot)| snapshot);
        Ok(MetadataDisk { name: disk.name.clone(), disk: disk.disk.reread(expected)? })
    }).collect()
}

pub(super) fn plan(
    disks: &[MetadataDisk],
    mut changes: impl FnMut(&gpt_slots::Parts) -> Result<gpt_slots::Changes>,
) -> Result<metadata::Transaction<'_>> {
    let mut edits = Vec::with_capacity(disks.len());
    for disk in disks {
        edits.push(metadata::Edit { name: &disk.name, disk: &disk.disk, changes: changes(&disk.disk.parts)? });
    }
    metadata::Transaction::plan(edits)
}

pub(super) fn boot_flags(disks: &[MetadataDisk], slot: Slot) -> Result<u64> {
    let mut matches = disks.iter().filter_map(|disk| disk.disk.parts.get(gpt_slots::boot(slot)));
    let flags = matches.next().ok_or("Boot slot GPT unavailable")?.attrs;
    require(matches.next().is_none(), "Ambiguous boot GPT")?;
    Ok(flags)
}

pub(super) fn pending_trial(disks: &[MetadataDisk], lun: &BootLun, saved: &Record, current: Slot, image: &[u8]) -> Result<()> {
    let upcoming = current.opposite();
    require(lun.query()? == upcoming && saved.candidate_image.as_deref() == Some(sha256(image)?.as_str()),
        "Pending trial image or UFS selection differs from its verified transaction")?;
    for disk in disks { gpt_slots::require_selected(&disk.disk.parts, upcoming)?; }
    let good = boot_flags(disks, current)?;
    let trial = boot_flags(disks, upcoming)?;
    require(good & gpt_slots::SUCCESS != 0 && good & gpt_slots::UNBOOTABLE == 0 && trial & gpt_slots::PRIORITY != 0
        && trial & gpt_slots::RETRIES != 0 && trial & (gpt_slots::SUCCESS | gpt_slots::UNBOOTABLE) == 0,
        "Pending trial or accepted fallback flags differ")?;
    Ok(())
}

pub(super) fn release_matches(image: &[u8], release: &str) -> bool {
    let version = format!("Linux version {release} ");
    image.windows(version.len()).any(|bytes| bytes == version.as_bytes())
}

fn installed_running_image(
    state: &Record, modules: &Path, release: &str, permitted_missing: bool, boot_images: &[Vec<u8>],
) -> Result<Vec<u8>> {
    let core = modules.join(release).join("vmlinuz");
    if permitted_missing && state.policy.phase == Phase::Stable && state.policy.good_release == release
        && !core.try_exists().map_err(|error| error.to_string())?
    {
        let image = &boot_images[state.policy.good.index()];
        let kernel = boot_image::kernel(image)?;
        require(state.good_image == sha256(image)? && release_matches(kernel, release),
            "Development baseline slot differs from its protected hash and running release")?;
        println!("Development rollback-off: verified boot hash. Retained baseline kernel modules are unavailable.");
        return Ok(kernel.to_vec());
    }
    let image = bundle::installed_image(modules, release)?;
    let groups = [("-core".into(), [(core, sha256(&image)?)].into_iter().collect())].into_iter().collect();
    let owner = package::installed_files(&groups, release, package::rpm)?;
    package::rollback_modules(&owner, package::rpm)?;
    Ok(image)
}

pub(super) fn check_stable(state: &Directory, mode: Rollback, release: &str, permit_missing: bool) -> Result<()> {
    let saved = record(state)?;
    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    let images = devices.slots.iter().map(|part| device::read_boot(&device::boot_partition(part, false)?))
        .collect::<Result<Vec<_>>>()?;
    let installed = installed_running_image(&saved, Path::new("/usr/lib/modules"), release, permit_missing, &images)?;
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let running = slot::identify(&cmdline, [&images[0], &images[1]], &installed)?;
    require(saved.policy.phase == Phase::Stable && saved.policy.good == running && saved.policy.good_release == release
        && saved.good_image == sha256(&images[running.index()])?, "Accepted stable baseline identity differs")?;
    let lun = BootLun::open(&devices.root)?;
    require(lun.query()? == running, "UFS boot LUN differs from the proven running slot")?;
    let disks = device::metadata_disks(sys, &devices.root, false)?;
    for disk in &disks { gpt_slots::require_selected(&disk.disk.parts, running)?; }
    let flags = boot_flags(&disks, running)?;
    let required = if saved.approved { gpt_slots::SUCCESS } else { gpt_slots::PRIORITY };
    require((saved.approved || mode != Rollback::Enforced) && flags & required != 0 && flags & gpt_slots::UNBOOTABLE == 0,
        "Protected baseline slot flags differ")?;
    println!("Protected running baseline verified. Boot-health approval unchanged.");
    Ok(())
}

fn preserve_accepted(state: &Directory, saved: &Record, image: &[u8], kernel: &[u8]) -> Result<()> {
    require(saved.good_image == sha256(image)?, "Accepted recovery source differs from its protected record")?;
    require(release_matches(kernel, &saved.policy.good_release), "Accepted recovery kernel release differs from its record")?;
    let recovery = directory(state, c"accepted-kernel-recovery")?;
    let release = CString::new(saved.policy.good_release.as_bytes()).map_err(|error| error.to_string())?;
    let recovery = directory(&recovery, &release)?;
    let approval = saved.encode()?;
    for (name, data) in [(c"Image", kernel), (c"boot-header", &image[..4096]), (c"approval.state", approval.as_bytes())] {
        boot_write::retain_backup(&recovery, name, data).map_err(|error| error.to_string())?;
    }
    Ok(())
}

// Called while the normal updater lock is held. The caller supplies the
// managed firmware, color and clock preparation for its selected command.
pub(super) fn stage(
    config: &Directory, state: &Directory, request: Request<'_>,
    mut signed: bundle::Validated,
    prepare: impl FnOnce(&bundle::Validated, &str, bool) -> std::result::Result<(), Error>,
) -> std::result::Result<(), Error> {
    let installation = Directory::open(Path::new("/var/lib/senemos/installation"), false).map_err(|error| error.to_string())?;
    let profile = installation.file(c"profile", libc::O_RDONLY).and_then(|file| bounded_read(&file, 64))
        .map_err(|error| error.to_string())?;
    require(Profile::parse_state(&profile)? == Profile::Userdata, "A classified userdata installation is required")?;
    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    let mut images = Vec::with_capacity(2);
    for part in &devices.slots {
        images.push(device::read_boot(&device::boot_partition(part, false)?)?);
    }

    let original = record(state)?;
    let mode = policy_store::read_rollback(config).map_err(|error| error.to_string())?;
    let release = device::running_release()?;
    let modules = Path::new("/usr/lib/modules");
    let development = mode == Rollback::Off && request.explicit;
    let running_kernel = installed_running_image(&original, modules, &release, development, &images)?;
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let running = slot::identify(&cmdline, [&images[0], &images[1]], &running_kernel)?;
    drop(running_kernel);
    let target = running.opposite();
    let running_hash = sha256(&images[running.index()])?;
    let boot_id = device::boot_id()?;
    let current = Observation { slot: running, release: &release, image: &running_hash, boot: &boot_id };
    let retained = if request.rotate {
        require(request.explicit, "Alternating checkpoint requires an explicit development request")?;
        original.rotate(mode, current)?
    } else { original.clone() };
    let lun = BootLun::open(&devices.root)?;
    let mut disks = device::metadata_disks(sys, &devices.root, false)?;
    boot_flags(&disks, running)?;
    boot_flags(&disks, target)?;
    let next_release = request.bundle.file_name().and_then(|name| name.to_str()).ok_or("Missing candidate release")?;
    require(signed.release == next_release, "Validated bundle differs from the requested candidate")?;
    let awaiting = retained.awaiting_reboot(current)?;
    if awaiting {
        pending_trial(&disks, &lun, &retained, running, &images[target.index()])?;
        if retained.policy.candidate.as_deref() == Some(next_release) {
            println!("Verified userdata trial is awaiting a reboot; accepted slot retained");
            return Ok(());
        }
    } else {
        require(lun.query()? == running, "UFS boot LUN differs from the proven running slot")?;
        for disk in &disks { gpt_slots::require_selected(&disk.disk.parts, running)?; }
    }
    let baseline = if awaiting { retained.supersede(current, next_release)? } else { retained };
    let vrr = policy_store::vrr(config).map_err(|error| error.to_string())?;
    let super_root = slot::super_requested(&cmdline)?;
    boot_image::prepare_userdata(&mut signed.image, devices.filesystem, signed.root_selector.as_deref(), vrr, super_root, Some(target))?;
    let image_hash = sha256(&signed.image)?;
    let mut staged = baseline.stage_inactive(mode, current, next_release, &image_hash, request.explicit)?;
    device::verify_early_firmware(sys)?;
    // Only rotation of a previously approved baseline requires its kernel
    // component and header. Ordinary staging needs no full image backup.
    let recovery = if request.rotate && original.approved {
        let image = images[original.policy.good.index()].as_slice();
        Some((image, boot_image::kernel(image)?))
    } else { None };
    let reserve = RESERVE + recovery.map_or(0, |(_, kernel)| kernel.len() as u64 + 8192);
    if request.apply {
        ProtectedWrite::admit_staging(state, reserve, request.power)?;
    }
    if request.apply { crate::plymouth::events::kernel("stage"); }
    prepare(&signed, &release, request.apply)?;
    let retain_checkpoint = !baseline.approved;
    let initial = if awaiting {
        plan(&disks, |parts| gpt_slots::fallback(parts, target))?
    } else {
        plan(&disks, |parts| gpt_slots::prepare(parts, running, retain_checkpoint))?
    };
    require(initial.names().next().is_some(), "No consistent QTI slot metadata found")?;
    if !request.apply {
        println!("{}", if awaiting { "Unbooted trial can be superseded; accepted rollback verified; no hardware writes" }
            else { "Matched userdata bundle, running Image, inactive slot, GPTs, early firmware and UFS boot LUN checks passed; no hardware writes" });
        return Ok(());
    }

    // Preparation can outlast a change of power source or available space.
    ProtectedWrite::admit_staging(state, reserve, request.power)?;
    let _guard = ProtectedWrite::hold()?;
    require(policy_store::read_rollback(config).map_err(|error| error.to_string())? == mode,
        "Rollback policy changed during slot admission")?;
    require(policy_store::vrr(config).map_err(|error| error.to_string())? == vrr,
        "Boot wrapper policy changed during slot admission")?;
    require(device::boot_id()? == boot_id && record(state)? == original, "Boot identity changed during slot admission")?;
    let accepted = device::boot_partition(&devices.slots[running.index()], false)?;
    let destination = device::boot_partition(&devices.slots[target.index()], true)?;
    require(boot_write::matches(&accepted, &images[running.index()]).unwrap_or(false)
        && boot_write::matches(&destination, &images[target.index()]).unwrap_or(false),
        "Boot images changed during slot admission")?;

    // Inhibitor acquisition and slot readback can outlast the earlier checks.
    ProtectedWrite::admit_staging(state, reserve, request.power)?;
    if let Some((image, kernel)) = recovery {
        preserve_accepted(state, &original, image, kernel)?;
        // The checkpoint already consumed its allowance. Check the remaining
        // transaction reserve and power before writing slot metadata.
        ProtectedWrite::admit_staging(state, RESERVE, request.power)?;
    }
    drop(std::mem::take(&mut images[target.index()]));

    let mut expected = original.clone();
    if awaiting {
        let previous_trial = original.policy.candidate.as_deref().ok_or("Missing pending trial identity")?;
        let name = CString::new(format!("{next_release}-supersede-{previous_trial}")).map_err(|error| error.to_string())?;
        let directory = directory(state, &name)?;
        let restored = initial.execute(&directory, metadata::BackupName::Disk,
            Some(metadata::Selection { endpoint: &lun, before: target, target: running }),
            || Ok(()), || save(state, &original, &baseline),
            || restore(state, &original, &baseline, &original))?;
        drop(initial);
        disks = reloaded(&disks, &restored)?;
        expected = baseline.clone();
        println!("Superseded unbooted trial {previous_trial}; accepted slot retained");
    } else {
        drop(initial);
    }

    let name = CString::new(format!("{next_release}-{image_hash}")).map_err(|error| error.to_string())?;
    let transaction = directory(state, &name)?;
    let blocked = {
        let block = plan(&disks, |parts| gpt_slots::block_inactive(parts, running, retain_checkpoint).map_err(str::to_owned))?;
        block.execute(&transaction, metadata::BackupName::Observed,
            Some(metadata::Selection { endpoint: &lun, before: running, target: running }),
            || Ok(()), || Ok(()), || Ok(()))?
    };
    let admitted = reloaded(&disks, &blocked)?;
    let arm = plan(&admitted, |parts| gpt_slots::prepare(parts, running, retain_checkpoint))?;
    require(arm.names().next().is_some(), "No consistent QTI slot metadata found after quarantine")?;
    save(state, &expected, &staged)?;
    crate::plymouth::events::select_slot(target.index());
    boot_write::replace_inactive(&destination, &accepted, &signed.image, &images[running.index()])?;
    let written = staged.clone();
    staged.policy.verified()?;
    save(state, &written, &staged)?;
    let verified = staged.clone();
    staged.policy.arm()?;
    arm.execute(&transaction, metadata::BackupName::Observed,
        Some(metadata::Selection { endpoint: &lun, before: running, target }),
        || save(state, &verified, &staged),
        || {
            require(lun.query()? == target && boot_write::matches(&destination, &signed.image).unwrap_or(false)
                && boot_write::matches(&accepted, &images[running.index()]).unwrap_or(false),
                "Accepted or inactive boot changed after selection")?;
            Ok(())
        },
        || restore(state, &verified, &staged, &baseline))?;
    println!("Uke kernel update complete: {next_release} written to slot {}, synced, read back and selected for next boot. Baseline {release} retained in slot {}. Reboot when ready.",
        ['a', 'b'][target.index()], ['a', 'b'][running.index()]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use crate::kernel_update::gpt_disk::tests::fixture;

    #[test]
    fn reopens_named_quarantined_disks_and_holds_the_original_selection_until_arming() {
        let (_one, _first, a) = fixture(512);
        let (_two, _second, b) = fixture(4096);
        let disks = [
            MetadataDisk { name: "first".into(), disk: a },
            MetadataDisk { name: "second".into(), disk: b },
        ];
        let scratch = Scratch::new();
        let directory = scratch.directory();
        let quarantine = plan(&disks, |parts| gpt_slots::block_inactive(parts, Slot::A, false).map_err(str::to_owned)).unwrap();
        let snapshots = quarantine.execute(&directory, metadata::BackupName::Observed, None,
            || Ok(()), || Ok(()), || Ok(()),
        ).unwrap();
        assert_eq!(snapshots.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["first", "second"]);
        let current = reloaded(&disks, &snapshots).unwrap();
        for disk in &current {
            gpt_slots::require_selected(&disk.disk.parts, Slot::A).unwrap();
            let b = disk.disk.parts.get(gpt_slots::boot(Slot::B)).unwrap();
            assert_eq!(b.attrs & (gpt_slots::ACTIVE | gpt_slots::PRIORITY | gpt_slots::RETRIES), 0);
            assert_eq!(b.attrs & gpt_slots::UNBOOTABLE, gpt_slots::UNBOOTABLE);
        }
        let arm = plan(&current, |parts| gpt_slots::prepare(parts, Slot::A, false)).unwrap();
        assert_eq!(arm.names().collect::<Vec<_>>(), ["first", "second"]);
    }
}
