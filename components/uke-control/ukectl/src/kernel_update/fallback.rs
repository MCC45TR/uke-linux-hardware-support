// SPDX-License-Identifier: MIT
// Return to a verified retained slot after the admitted rollback policy fires.

use std::ffi::{CStr, CString};
use std::path::Path;
use std::time::Duration;

use crate::boot_notice::{self, Outcome};
use crate::bus::Bus;
use crate::install_profile::{stored::{bounded_read, Directory}, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_write, bundle, device, gpt_slots, health, metadata, package, policy_store, slot, staging};
use super::guard::{fallback_power, ProtectedWrite, LOGIN, MANAGER, PATH as LOGIN_PATH};
use super::policy::Rollback;
use super::record::{Observation, Record};
use super::transaction::{require, Phase};
use super::ufs_lun::BootLun;

type Result<T> = std::result::Result<T, String>;
const STATE: &CStr = c"userdata.state";

fn request_reboot() -> Result<()> {
    const TIMEOUT: Duration = Duration::from_secs(5);
    let bus = Bus::open(false).ok_or("Accepted slot selected but system bus is unavailable for reboot")?;
    let parameter = bus.property(LOGIN, LOGIN_PATH, MANAGER, c"RebootParameter", b's', TIMEOUT);
    require(parameter.as_ref().and_then(|value| value.as_str()) == Some(""),
        "Accepted slot selected. Clear the pending special reboot target before rebooting")?;
    let mut request = bus.request(LOGIN, LOGIN_PATH, MANAGER, c"RebootWithFlags")
        .ok_or("Cannot create the guarded fallback reboot request")?;
    request.append_u64(1).ok_or("Cannot encode the guarded fallback reboot request")?;
    require(bus.send(&request, TIMEOUT).is_some(),
        "Accepted slot selected but reboot was refused or inhibited. Reboot normally when ready")?;
    Ok(())
}

fn allowed(config: &Directory, state: &Directory, current: Observation<'_>) -> Result<bool> {
    let mode = policy_store::read_rollback(config).map_err(|error| error.to_string())?;
    let critical = policy_store::critical_active(state, current.release, current.boot).map_err(|error| error.to_string())?;
    Ok(health::may_fallback(mode, critical))
}

// The caller waits for any visible boot notification first and then takes the
// normal updater lock. The protected record is always reread under that lock.
pub(super) fn fallback(config: &Directory, state: &Directory, notification_critical: bool) -> Result<()> {
    let mode = policy_store::read_rollback(config).map_err(|error| error.to_string())?;
    if mode == Rollback::Off {
        println!("Rollback off. Automatic fallback skipped.");
        return Ok(());
    }
    let release = device::running_release()?;
    let boot = device::boot_id()?;
    let Some(original) = Record::load(state, STATE).map_err(|error| error.to_string())? else {
        println!("No alternating trial needs fallback");
        return Ok(());
    };
    let mut critical = policy_store::critical_active(state, &release, &boot).map_err(|error| error.to_string())?;
    if !critical && !notification_critical && original.policy.phase != Phase::Trial {
        println!("No alternating trial needs fallback");
        return Ok(());
    }
    let installation = Directory::open(Path::new("/var/lib/senemos/installation"), false).map_err(|error| error.to_string())?;
    let profile = installation.file(c"profile", libc::O_RDONLY).and_then(|file| bounded_read(&file, 64))
        .map_err(|error| error.to_string())?;
    require(Profile::parse_state(&profile)? == Profile::Userdata, "A classified userdata installation is required")?;
    let sys = Path::new("/sys/class/block");
    let devices = device::BootPair::open(sys)?;
    let mut images = Vec::with_capacity(devices.slots.len());
    for part in &devices.slots {
        images.push(device::read_boot(&device::boot_partition(part, false)?)?);
    }
    let modules = Path::new("/usr/lib/modules");
    let image = bundle::installed_image(modules, &release)?;
    let core = modules.join(&release).join("vmlinuz");
    let groups = [("-core".into(), [(core, sha256(&image)?)].into_iter().collect())].into_iter().collect();
    package::installed_files(&groups, &release, package::rpm)?;
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let running = slot::identify(&cmdline, [&images[0], &images[1]], &image)?;
    drop(image);
    let image_hash = sha256(&images[running.index()])?;
    let current = Observation { slot: running, release: &release, image: &image_hash, boot: &boot };
    let late = original.policy.phase == Phase::Stable && original.is_running_baseline(current);
    let retained = if late {
        policy_store::runtime_pair(state, &boot).map_err(|error| error.to_string())?
    } else { None };
    if notification_critical && (original.accepting_trial(current)? || retained.is_some()) {
        policy_store::record_critical(state, &release, &boot).map_err(|error| error.to_string())?;
        critical = true;
    }
    let saved = if late && critical {
        retained.ok_or("Late critical fallback has no unchanged same-boot rollback pair")?
    } else { original.clone() };
    require(saved.approved || (critical && mode == Rollback::Permissive),
        "Fallback requires an approved baseline or a bound critical rejection and verified checkpoint")?;
    if !allowed(config, state, current)? {
        println!("Automatic fallback disabled by rollback policy");
        return Ok(());
    }
    if !saved.booted_trial(current)? {
        println!("Accepted slot is running. No fallback reboot is required.");
        return Ok(());
    }
    if critical {
        boot_notice::publish(&boot, &release, ['a', 'b'][running.index()], Outcome::Critical);
    }
    let good = saved.policy.good;
    let approved = &images[good.index()];
    require(sha256(approved)? == saved.good_image, "Accepted fallback boot image changed")?;
    {
        let path = Path::new("/usr/lib/senemos/kernel-updates").join(&saved.policy.good_release);
        let signed = bundle::validate(&path, modules, Profile::Userdata, &saved.policy.good_release, false, package::rpm)?;
        require(boot_image::kernel(&signed.image)? == boot_image::kernel(approved)?,
            "Fallback package Image differs from the accepted slot")?;
    }
    device::verify_early_firmware(sys)?;
    let lun = BootLun::open(&devices.root)?;
    let selected = lun.query()?;
    let disks = device::metadata_disks(sys, &devices.root, true)?;
    staging::boot_flags(&disks, running)?;
    staging::boot_flags(&disks, good)?;
    for disk in &disks {
        gpt_slots::require_selected(&disk.disk.parts, selected)?;
        if selected == good { gpt_slots::require_fallback(&disk.disk.parts, good)?; }
    }
    let plan = staging::plan(&disks, |parts| {
        if selected == running { gpt_slots::fallback(parts, running) }
        else { Ok(gpt_slots::Changes::new()) }
    })?;
    require(selected == good || plan.names().next().is_some(), "No consistent fallback metadata found")?;
    if late || plan.names().next().is_some() {
        if !allowed(config, state, current)? {
            println!("Rollback policy changed. Fallback selection cancelled.");
            return Ok(());
        }
        require(fallback_power(Path::new("/sys/class/power_supply"), critical),
            "Fallback metadata requires measured battery or independent power after a critical DSP failure")?;
        let _guard = ProtectedWrite::hold()?;
        let candidate = saved.policy.candidate.as_deref().ok_or("Missing fallback candidate")?;
        let candidate_image = saved.candidate_image.as_deref().ok_or("Missing fallback candidate image")?;
        let name = CString::new(format!("{candidate}-{candidate_image}")).map_err(|error| error.to_string())?;
        let backups = state.child(&name, Some(0o700)).and_then(|dir| dir.ok_or(std::io::ErrorKind::NotFound.into()))
            .map_err(|error| error.to_string())?;
        let backups = backups.child(c"fallback", Some(0o700)).and_then(|dir| dir.ok_or(std::io::ErrorKind::NotFound.into()))
            .map_err(|error| error.to_string())?;
        let accepted = device::boot_partition(&devices.slots[good.index()], false)?;
        let verified = plan.execute(&backups, metadata::BackupName::Observed,
            Some(metadata::Selection { endpoint: &lun, before: selected, target: good }),
            || {
                require(Record::load(state, STATE).map_err(|error| error.to_string())?.as_ref() == Some(&original),
                    "Approval record changed before slot fallback")?;
                require(boot_write::matches(&accepted, approved).unwrap_or(false), "Accepted boot changed before fallback")?;
                if late {
                    saved.save(state, STATE).map_err(|error| error.to_string())?;
                    policy_store::record_critical(state, &release, &boot).map_err(|error| error.to_string())?;
                }
                Ok(())
            },
            || {
                require(boot_write::matches(&accepted, approved).unwrap_or(false), "Accepted boot changed during fallback")?;
                Ok(())
            },
            || {
                let actual = Record::load(state, STATE).map_err(|error| error.to_string())?;
                if actual.as_ref() == Some(&original) { return Ok(()); }
                require(late && actual.as_ref() == Some(&saved), "Approval record changed outside this transaction")?;
                original.save(state, STATE).map_err(|error| error.to_string())?;
                policy_store::record_critical(state, &release, &boot).map_err(|error| error.to_string())
            })?;
        for disk in staging::reloaded(&disks, &verified)? {
            gpt_slots::require_fallback(&disk.disk.parts, good)?;
        }
    }
    require(lun.query()? == good, "Fallback UFS selection changed before reboot")?;
    let accepted = device::boot_partition(&devices.slots[good.index()], false)?;
    require(boot_write::matches(&accepted, approved).unwrap_or(false), "Accepted boot changed before fallback reboot")?;
    println!("Accepted slot selected. Trial state retained until the accepted kernel boots.");
    if !allowed(config, state, current)? {
        println!("Rollback policy changed after selection. Reboot skipped.");
        return Ok(());
    }
    request_reboot()
}
