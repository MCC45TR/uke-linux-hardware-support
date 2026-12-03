// SPDX-License-Identifier: MIT
// Explicit current-B updates and the legacy Linux-root boot contract.

use std::ffi::{CStr, CString};
use std::path::Path;

use crate::install_profile::{inspect_root, stored::Directory, Profile};
use crate::sha256::sha256;

use super::{boot_image, boot_profile, boot_write, bundle, device, firmware, package, policy_store, slot};
use super::guard::ProtectedWrite;
use super::record::{Observation, Record};
use super::transaction::{require, Slot};

type Result<T> = std::result::Result<T, String>;
const STATE: &CStr = c"userdata.state";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operation {
    LinuxRoot,
    Current,
    Restore,
}

// The caller owns the updater lock and verifies its managed firmware contract.
pub(super) fn update(
    state: &Directory, config: &Directory, path: &Path, operation: Operation, apply: bool,
) -> Result<()> {
    let (root_mount, profile) = inspect_root()?;
    let current_only = operation != Operation::LinuxRoot;
    require(root_mount.writable && (profile == Profile::Userdata) == current_only,
        "Updater mode does not match the physical running root")?;
    let sys = Path::new("/sys/class/block");
    let root = device::partition(sys, profile.name())?;
    let partition = device::partition(sys, "boot_b")?;
    require(root.device() == root_mount.device && root.controller() == partition.controller()
        && root.device() != partition.device(), "Root and boot_b must be distinct partitions on the measured UFS controller")?;
    let release = device::running_release()?;
    let target = path.file_name().and_then(|name| name.to_str()).ok_or("Missing target kernel release")?;
    let modules = Path::new("/usr/lib/modules");
    let file = device::boot_partition(&partition, apply)?;
    let previous = device::read_boot(&file)?;
    let mut signed = bundle::validate(path, modules, profile, &release, false, package::rpm)?;
    if operation != Operation::Restore { firmware::managed(target, apply)?; }
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let boot = device::boot_id()?;
    let current_kernel = bundle::installed_image(modules, &release)?;
    if current_only {
        let other = device::partition(sys, "boot_a")?;
        require(other.controller() == root.controller() && other.device() != root.device()
            && other.device() != partition.device(), "Alternate boot slot is not the distinct measured UFS partition")?;
        let other = device::read_boot(&device::boot_partition(&other, false)?)?;
        require(slot::identify(&cmdline, [&other, &previous], &current_kernel)? == Slot::B,
            "Explicit current-slot update requires a proven running boot_b")?;
        let keep_super = slot::super_requested(&cmdline)? && (operation != Operation::Restore
            || boot_profile::capable(boot_image::kernel(&signed.image)?));
        let vrr = policy_store::vrr(config).map_err(|error| error.to_string())?;
        boot_image::prepare_userdata(&mut signed.image, root_mount.filesystem, signed.root_selector.as_deref(), vrr, keep_super, Some(Slot::B))?;
    }
    if previous == signed.image {
        println!("boot_b already matches the verified installed bundle");
        return Ok(());
    }
    require(release != target, "A distinct kernel release is required to preserve running and rollback modules")?;
    let old = boot_image::kernel(&previous)?;
    let banner = format!("Linux version {release} ");
    require(old.windows(banner.len()).any(|bytes| bytes == banner.as_bytes()),
        "Existing boot_b does not match the running kernel. Rollback is unqualified.")?;
    require(old == current_kernel, "Installed rollback Image differs from the current boot partition")?;
    let core = modules.join(&release).join("vmlinuz");
    let groups = [("-core".into(), [(core, sha256(old)?)].into_iter().collect())].into_iter().collect();
    let owner = package::installed_files(&groups, &release, package::rpm)?;
    package::rollback_modules(&owner, package::rpm)?;
    drop(current_kernel);
    require(previous[16..20] == signed.image[16..20], "Boot OS metadata differs. Separate review is required.")?;
    let previous_hash = sha256(&previous)?;
    let next_hash = sha256(&signed.image)?;
    let saved = if current_only {
        Some(Record::load(state, STATE).map_err(|error| error.to_string())?
            .ok_or("Accept the healthy running userdata kernel before a current-slot update")?)
    } else { None };
    let current = Observation { slot: Slot::B, release: &release, image: &previous_hash, boot: &boot };
    let replacement = match (&saved, operation) {
        (Some(record), Operation::Restore) => {
            record.require_restore(current, target, &next_hash)?;
            None
        }
        (Some(record), Operation::Current) => Some(record.current_trial(current, target, &next_hash)?),
        _ => None,
    };
    if !apply {
        println!("Matched boot/module bundle and physical boot_b checks passed. No partition write.");
        return Ok(());
    }
    let _guard = ProtectedWrite::begin(state, boot_image::BOOT_CAPACITY as u64 + 16 * 1024 * 1024)?;
    firmware::color(target, &release, signed.private_color, true)?;
    require(device::boot_id()? == boot && boot_write::matches(&file, &previous).unwrap_or(false),
        "Current boot bytes or identity changed after admission")?;
    if current_only {
        require(Record::load(state, STATE).map_err(|error| error.to_string())? == saved,
            "Approval record changed after admission")?;
    }
    let name = CString::new(format!("{previous_hash}-{next_hash}-previous.img")).map_err(|error| error.to_string())?;
    if let Some(next) = &replacement {
        next.save(state, STATE).map_err(|error| error.to_string())?;
    }
    if let Err(error) = boot_write::replace_in_place(&file, &signed.image, state, &name) {
        if let Some(prior) = saved.filter(|_| replacement.is_some() && boot_write::matches(&file, &previous).unwrap_or(false)) {
            require(Record::load(state, STATE).map_err(|error| error.to_string())? == replacement,
                "Approval record changed outside the failed boot transaction")?;
            prior.save(state, STATE).map_err(|restore| format!("{error}. Restoring the approval record failed: {restore}"))?;
        }
        return Err(error.into());
    }
    println!("boot_b updated, synced and read back. Previous image retained at /var/lib/senemos/kernel-update/{}. Reboot manually.",
        name.to_string_lossy());
    Ok(())
}
