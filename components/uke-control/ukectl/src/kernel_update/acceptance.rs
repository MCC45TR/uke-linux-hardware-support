// SPDX-License-Identifier: MIT
// Accept only the qualified running image and retain same-boot recovery evidence.

use std::ffi::CStr;
use std::path::Path;
use std::time::Duration;

use crate::boot_notice::{self, Outcome};
use crate::install_profile::{stored::{bounded_read, Directory}, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_write, bundle, device, gpt_slots, health, metadata, package, policy_store, slot, staging};
use super::guard::ProtectedWrite;
use super::policy::Rollback;
use super::record::{Observation, Record};
use super::transaction::require;
use super::ufs_lun::BootLun;

const STATE: &CStr = c"userdata.state";

#[derive(Debug)]
pub(super) enum Error {
    Operation(String),
    Health(health::Failure),
    StagingPowerDeferred,
    StagingClockDeferred,
}

impl From<String> for Error {
    fn from(error: String) -> Self { Self::Operation(error) }
}

impl From<&str> for Error {
    fn from(error: &str) -> Self { Self::Operation(error.to_owned()) }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self { Self::Operation(error.to_string()) }
}

fn snapshot_error(failure: health::Failure) -> Error {
    if failure.critical() { Error::Health(failure) } else { Error::from(failure.reason()) }
}

// The updater lock is held by the caller throughout admission and publication.
pub(super) fn accept(
    config: &Directory, state: &Directory, apply: bool, startup: bool, notified_boot: Option<&str>,
    initial: Option<&bundle::Validated>,
) -> Result<(), Error> {
    let installation = Directory::open(Path::new("/var/lib/senemos/installation"), false)?;
    let profile = bounded_read(&installation.file(c"profile", libc::O_RDONLY)?, 64)?;
    require(Profile::parse_state(&profile)? == Profile::Userdata, "A classified userdata installation is required")?;
    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    let mut images = Vec::with_capacity(devices.slots.len());
    for part in &devices.slots {
        images.push(device::read_boot(&device::boot_partition(part, false)?)?);
    }
    let release = device::running_release()?;
    let boot = device::boot_id()?;
    let modules = Path::new("/usr/lib/modules");
    let running_kernel = bundle::installed_image(modules, &release)?;
    let path = Path::new("/usr/lib/senemos/kernel-updates").join(&release);
    let verify_running = |signed: &bundle::Validated| -> Result<(), Error> {
        require(signed.release == release && boot_image::kernel(&signed.image)? == running_kernel,
            "Trial package Image differs from the running kernel")?;
        Ok(())
    };
    let validate_running = || -> Result<(), Error> {
        let signed = bundle::validate(&path, modules, Profile::Userdata, &release, false, package::rpm)?;
        verify_running(&signed)
    };
    if let Some(signed) = initial { verify_running(signed)?; } else { validate_running()?; }
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let running = slot::identify(&cmdline, [&images[0], &images[1]], &running_kernel)?;
    let digest = sha256(&images[running.index()])?;
    let current = Observation { slot: running, release: &release, image: &digest, boot: &boot };
    let old = Record::load(state, STATE)?;
    let mode = policy_store::read_rollback(config)?;
    let lun = BootLun::open(&devices.root)?;
    let awaiting = old.as_ref().map(|prior| prior.awaiting_reboot(current)).transpose()?.unwrap_or(false);
    let disks = device::metadata_disks(sys, &devices.root, !awaiting && apply)?;
    let slot_flags = staging::boot_flags(&disks, running)?;
    if disks.iter().any(|disk| disk.disk.observed().needs_backup_repair()) {
        device::verify_early_firmware(sys)?;
    }
    let manual = notified_boot.is_some();
    if awaiting {
        require(!manual, "The notified trial is no longer active")?;
        staging::pending_trial(&disks, &lun, old.as_ref().expect("awaiting record"), running, &images[running.opposite().index()])?;
        println!("Verified userdata trial is awaiting a reboot; accepted slot retained");
        return Ok(());
    }
    require(lun.query()? == running, "UFS boot LUN differs from the proven running slot")?;
    for disk in &disks { gpt_slots::require_selected(&disk.disk.parts, running)?; }
    let trial = old.as_ref().map(|prior| prior.accepting_trial(current)).transpose()?.unwrap_or(false);
    let suffix = ['a', 'b'][running.index()];
    if startup && apply {
        if trial {
            crate::plymouth::events::kernel(if suffix == 'a' { "trial-a" } else { "trial-b" });
        } else if old.as_ref().is_some_and(|r| r.policy.phase == super::transaction::Phase::Trial
            && r.staged_boot.as_deref() != Some(current.boot) && r.is_running_baseline(current)) {
            crate::plymouth::events::kernel(if suffix == 'a' { "rollback-a" } else { "rollback-b" });
        }
    }
    if let Some(requested) = notified_boot {
        require(trial, "The notified trial is no longer active")?;
        require(boot_notice::manual_approval_allowed(requested, &boot, &release, if suffix == 'a' { "a" } else { "b" }),
            "Notification does not match the running rejected trial")?;
        require(!policy_store::critical_active(state, &release, &boot)?, "A critical boot health failure cannot be overridden")?;
        health::platform(Path::new("/"), &mut false).map_err(snapshot_error)?;
        device::verify_early_firmware(sys)?;
    } else if mode.skip_acceptance(old.as_ref().is_some_and(|prior| trial || prior.is_running_baseline(current)))? {
        let prior = old.as_ref().expect("protected record required by rollback off");
        if startup && apply && (trial || !prior.approved) {
            let _ = health::trial(config, state, current, false, trial).map_err(snapshot_error)?;
        }
        let repair = staging::plan(&disks, |_| Ok(gpt_slots::Changes::new()))?;
        if apply && repair.names().next().is_some() {
            let _guard = ProtectedWrite::hold()?;
            repair.execute(state, metadata::BackupName::Maintenance, None, || Ok(()), || Ok(()), || Ok(()))?;
        }
        if let Some(next) = prior.interrupted_stage(mode, current)?.filter(|_| apply) {
            require(Record::load(state, STATE)?.as_ref() == Some(prior), "Acceptance record changed during GPT maintenance")?;
            next.save(state, STATE)?;
            println!("Interrupted inactive trial record recovered; kernel health approval and slot selection unchanged");
        } else {
            println!("Rollback off: running boot identity verified; backup GPT maintenance complete; health approval and slot selection unchanged");
        }
        return Ok(());
    }

    if trial && apply {
        if !manual && !health::trial(config, state, current, true, true).map_err(Error::Health)? {
            return Ok(());
        }
        if !manual && policy_store::read_rollback(config)? == Rollback::Off {
            println!("Rollback switched off during observation; trial remains unaccepted");
            return Ok(());
        }
        require(device::boot_id()? == boot && Record::load(state, STATE)? == old, "Trial identity changed during health observation")?;
        validate_running()?;
        for (part, image) in devices.slots.iter().zip(&images) {
            let file = device::boot_partition(part, false)?;
            require(boot_write::matches(&file, image)?, "Trial or accepted boot changed during health observation")?;
        }
    } else {
        health::check(startup && apply, Duration::from_secs(5)).map_err(snapshot_error)?;
    }
    let saved = Record::after_health(old.as_ref(), current)?;
    let mark_success = slot_flags & gpt_slots::SUCCESS == 0;
    let plan = staging::plan(&disks, |parts| {
        if mark_success && parts.contains_key(gpt_slots::boot(running)) {
            gpt_slots::success(parts, running).map_err(str::to_owned)
        } else {
            Ok(gpt_slots::Changes::new())
        }
    })?;
    if !apply {
        println!("{}", if trial { "Trial package, metadata and health snapshot passed; continuous health qualification remains required before acceptance; no writes" }
            else { "Running userdata boot, package, metadata and health checks passed; no hardware or acceptance-state writes" });
        return Ok(());
    }
    if trial {
        policy_store::retain_runtime_pair(state, old.as_ref().expect("trial record"), &boot)?;
    }
    let publish = || -> Result<(), String> {
        require(lun.query()? == running && device::boot_id()? == boot, "Boot selection changed during acceptance")?;
        let actual = Record::load(state, STATE).map_err(|error| error.to_string())?;
        require(actual == old, "Approval record changed before acceptance")?;
        saved.save(state, STATE).map_err(|error| error.to_string())
    };
    if plan.names().next().is_some() {
        let _guard = ProtectedWrite::hold()?;
        plan.execute(state, metadata::BackupName::Observed, None, || Ok(()), publish, || {
            let actual = Record::load(state, STATE).map_err(|error| error.to_string())?;
            if actual == old { return Ok(()); }
            require(actual.as_ref() == Some(&saved), "Approval record changed outside this transaction")?;
            if let Some(previous) = old.as_ref() {
                previous.save(state, STATE).map_err(|error| error.to_string())
            } else {
                if unsafe { libc::unlinkat(state.raw_fd(), STATE.as_ptr(), 0) } != 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                state.sync().map_err(|error| error.to_string())
            }
        })?;
    } else {
        publish()?;
    }
    if trial {
        boot_notice::publish(&boot, &release, suffix, if manual { Outcome::ApprovedManually } else { Outcome::Accepted });
    }
    println!("{} userdata kernel in slot {suffix}", if manual { "User approved" } else { "Healthy kernel accepted" });
    Ok(())
}
