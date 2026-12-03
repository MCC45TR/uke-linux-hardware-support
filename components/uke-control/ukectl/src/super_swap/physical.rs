// SPDX-License-Identifier: MIT
// Physical UFS descriptor admission from the retained Uke super selector.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::block;

use super::{Layout, Phase, SlotSelection, read_topology};

const TABLET_UFS: &str = "devices/platform/soc/1d84000.ufshc";
const TABLET_DRIVER: &str = "bus/platform/drivers/ufshcd-qcom";
const BLKSSZGET: libc::c_ulong = 0x1268;
const SYS: &str = "/sys";
const DEV: &str = "/dev";

fn require(condition: bool, message: &'static str) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| io::Error::other(message))
}

fn bounded(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    require(bytes.len() <= limit, "physical device metadata exceeds bounds")?;
    Ok(bytes)
}

fn sys_value(path: &Path, limit: usize) -> io::Result<String> {
    String::from_utf8(bounded(path, limit)?).map_err(|_| io::Error::other("invalid sysfs text"))
}

fn decimal(value: &str, digits: usize, zero: bool) -> Option<u64> {
    if value.is_empty() || value.len() > digits || !value.bytes().all(|byte| byte.is_ascii_digit())
        || (value.starts_with('0') && (!zero || value.len() != 1))
    {
        return None;
    }
    value.parse().ok()
}

fn sdev(value: &str) -> Option<(&str, &str)> {
    let suffix = value.strip_prefix("sd")?;
    let digits = suffix.find(|character: char| !character.is_ascii_lowercase())?;
    if digits == 0 {
        return None;
    }
    let division = digits + 2;
    let (disk, number) = value.split_at(division);
    decimal(number, 6, false)?;
    Some((disk, number))
}

fn event_matches(text: &str) -> bool {
    text.split_terminator('\n').any(|line| line == "PARTNAME=super")
}

fn unique(sys_block: &Path) -> io::Result<PathBuf> {
    let mut result = None;
    for entry in fs::read_dir(sys_block)? {
        let entry = entry?.path();
        let content = match sys_value(&entry.join("uevent"), 8192) {
            Ok(content) => content,
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied) => continue,
            Err(error) => return Err(error),
        };
        if event_matches(&content) {
            require(result.is_none(), "a unique super partition is required")?;
            result = Some(entry);
        }
    }
    result.ok_or_else(|| io::Error::other("a unique super partition is required"))
}

struct Identity {
    devname: String,
    number: String,
    device: libc::dev_t,
}

fn parse_event(lines: &str) -> io::Result<Identity> {
    let mut fields = BTreeMap::new();
    for (key, value) in lines.split_terminator('\n').filter_map(|line| line.split_once('=')) {
        if matches!(key, "MAJOR" | "MINOR" | "DEVNAME" | "DEVTYPE" | "PARTN" | "PARTNAME") {
            require(fields.insert(key, value).is_none(), "duplicate device event field")?;
        }
    }
    let bad = || io::Error::other("invalid physical partition identity");
    let value = |key| fields.get(key).copied().ok_or_else(bad);
    let name = value("DEVNAME")?;
    let number = value("PARTN")?;
    let major = decimal(value("MAJOR")?, 9, true).ok_or_else(bad)? as u32;
    let minor = decimal(value("MINOR")?, 9, true).ok_or_else(bad)? as u32;
    let device = libc::makedev(major, minor);
    require(value("PARTNAME")? == "super" && value("DEVTYPE")? == "partition"
        && decimal(number, 6, false).is_some() && sdev(name).is_some_and(|(_, suffix)| suffix == number)
        && (libc::major(device), libc::minor(device)) == (major, minor),
        "invalid physical partition identity")?;
    Ok(Identity { devname: name.to_owned(), number: number.to_owned(), device })
}

pub(super) fn notation(device: libc::dev_t) -> String {
    format!("{}:{}", libc::major(device), libc::minor(device))
}

fn sector(file: &File) -> io::Result<u32> {
    let mut sector = 0u32;
    if unsafe { libc::ioctl(file.as_raw_fd(), BLKSSZGET, &mut sector) } == 0 {
        Ok(sector)
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(super) struct Physical {
    pub(super) file: File,
    pub(super) device: libc::dev_t,
    pub(super) capacity: u64,
}

fn same_device(path: &Path, device: libc::dev_t) -> bool {
    path.metadata().is_ok_and(|metadata| metadata.file_type().is_block_device() && metadata.rdev() == device)
}

pub(super) fn root() -> io::Result<()> {
    require(unsafe { libc::geteuid() } == 0, "root is required")
}

pub(super) fn physical() -> io::Result<Physical> {
    root()?;
    let sys = Path::new(SYS);
    let dev = Path::new(DEV);
    let compatible = bounded(&sys.join("firmware/devicetree/base/compatible"), 1024)?;
    require(compatible.ends_with(&[0]), "unterminated compatible property")?;
    let board = |target: &[u8]| compatible.split(|&byte| byte == 0).any(|name| name == target);
    require(board(b"xiaomi,uke") && board(b"qcom,sm7675"), "not the measured Uke board or SoC")?;

    let selected = unique(&sys.join("class/block"))?;
    let node = selected.canonicalize()?;
    let controller = sys.join(TABLET_UFS);
    require(node.starts_with(&controller) && node.join("partition").is_file() && !node.join("dm").exists(),
        "super is outside the physical Uke UFS partition tree")?;
    require(controller.join("driver").canonicalize()? == sys.join(TABLET_DRIVER), "UFS controller driver differs")?;
    let identity = parse_event(&sys_value(&node.join("uevent"), 8192)?)?;
    let (disk, _) = sdev(&identity.devname).ok_or_else(|| io::Error::other("unexpected UFS disk name"))?;
    let parent = node.parent().ok_or_else(|| io::Error::other("missing physical disk parent"))?;
    require(node.file_name().is_some_and(|name| name == identity.devname.as_str())
        && parent.file_name().is_some_and(|name| name == disk)
        && parent.parent().and_then(Path::file_name).is_some_and(|name| name == "block")
        && !parent.join("partition").exists()
        && sys_value(&node.join("partition"), 64)?.trim_end_matches('\n') == identity.number,
        "partition number or physical path disagrees with uevent")?;
    require(sys_value(&parent.join("queue/logical_block_size"), 64)?.trim_end_matches('\n') == "4096", "unexpected UFS logical sector size")?;
    let device = notation(identity.device);
    require(sys.join("dev/block").join(&device).canonicalize()? == node
        && sys_value(&node.join("dev"), 64)?.trim_end_matches('\n') == device,
        "sysfs device identities disagree")?;
    let original_size = sys_value(&node.join("size"), 64)?;
    let sectors = decimal(original_size.trim_end_matches('\n'), 11, false)
        .ok_or_else(|| io::Error::other("invalid physical sector count"))?;
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dev.join(&identity.devname))?;
    let capacity = block::capacity(&file, identity.device)?;
    require(capacity == sectors * 512 && sector(&file)? == 4096 && capacity % 4096 == 0
        && capacity <= 2 * 1024 * 1024 * 1024 * 1024,
        "opened capacity or sector size disagrees with sysfs")?;
    require(same_device(&dev.join("disk/by-partlabel/super"), identity.device),
        "partition-name link differs from the opened device")?;
    require(selected.canonicalize()? == node && sys_value(&node.join("dev"), 64)?.trim_end_matches('\n') == device
        && sys_value(&node.join("size"), 64)? == original_size, "physical identity changed while opening")?;
    Ok(Physical { file, device: identity.device, capacity })
}

pub fn describe(verify: bool) -> io::Result<Value> {
    let source = physical()?;
    let mut data = if verify {
        read_topology(&source.file, Layout::new(source.capacity, Phase::Ready)?, SlotSelection::All)?.json()
    } else {
        json!({})
    };
    let identity = json!({
        "physical_ufs_selection_verified": true,
        "physical_selection": {"schema_version": 1, "board": "xiaomi,uke", "soc": "qcom,sm7675",
            "controller": "1d84000.ufshc", "partition_name": "super",
            "device_major_minor": notation(source.device), "capacity_bytes": source.capacity,
            "logical_sector_bytes": 4096, "opened_readonly": true},
        "linux_layout_verified": verify, "metadata_authenticity_verified": false,
        "operating_system_verified": false, "partition_write_executed": false,
        "root_switch_executed": false, "crypto_or_resume_executed": false
    });
    data.as_object_mut().expect("topology object").extend(identity.as_object().expect("identity object").clone());
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_event_requires_exact_unique_sdev_fields() {
        let good = "MAJOR=8\nMINOR=20\nDEVNAME=sdb4\nDEVTYPE=partition\nPARTN=4\nPARTNAME=super\n";
        assert_eq!(notation(parse_event(good).unwrap().device), "8:20");
        for bad in [
            good.replace("8\n", "08\n"),
            good.replace("sdb4", "dm-4"),
            good.replace("PARTN=4", "PARTN=5"),
            good.replace("super", "super_b"),
            format!("{good}PARTNAME=super\n"),
        ] {
            assert!(parse_event(&bad).is_err());
        }
        assert!(event_matches("OTHER=x\nPARTNAME=super"));
        assert!(!event_matches("PARTNAME=super_b\n"));
    }
}
