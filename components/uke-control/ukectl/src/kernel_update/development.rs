// SPDX-License-Identifier: MIT
// Explicit replacement of the running, unaccepted A trial with B retained.

use std::ffi::CString;
use std::path::Path;

use crate::install_profile::{stored::{bounded_read, Directory}, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_write, bundle, device, firmware, gpt_slots, metadata, package, policy_store, slot, staging};
use super::guard::ProtectedWrite;
use super::policy::Rollback;
use super::record::Observation;
use super::transaction::{require, Slot};
use super::ufs_lun::BootLun;

type Result<T> = std::result::Result<T, String>;

// The caller holds the same updater lock as ordinary staging and acceptance.
pub(super) fn replace(config: &Directory, state: &Directory, path: &Path, apply: bool) -> Result<()> {
    require(policy_store::read_rollback(config).map_err(|error| error.to_string())? == Rollback::Off,
        "Trial replacement requires an explicit rollback-off request and protected state")?;
    let installation = Directory::open(Path::new("/var/lib/senemos/installation"), false).map_err(|error| error.to_string())?;
    let profile = installation.file(c"profile", libc::O_RDONLY).and_then(|file| bounded_read(&file, 64))
        .map_err(|error| error.to_string())?;
    require(Profile::parse_state(&profile)? == Profile::Userdata, "A classified userdata installation is required")?;
    let prior = staging::record(state)?;
    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    let a = device::read_boot(&device::boot_partition(&devices.slots[0], false)?)?;
    let b = device::read_boot(&device::boot_partition(&devices.slots[1], false)?)?;
    let release = device::running_release()?;
    let boot = device::boot_id()?;
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let modules = Path::new("/usr/lib/modules");
    {
        let running = bundle::installed_image(modules, &release)?;
        require(slot::identify(&cmdline, [&a, &b], &running)? == Slot::A, "Development replacement requires the proven running A slot")?;
        let core = modules.join(&release).join("vmlinuz");
        let files = [("-core".into(), [(core, sha256(&running)?)].into_iter().collect())].into_iter().collect();
        let owner = package::installed_files(&files, &release, package::rpm)?;
        package::rollback_modules(&owner, package::rpm)?;
    }
    let target = path.file_name().and_then(|name| name.to_str()).ok_or("Missing development candidate release")?;
    let mut signed = bundle::validate(path, modules, Profile::Userdata, &release, false, package::rpm)?;
    let vrr = policy_store::vrr(config).map_err(|error| error.to_string())?;
    boot_image::prepare_userdata(&mut signed.image, devices.filesystem, signed.root_selector.as_deref(),
        vrr, slot::super_requested(&cmdline)?, Some(Slot::A))?;
    let image_hash = sha256(&signed.image)?;
    let current_hash = sha256(&a)?;
    let current = Observation { slot: Slot::A, release: &release, image: &current_hash, boot: &boot };
    let staged = prior.replace_development_trial(current, &sha256(&b)?, target, &image_hash)?;
    require(staging::release_matches(boot_image::kernel(&b)?, &prior.policy.good_release),
        "Retained B release differs from the protected baseline")?;
    let lun = BootLun::open(&devices.root)?;
    require(lun.query()? == Slot::A, "Development replacement requires UFS to select A")?;
    device::verify_early_firmware(sys)?;
    let disks = device::metadata_disks(sys, &devices.root, true)?;
    staging::boot_flags(&disks, Slot::A)?;
    let quarantine = staging::plan(&disks, |parts| gpt_slots::development_trial(parts, false).map_err(str::to_owned))?;
    firmware::managed(target, apply)?;
    firmware::color(target, &release, signed.private_color, apply)?;
    if !apply {
        println!("Explicit current-A trial replacement admitted. Retained B image and flags verified.");
        return Ok(());
    }
    let _guard = ProtectedWrite::begin(state, 32 * 1024 * 1024)?;
    require(policy_store::read_rollback(config).map_err(|error| error.to_string())? == Rollback::Off
        && policy_store::vrr(config).map_err(|error| error.to_string())? == vrr && device::boot_id()? == boot
        && staging::record(state)? == prior, "Boot identity or policy changed before development replacement")?;
    let retained = device::boot_partition(&devices.slots[1], false)?;
    let destination = device::boot_partition(&devices.slots[0], true)?;
    require(boot_write::matches(&retained, &b).unwrap_or(false) && boot_write::matches(&destination, &a).unwrap_or(false),
        "Development boot images changed after admission")?;
    let name = CString::new(format!("{target}-{image_hash}")).map_err(|error| error.to_string())?;
    let transaction = staging::directory(state, &name)?;
    let selection = || Some(metadata::Selection { endpoint: &lun, before: Slot::A, target: Slot::A });
    let mut armed = staged.clone();
    armed.policy.verified()?;
    armed.policy.arm()?;
    let quarantined = quarantine.execute(&transaction, metadata::BackupName::Observed, selection(),
        || Ok(()), || Ok(()), || Ok(()))?;
    let mut began_write = false;
    let result = (|| {
        let observed = staging::reloaded(&disks, &quarantined)?;
        let arm = staging::plan(&observed, |parts| gpt_slots::development_trial(parts, true).map_err(str::to_owned))?;
        staging::save(state, &prior, &staged)?;
        began_write = true;
        boot_write::replace_inactive(&destination, &retained, &signed.image, &b)?;
        let verify = || require(lun.query()? == Slot::A && boot_write::matches(&retained, &b).unwrap_or(false)
            && boot_write::matches(&destination, &signed.image).unwrap_or(false),
            "Development candidate or retained B readback differs");
        verify()?;
        arm.execute(&transaction, metadata::BackupName::Observed, selection(), || Ok(()), || {
            verify()?;
            staging::save(state, &staged, &armed)
        }, || Ok(()))?;
        Ok::<(), String>(())
    })();
    if let Err(error) = result {
        let recovery = (|| {
            require(lun.query()? == Slot::A, "UFS selection changed before development restoration")?;
            if began_write {
                // Refuse image writes unless the original quarantine is still
                // in force after the arm transaction's recovery.
                staging::reloaded(&disks, &quarantined)?;
                boot_write::replace_inactive(&destination, &retained, &a, &b)?;
            }
            require(boot_write::matches(&destination, &a).unwrap_or(false) && boot_write::matches(&retained, &b).unwrap_or(false),
                "Development recovery image readback differs")?;
            quarantine.restore_published(&quarantined)?;
            let saved = staging::record(state)?;
            if saved == staged || saved == armed {
                staging::save(state, &saved, &prior)?;
            } else {
                require(saved == prior, "Approval record changed outside development restoration")?;
            }
            Ok::<(), String>(())
        })();
        return Err(match recovery {
            Ok(()) => format!("{error}. Original image, metadata and protected state restored."),
            Err(restore) => format!("{error}. Development trial restoration failed: {restore}. Use recovery before rebooting."),
        });
    }
    println!("Development candidate {target} verified in A. B image retained. Health remains unaccepted.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use super::super::{device::MetadataDisk, gpt_disk::tests::fixture};

    #[test]
    fn failed_rearm_leaves_a_quarantined_until_checked_restoration() {
        let (_scratch, _file, disk) = fixture(4096);
        let a = &disk.parts["boot_a"];
        let before = disk.commit(&[("boot_a".into(), gpt_slots::Change {
            type_guid: a.type_guid.clone(), attrs: a.attrs & !gpt_slots::SUCCESS,
        })].into_iter().collect()).unwrap();
        let disks = [MetadataDisk { name: "fixture".into(), disk: disk.reread(&before).unwrap() }];
        let scratch = Scratch::new();
        let state = scratch.directory();
        let quarantine = staging::plan(&disks, |parts| gpt_slots::development_trial(parts, false).map_err(str::to_owned)).unwrap();
        let quarantined = quarantine.execute(&state, metadata::BackupName::Observed, None, || Ok(()), || Ok(()), || Ok(())).unwrap();
        let observed = staging::reloaded(&disks, &quarantined).unwrap();
        let arm = staging::plan(&observed, |parts| gpt_slots::development_trial(parts, true).map_err(str::to_owned)).unwrap();
        assert!(arm.execute(&state, metadata::BackupName::Observed, None, || Ok(()),
            || Err("Failed candidate readback".into()), || Ok(())).is_err());
        let still_quarantined = staging::reloaded(&disks, &quarantined).unwrap();
        assert!(still_quarantined[0].disk.parts["boot_a"].attrs & gpt_slots::UNBOOTABLE != 0);
        assert_eq!(still_quarantined[0].disk.parts["boot_b"], disks[0].disk.parts["boot_b"]);
        quarantine.restore_published(&quarantined).unwrap();
        assert!(disks[0].disk.reread(&before).is_ok());
    }
}
