// SPDX-License-Identifier: MIT
// Identify the measured Uke UFS topology and the admitted early-boot cohort.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::ffi::CStr;
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::block;
use crate::install_profile::{inspect_root, stored::lock_file, Filesystem, Profile};
use crate::sha256::{sha256, Hash};
use crate::state::decimal;

use super::boot_image::BOOT_CAPACITY;
use super::gpt_disk::Disk;
use super::record::digest;
use super::transaction::{release_token, require};

type Result<T> = std::result::Result<T, String>;
const CONTROLLER: &str = "/1d84000.ufshc/";
const BLKSSZGET: libc::c_ulong = 0x1268;
const FIRMWARE: &[&str] = &[
    "xbl", "xbl_config", "xbl_config_nof", "multiimgqti", "multiimgoem", "uefi", "aop",
    "aop_config", "tz", "hyp", "abl", "devcfg", "qupfw", "uefisecapp", "imagefv",
    "shrm", "cpucp", "keymaster", "featenabler", "cpucp_dtb", "pvmfw",
];
const QUALIFIED_COHORT: &str = "7aa233025d51221ff142c8940d696671e18e2d53c82611683fb9610d070f47c7";

pub(super) fn compatible(value: &str, expected: &str) -> bool {
    let Some(value) = value.strip_suffix('\0') else { return false };
    value.split('\0').any(|item| item == expected)
}

pub(super) fn board(root: &Path) -> bool {
    text(&root.join("sys/firmware/devicetree/base/compatible"), 4096)
        .is_ok_and(|value| compatible(&value, "xiaomi,uke") && compatible(&value, "qcom,sm7675"))
}

pub(crate) fn root_profile(cmdline: &str) -> Result<Profile> {
    let mut root = None;
    for selector in cmdline.split_ascii_whitespace().filter_map(|word| word.strip_prefix("root=")) {
        require(root.is_none(), "Multiple root selectors")?;
        root = Some(match selector {
            "PARTLABEL=linux" => Profile::Linux,
            "PARTLABEL=userdata" => Profile::Userdata,
            _ => return Err("Unsupported root selector".into()),
        });
    }
    root.ok_or_else(|| "Exact PARTLABEL root selector required".into())
}

fn controller_path(canonical: &Path) -> Result<PathBuf> {
    const INVALID: &str = "Only the measured Uke physical UFS controller is supported";
    let actual = canonical.to_str().ok_or(INVALID)?;
    let delimiter = actual.find(CONTROLLER).ok_or(INVALID)? + CONTROLLER.len();
    require(actual[delimiter..].contains("/block/") && !actual.contains("/virtual/"), INVALID)?;
    Ok(PathBuf::from(&actual[..delimiter - 1]))
}

pub(super) fn text(path: &Path, ceiling: u64) -> Result<String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path).map_err(|error| error.to_string())?;
    let mut text = String::new();
    file.take(ceiling + 1).read_to_string(&mut text).map_err(|error| error.to_string())?;
    require(text.len() as u64 <= ceiling, "Storage observation exceeds its limit")?;
    Ok(text)
}

pub(super) fn devno(value: &str) -> Result<libc::dev_t> {
    let (major, minor) = value.trim_ascii_end().split_once(':').ok_or("Invalid partition identity")?;
    let number = |part: &str| u32::try_from(decimal(part)?).map_err(|_| "Invalid partition identity".to_owned());
    Ok(libc::makedev(number(major)?, number(minor)?))
}

#[derive(Clone, Debug)]
pub(crate) struct Partition {
    name: String,
    device: libc::dev_t,
    controller: PathBuf,
    lun: PathBuf,
}

impl Partition {
    pub(super) fn controller(&self) -> &Path {
        &self.controller
    }

    pub(super) fn device(&self) -> (u32, u32) {
        (libc::major(self.device), libc::minor(self.device))
    }

    pub(super) fn lun(&self) -> &Path {
        &self.lun
    }
}

pub(super) fn optional_partition(sys: &Path, label: &str) -> Result<Option<Partition>> {
    let mut matched = None;
    for entry in fs::read_dir(sys).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.path().join("partition").exists() {
            continue;
        }
        let uevent = text(&entry.path().join("uevent"), 8192)?;
        let mut names = uevent.split_terminator('\n').filter_map(|line| line.strip_prefix("PARTNAME="));
        let record = names.next();
        if record != Some(label) && !names.clone().any(|name| name == label) {
            continue;
        }
        require(names.next().is_none(), "Ambiguous physical partition name in sysfs")?;
        if matched.is_some() {
            return Err(format!("Duplicate physical {label} partition"));
        }
        let name = entry.file_name().into_string().map_err(|_| "Invalid partition identity")?;
        require(release_token(&name), "Invalid partition identity")?;
        let device = devno(&text(&entry.path().join("dev"), 64)?)?;
        let physical = entry.path().canonicalize().map_err(|_| "Only the measured Uke physical UFS controller is supported")?;
        let controller = controller_path(&physical)?;
        let lun = physical.parent().ok_or("Missing Uke UFS LUN")?.to_path_buf();
        matched = Some(Partition { name, device, controller, lun });
    }
    Ok(matched)
}

pub(crate) fn partition(sys: &Path, label: &str) -> Result<Partition> {
    optional_partition(sys, label)?.ok_or_else(|| format!("Physical {label} partition unavailable"))
}

fn open_block(part: &Partition, writable: bool, exclusive: bool) -> io::Result<(File, u64)> {
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK | if exclusive { libc::O_EXCL } else { 0 };
    let file = OpenOptions::new().read(true).write(writable).custom_flags(flags)
        .open(Path::new("/dev").join(&part.name))?;
    let capacity = block::capacity(&file, part.device)?;
    Ok((file, capacity))
}

pub(crate) fn boot_partition(part: &Partition, writable: bool) -> Result<File> {
    let (file, capacity) = open_block(part, writable, true).map_err(|_| "Boot partition identity/capacity differs")?;
    require(capacity == BOOT_CAPACITY as u64, "Boot partition identity/capacity differs")?;
    Ok(file)
}

pub(super) fn readonly_partition(part: &Partition) -> io::Result<(File, u64)> {
    open_block(part, false, false)
}

pub(super) struct BootPair {
    pub(super) slots: [Partition; 2],
    pub(super) root: Partition,
    pub(super) filesystem: Filesystem,
}

impl BootPair {
    pub(super) fn open(sys: &Path) -> Result<Self> {
        let a = partition(sys, "boot_a")?;
        let b = partition(sys, "boot_b")?;
        let root = partition(sys, "userdata")?;
        let (mount, profile) = inspect_root()?;
        require(mount.writable && mount.device == root.device() && profile == Profile::Userdata,
            "Running root must be the physical writable userdata partition")?;
        require(a.controller() == root.controller() && b.controller() == root.controller()
            && a.device() != b.device() && a.device() != root.device() && b.device() != root.device(),
            "Boot slots and userdata must be distinct partitions on the Uke UFS controller")?;
        Ok(Self { slots: [a, b], root, filesystem: mount.filesystem })
    }
}

pub(super) fn read_boot(file: &File) -> Result<Vec<u8>> {
    let mut bytes = vec![0; BOOT_CAPACITY];
    file.read_exact_at(&mut bytes, 0).map_err(|_| "Incomplete boot partition read")?;
    Ok(bytes)
}

pub(crate) fn running_release() -> Result<String> {
    let mut info = MaybeUninit::<libc::utsname>::uninit();
    require(unsafe { libc::uname(info.as_mut_ptr()) } == 0, "Running kernel identity unavailable")?;
    let info = unsafe { info.assume_init() };
    let value = unsafe { CStr::from_ptr(info.release.as_ptr()) }.to_str().ok().filter(|value| release_token(value))
        .ok_or("Running kernel identity unavailable")?;
    Ok(value.into())
}

pub(super) fn boot_id() -> Result<String> {
    let value = text(Path::new("/proc/sys/kernel/random/boot_id"), 64)?;
    let boot = value.strip_suffix('\n').filter(|boot| crate::boot_notice::valid_boot_id(boot))
        .ok_or("Missing or invalid boot identity")?;
    Ok(boot.to_owned())
}

fn lock_metadata(file: &File) -> io::Result<()> {
    for attempt in 0..=50 {
        match lock_file(file, false) {
            Ok(()) => return Ok(()),
            Err(error) if attempt == 50
                || !matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => return Err(error),
            Err(_) => {
                if attempt == 0 {
                    eprintln!("UFS slot metadata is busy; waiting up to five seconds before refusing the update");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    unreachable!()
}

pub(crate) struct MetadataDisk {
    pub(crate) name: String,
    pub(crate) disk: Disk,
}

pub(crate) fn metadata_disks(sys: &Path, running_boot: &Partition, allow_backup_crc: bool) -> Result<Vec<MetadataDisk>> {
    let controller = running_boot.controller();
    let mut labels = BTreeMap::new();
    for entry in fs::read_dir(sys).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.path().join("partition").exists() {
            continue;
        }
        let physical = entry.path().canonicalize().map_err(|error| error.to_string())?;
        if !physical.starts_with(controller) {
            continue;
        }
        let uevent = text(&entry.path().join("uevent"), 8192)?;
        for label in uevent.split_terminator('\n').filter_map(|row| row.strip_prefix("PARTNAME=")) {
            require(labels.insert(label.to_owned(), physical.clone()).is_none(), "Duplicate physical partition label")?;
        }
    }

    let mut devices = BTreeSet::new();
    for (name, a) in &labels {
        if let Some(base) = name.strip_suffix("_a") {
            if let Some(b) = labels.get(&format!("{base}_b")) {
                if let Some(parent) = a.parent().filter(|&parent| Some(parent) == b.parent()) {
                    devices.insert(parent);
                }
            }
        }
    }
    require((1..=8).contains(&devices.len()), "UFS slot metadata unavailable")?;
    let mut result = Vec::with_capacity(devices.len());
    for path in devices {
        let name = path.file_name().and_then(|part| part.to_str()).filter(|part| release_token(part))
            .ok_or("Invalid UFS disk identity")?;
        let disk = Partition {
            name: name.to_owned(),
            device: devno(&text(&path.join("dev"), 64)?)?,
            controller: controller.to_owned(),
            lun: path.to_path_buf(),
        };
        let (file, capacity) = open_block(&disk, true, false).map_err(|_| "Physical UFS GPT descriptor identity/capacity unavailable")?;
        let mut sector = 0u32;
        require(unsafe { libc::ioctl(file.as_raw_fd(), BLKSSZGET, &mut sector) } == 0,
            "Physical UFS GPT descriptor identity/capacity unavailable")?;
        lock_metadata(&file).map_err(|error| format!("Cannot lock the physical UFS GPT descriptor: {error}"))?;
        result.push(MetadataDisk {
            name: disk.name,
            disk: Disk::read(&file, capacity, u64::from(sector), allow_backup_crc)?,
        });
    }
    Ok(result)
}

fn firmware_hash(mut file: File, capacity: u64) -> Result<String> {
    require(capacity > 0 && capacity <= BOOT_CAPACITY as u64, "Cannot verify paired early firmware")?;
    let mut hash = Hash::new()?;
    let mut done = 0;
    let mut buffer = [0u8; 65536];
    while done < capacity {
        let count = (capacity - done).min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..count]).map_err(|_| "Incomplete file or block read")?;
        hash.update(&buffer[..count])?;
        done += count as u64;
    }
    hash.finish()
}

pub(crate) fn admitted_firmware(hashes: &BTreeMap<String, String>) -> Result<bool> {
    require(hashes.len() == 2 * FIRMWARE.len(), "Incomplete early firmware inventory")?;
    let mut identical = true;
    let mut canonical = String::new();
    for name in FIRMWARE {
        let a = format!("{name}_a");
        let b = format!("{name}_b");
        let entry = |key: &str| hashes.get(key).filter(|hash| digest(hash)).ok_or("Malformed early firmware inventory");
        let hash_a = entry(&a)?;
        let hash_b = entry(&b)?;
        identical &= hash_a == hash_b;
        use std::fmt::Write;
        writeln!(&mut canonical, "{a}={hash_a}\n{b}={hash_b}").expect("formatting into String");
    }
    if identical {
        return Ok(true);
    }
    Ok(sha256(canonical.as_bytes())? == QUALIFIED_COHORT)
}

pub(crate) fn verify_early_firmware(sys: &Path) -> Result<()> {
    let mut hashes = BTreeMap::new();
    for name in FIRMWARE {
        for slot in ['a', 'b'] {
            let label = format!("{name}_{slot}");
            let part = partition(sys, &label)?;
            let (file, capacity) = open_block(&part, false, false).map_err(|_| "Cannot verify paired early firmware")?;
            hashes.insert(label, firmware_hash(file, capacity)?);
        }
    }
    require(admitted_firmware(&hashes)?,
        "Early firmware slots differ outside the entry-tested cohort; separately qualify the alternate boot chain")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_foreign_controller_and_ambiguous_root_identity() {
        let path = Path::new("/sys/devices/platform/soc/1d84000.ufshc/host0/target0/block/sda/sda1");
        assert_eq!(controller_path(path).unwrap(), Path::new("/sys/devices/platform/soc/1d84000.ufshc"));
        assert!(controller_path(Path::new("/sys/devices/virtual/1d84000.ufshc/host0/block/sda/sda1")).is_err());
        assert!(controller_path(Path::new("/sys/devices/platform/1d85000.ufshc/host0/block/sda/sda1")).is_err());
        assert_eq!(root_profile("root=PARTLABEL=userdata quiet"), Ok(Profile::Userdata));
        assert!(root_profile("root=PARTLABEL=userdata root=PARTLABEL=linux").is_err());
        assert!(root_profile("root=/dev/sda3").is_err());
        assert_eq!(devno("8:3\n").unwrap(), libc::makedev(8, 3));
        assert!(devno("8:3\n12").is_err());
    }

    #[test]
    fn requires_complete_paired_early_firmware_and_refuses_unknown_differences() {
        let mut hashes: BTreeMap<String, String> = FIRMWARE.iter().flat_map(|name| {
            ['a', 'b'].map(|slot| (format!("{name}_{slot}"), "a".repeat(64)))
        }).collect();
        assert!(admitted_firmware(&hashes).unwrap());
        hashes.insert("uefi_b".into(), "b".repeat(64));
        assert!(!admitted_firmware(&hashes).unwrap());
        hashes.remove("uefi_b");
        assert!(admitted_firmware(&hashes).is_err());
    }

    #[test]
    fn partition_identity_distinguishes_luns_and_refuses_duplicate_name_fields() {
        let fixture = crate::install_profile::stored::tests::Scratch::new();
        let sys = fixture.0.join("class/block");
        fs::create_dir_all(&sys).unwrap();
        let controller = fixture.0.join("devices/platform/1d84000.ufshc");
        for (index, label, lun, node) in [(1, "linux", "sda", "sda1"), (2, "uke_boot_state", "sda", "sda2"),
                                         (3, "misc", "sdb", "sdb3")] {
            let target = controller.join("host0/block").join(lun).join(node);
            fs::create_dir_all(&target).unwrap();
            fs::write(target.join("partition"), format!("{index}\n")).unwrap();
            fs::write(target.join("dev"), format!("8:{index}\n")).unwrap();
            fs::write(target.join("uevent"), format!("PARTNAME={label}\n")).unwrap();
            std::os::unix::fs::symlink(&target, sys.join(node)).unwrap();
        }
        let linux = partition(&sys, "linux").unwrap();
        let state = partition(&sys, "uke_boot_state").unwrap();
        let misc = partition(&sys, "misc").unwrap();
        assert_eq!(linux.lun(), state.lun());
        assert_eq!(linux.controller(), misc.controller());
        assert_ne!(linux.lun(), misc.lun());
        fs::write(sys.join("sdb3/uevent"), "PARTNAME=other\nPARTNAME=misc\n").unwrap();
        assert!(partition(&sys, "misc").is_err());
    }
}
