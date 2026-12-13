// SPDX-License-Identifier: MIT
// Keep shared installations outside the legacy in-place Fedora writer.

use std::fs;
use std::io;
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::boot_notice::valid_boot_id;
use crate::install_profile::{inspect_root, Filesystem, Profile};
use crate::process::{capture, rpm_matches};

use super::acceptance::Error;
use super::{bundle, device, slot};

const STATUS: &str = "/run/uke-boot-selector/status";
const BACKEND: &str = "/usr/libexec/uke-shared-kernel-backend";
const CAPABILITY: &str = "uke-shared-kernel-backend(cohort-v1)";
const VIRTUAL_AB_OFFSET: u64 = 32768;
const VIRTUAL_AB_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Operation<'a> {
    Stage { release: Option<&'a str>, preview: bool, automatic: bool },
    Confirm { boot: Option<&'a str> },
    Return { boot: Option<&'a str> },
}

impl Operation<'_> {
    pub(super) fn automatic(self) -> bool {
        matches!(self, Self::Stage { automatic: true, preview: false, .. })
    }

    fn arguments(self, registration: &str, boot: &str) -> Vec<String> {
        let mut args = vec![
            match self {
                Self::Stage { preview: true, .. } => "check",
                Self::Stage { preview: false, .. } => "stage",
                Self::Confirm { .. } => "confirm-fedora",
                Self::Return { .. } => "fallback",
            }.into(),
            registration.into(),
            boot.into(),
        ];
        if let Self::Stage { release, .. } = self {
            args.push(release.unwrap_or("installed").into());
        }
        args
    }
}

fn backend_package() -> bool {
    let mut query = Command::new("/usr/bin/rpm");
    query.args(["-qf", "--qf", "[%{PROVIDENAME}\\t%{PROVIDEVERSION}\\n]", BACKEND]);
    capture(&mut query, Duration::from_secs(5), 65_536).is_ok_and(|(status, output)|
        status.success() && std::str::from_utf8(&output).is_ok_and(|value| rpm_matches(value, CAPABILITY, "1")))
}

pub(super) fn state_partition() -> Result<Option<device::Partition>, String> {
    let sys = Path::new("/sys/class/block");
    let Some(state) = device::optional_partition(sys, "uke_boot_state")? else { return Ok(None) };
    let (_, capacity) = device::readonly_partition(&state).map_err(|error| error.to_string())?;
    if capacity != 4 * 1024 * 1024 {
        return Err("The shared boot state partition does not match its registered size".into());
    }
    Ok(Some(state))
}

fn registration<'a>(status: &'a str, boot: &str) -> Option<&'a str> {
    let mut fields = status.split_terminator('\n');
    if !status.ends_with('\n') || fields.next()? != "uke-boot-selector-v1" {
        return None;
    }
    let uuid = fields.next()?;
    if !valid_boot_id(uuid) || fields.next()? != boot || fields.count() != 6 {
        return None;
    }
    Some(uuid)
}

// AOSP misc_virtual_ab_message v2, stored at the start of misc system space.
fn idle_virtual_ab(record: &[u8; VIRTUAL_AB_BYTES]) -> Result<(), &'static str> {
    if record[0] != 2 || record[1..5] != 0x5674_0ab0u32.to_le_bytes()
        || record[6] > 1 || record[7..].iter().any(|byte| *byte != 0)
    {
        return Err("Android Virtual A/B status is missing or malformed");
    }
    match record[5] {
        0 => Ok(()),
        1 => Err("Android snapshot merge status is unknown"),
        2 => Err("Android has a staged snapshot"),
        3 => Err("Android has a snapshot merge in progress"),
        4 => Err("Android has a cancelled snapshot to reconcile"),
        _ => Err("Android Virtual A/B status is unsupported"),
    }
}

fn no_snapshot_mappers(sys: &Path) -> Result<(), Error> {
    for entry in fs::read_dir(sys)? {
        let entry = entry?;
        let mapper = entry.path().join("dm");
        if !mapper.try_exists()? { continue; }
        let name = device::text(&mapper.join("name"), 512)?;
        let uuid = device::text(&mapper.join("uuid"), 512)?;
        if ["-cow", "-snap", "snapshot"].iter().any(|tag| name.contains(tag))
            || uuid.contains("snapshot")
        {
            return Err("An Android snapshot or COW mapper is present".into());
        }
    }
    Ok(())
}

fn admit_android_slot_action(sys: &Path, linux: &device::Partition) -> Result<(), Error> {
    let command = device::text(Path::new("/proc/cmdline"), 8192)?;
    let bootconfig_path = Path::new("/proc/bootconfig");
    let bootconfig = if bootconfig_path.try_exists()? {
        device::text(bootconfig_path, 16384)?
    } else {
        String::new()
    };
    slot::shared_current(&command, &bootconfig)?;
    let misc = device::partition(sys, "misc")?;
    if misc.lun() != linux.lun() {
        return Err("Android misc is outside the registered Fedora UFS LUN".into());
    }
    let (partition, capacity) = device::readonly_partition(&misc)?;
    if capacity < VIRTUAL_AB_OFFSET + VIRTUAL_AB_BYTES as u64 {
        return Err("Android misc is too small for the Virtual A/B record".into());
    }
    let mut first = [0; VIRTUAL_AB_BYTES];
    let mut last = [0; VIRTUAL_AB_BYTES];
    let mut reboot = [0; 32];
    partition.read_exact_at(&mut reboot, 0)?;
    if reboot[0] != 0 {
        return Err("Android has a pending special boot command in misc".into());
    }
    partition.read_exact_at(&mut first, VIRTUAL_AB_OFFSET)?;
    idle_virtual_ab(&first)?;
    no_snapshot_mappers(sys)?;
    partition.read_exact_at(&mut last, VIRTUAL_AB_OFFSET)?;
    partition.read_exact_at(&mut reboot, 0)?;
    if first != last || reboot[0] != 0 {
        return Err("Android Virtual A/B status changed during inspection".into());
    }
    Ok(())
}

pub(super) fn perform(operation: Operation<'_>, state: &device::Partition) -> Result<(), Error> {
    let (root, profile) = inspect_root()?;
    let sys = Path::new("/sys/class/block");
    let linux = device::partition(sys, "linux")?;
    if profile != Profile::Linux || root.filesystem != Filesystem::Ext4 || !root.writable ||
        root.device != linux.device() || state.lun() != linux.lun() {
        return Err("Shared staging requires the registered writable Fedora root and state LUN".into());
    }
    let boot = device::boot_id()?;
    if matches!(operation, Operation::Confirm { boot: Some(id) } | Operation::Return { boot: Some(id) } if id != boot) {
        return Err("Stale shared boot notification".into());
    }
    let status = match fs::symlink_metadata(STATUS) {
        Ok(_) => {
            let file = bundle::trusted_file(Path::new(STATUS))?;
            let bytes = bundle::trusted_bytes(file, 512)?;
            String::from_utf8(bytes).map_err(|_| "Invalid shared boot publication")?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let Some(uuid) = registration(&status, &boot) else {
        if operation.automatic() {
            println!("Shared kernel staging deferred until the current Android and Fedora layout is verified.");
            return Ok(());
        }
        return Err("The current boot has no verified Android and Fedora layout publication".into());
    };
    let metadata = fs::metadata(Path::new("/dev/disk/by-partuuid").join(uuid))?;
    if (libc::major(metadata.rdev()), libc::minor(metadata.rdev())) != state.device() ||
        !metadata.file_type().is_block_device() {
        return Err("Shared boot publication points to another state partition".into());
    }
    match admit_android_slot_action(sys, &linux) {
        Ok(()) => (),
        Err(Error::Operation(reason)) if operation.automatic() => {
            println!("Shared kernel staging deferred. {reason}");
            return Ok(());
        }
        Err(error) => return Err(error),
    }
    let provider = match fs::symlink_metadata(BACKEND) {
        Ok(_) => bundle::trusted_file(Path::new(BACKEND))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound && operation.automatic() => {
            println!("Shared kernel staging deferred until a qualified Android cohort backend is installed.");
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    if provider.metadata()?.mode() & 0o100 == 0 || !backend_package() {
        return Err("The shared Android cohort writer is not an admitted installed provider".into());
    }
    // A platform writer owns the live OTA lease and the entire hardware
    // transaction. Do not impose a time limit that could kill a slot write.
    let status = Command::new(BACKEND).env_clear().env("LC_ALL", "C")
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").args(operation.arguments(uuid, &boot)).status()?;
    if status.success() { Ok(()) } else { Err(format!("Shared kernel operation failed: {status}").into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "6d30d115-e151-47ab-9fde-1d043eda6566";
    const BOOT: &str = "f1d24775-385b-40a1-a8a5-0ec3f5036cfa";

    #[test]
    fn shared_status_is_bound_to_this_boot() {
        let marker = format!("uke-boot-selector-v1\n{ID}\n{BOOT}\nmenu\nfedora\n5\n0\nandroid\n42\n");
        assert_eq!(registration(&marker, BOOT), Some(ID));
        assert_eq!(registration(&marker, ID), None);
        assert_eq!(registration(marker.trim_end(), BOOT), None);
    }

    #[test]
    fn shared_update_requests_use_the_installed_candidate() {
        let auto = Operation::Stage { release: None, preview: false, automatic: true };
        assert!(auto.automatic());
        assert_eq!(auto.arguments(ID, BOOT), ["stage", ID, BOOT, "installed"]);
        let explicit = Operation::Stage { release: Some("7.3.8-32-unstable"), preview: true, automatic: false };
        assert_eq!(explicit.arguments(ID, BOOT), ["check", ID, BOOT, "7.3.8-32-unstable"]);
        assert!(!explicit.automatic());
        assert_eq!(Operation::Confirm { boot: None }.arguments(ID, BOOT), ["confirm-fedora", ID, BOOT]);
    }

    #[test]
    fn refuses_missing_or_non_idle_android_virtual_ab_records() {
        let mut record = [0; VIRTUAL_AB_BYTES];
        assert!(idle_virtual_ab(&record).is_err());
        record[0] = 2;
        record[1..5].copy_from_slice(&0x5674_0ab0u32.to_le_bytes());
        assert_eq!(idle_virtual_ab(&record), Ok(()));
        record[6] = 1;
        assert_eq!(idle_virtual_ab(&record), Ok(()));
        for status in [1, 2, 3, 4, 5, 255] {
            record[5] = status;
            assert!(idle_virtual_ab(&record).is_err());
        }
        record[5] = 0;
        record[7] = 1;
        assert!(idle_virtual_ab(&record).is_err());
        record[7] = 0;
        record[6] = 2;
        assert!(idle_virtual_ab(&record).is_err());
    }

    #[test]
    fn refuses_snapshot_device_mappers_without_rejecting_an_ordinary_mapper() {
        let fixture = crate::install_profile::stored::tests::Scratch::new();
        let mapper = fixture.0.join("dm-0/dm");
        fs::create_dir_all(&mapper).unwrap();
        fs::write(mapper.join("name"), "ordinary-volume\n").unwrap();
        fs::write(mapper.join("uuid"), "plain-device\n").unwrap();
        assert!(no_snapshot_mappers(&fixture.0).is_ok());
        fs::write(mapper.join("name"), "system_b-cow\n").unwrap();
        assert!(no_snapshot_mappers(&fixture.0).is_err());
        fs::write(mapper.join("name"), "system_b\n").unwrap();
        fs::write(mapper.join("uuid"), "snapshot-system_b\n").unwrap();
        assert!(no_snapshot_mappers(&fixture.0).is_err());
    }
}
