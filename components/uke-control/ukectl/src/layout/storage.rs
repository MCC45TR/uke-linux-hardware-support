// SPDX-License-Identifier: MIT AND Apache-2.0

use super::{filesystem::{self, Filesystem}, gpt};
use crate::{block, boot, state, sysfs::Sysfs, update_status::disk::sha256};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const BLKROGET: libc::c_ulong = 0x125e;
const BLKSSZGET: libc::c_ulong = 0x1268;
const BTRFS_FS_INFO: libc::c_ulong = 0x8400_941f;
const BTRFS_DEV_INFO: libc::c_ulong = 0xd000_941e;
const XFS_FS_GEOMETRY_V1: libc::c_ulong = 0x8070_5864;

fn need(value: bool, refusal: &'static str) -> Result<(), String> {
    if value { Ok(()) } else { Err(refusal.into()) }
}

fn text(path: &Path, limit: u64) -> Result<String, String> {
    let data = state::read_bounded(path, limit + 1).map_err(|_| "Cannot read required storage evidence")?;
    need(data.len() as u64 <= limit, "Storage observation exceeds its limit")?;
    String::from_utf8(data).map_err(|_| "Storage observation is not valid text".into())
}

fn numeric(path: &Path) -> Result<u64, String> { state::decimal(text(path, 32)?.trim_end_matches('\n')) }

fn canonical_block(path: &Path) -> Result<PathBuf, String> {
    let sys = path.canonicalize().map_err(|_| "Cannot resolve kernel block identity")?;
    need(sys.starts_with("/sys/devices"), "Kernel block identity escaped sysfs")?;
    Ok(sys)
}

fn node(sys: &Path) -> Result<(File, u64, u64), String> {
    let name = sys.file_name().ok_or("Invalid kernel block name")?;
    let name = name.to_str().filter(|name| !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.".contains(&byte)))
        .ok_or("Invalid kernel block name")?;
    let dev = Path::new("/dev").join(name);
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(dev)
        .map_err(|_| "Cannot open an identified block device")?;
    let meta = file.metadata().map_err(|_| "Cannot inspect an identified block device")?;
    let identity = text(&sys.join("dev"), 64)?;
    let number = meta.rdev();
    let expected = format!("{}:{}", libc::major(number), libc::minor(number));
    need(meta.file_type().is_block_device() && identity.trim_end_matches('\n') == expected, "Block device node differs from sysfs")?;
    let size = block::capacity(&file, number).map_err(|_| "Cannot read block capacity")?;
    need(numeric(&sys.join("size"))?.checked_mul(512) == Some(size), "Block device size differs from sysfs")?;
    Ok((file, number, size))
}

#[derive(Default)]
pub(super) struct Use {
    pub mounted: BTreeSet<u32>, pub swapping: BTreeSet<u32>, pub holders: BTreeSet<u32>,
    pub userdata_mount: Option<PathBuf>, pub root_index: Option<u32>,
}

pub(super) struct Storage {
    pub partition_bytes: u64,
    pub filesystem: Filesystem,
    pub disk: File,
    pub identity: Value,
    pub table: Value,
    pub usage: Use,
}

fn mountpoint(encoded: &str) -> Result<PathBuf, String> {
    let mut out = Vec::with_capacity(encoded.len());
    let mut input = encoded.bytes();
    while let Some(value) = input.next() {
        if value != b'\\' { out.push(value); continue; }
        let octal = |value: Option<u8>| value.filter(|digit| (b'0'..=b'7').contains(digit)).map(|digit| u16::from(digit - b'0'));
        let (a, b, c) = (octal(input.next()), octal(input.next()), octal(input.next()));
        let value = a.zip(b).zip(c).and_then(|((a, b), c)| u8::try_from(a * 64 + b * 8 + c).ok())
            .filter(|&value| value != 0).ok_or("Invalid mountinfo escape")?;
        out.push(value);
    }
    Ok(PathBuf::from(OsString::from_vec(out)))
}

pub(super) fn open_mount(path: &Path) -> Result<File, String> {
    OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
        .map_err(|_| "Cannot inspect mounted filesystem".into())
}

pub(super) fn word(bytes: &[u8], offset: usize) -> u64 { u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("bounded filesystem ABI field")) }

pub(super) fn btrfs(file: &File, expected: Option<(u64, &[u8])>) -> Result<Option<(u64, u64)>, String> {
    let mut fs_info = [0u8; 1024];
    let fd = file.as_raw_fd();
    if unsafe { libc::ioctl(fd, BTRFS_FS_INFO, fs_info.as_mut_ptr()) } != 0 { return Ok(None); }
    if let Some((_, signature)) = expected {
        need(&fs_info[16..32] == signature, "Btrfs backing device differs from userdata")?;
    }
    if word(&fs_info, 8) != 1 { return Ok(None); }
    let mut dev = [0u8; 4096];
    dev[..8].copy_from_slice(&expected.map_or_else(|| word(&fs_info, 0), |(id, _)| id).to_le_bytes());
    need(unsafe { libc::ioctl(fd, BTRFS_DEV_INFO, dev.as_mut_ptr()) } == 0, "Cannot inspect Btrfs backing device")?;
    let path = &dev[3072..];
    let end = path.iter().position(|&byte| byte == 0).ok_or("Invalid Btrfs backing device path")?;
    let path = PathBuf::from(OsString::from_vec(path[..end].to_vec()));
    let info = fs::metadata(path).map_err(|_| "Mounted Btrfs backing device is unavailable")?;
    need(info.file_type().is_block_device(), "Mounted Btrfs backing device is unavailable")?;
    Ok(Some((info.rdev(), word(&dev, 32))))
}

fn usage(disk: &Path, userdata: u32) -> Result<Use, String> {
    let mut use_state = Use::default();
    let mut numbers = BTreeMap::new();
    for child in fs::read_dir(disk).map_err(|_| "Cannot enumerate UFS partitions")? {
        let child = child.map_err(|_| "Cannot enumerate UFS partitions")?.path();
        if !child.join("partition").is_file() { continue; }
        let index = u32::try_from(numeric(&child.join("partition"))?).map_err(|_| "Invalid partition index")?;
        let number = text(&child.join("dev"), 64)?;
        need(index != 0 && numbers.insert(number.trim_end_matches('\n').to_owned(), index).is_none(), "Duplicate UFS partition identity")?;
        for relation in ["slaves", "holders"] {
            let source = child.join(relation);
            if relation == "slaves" && !source.exists() { continue; }
            if fs::read_dir(source).map_err(|_| "Incomplete block dependency inventory")?.next()
                .transpose().map_err(|_| "Incomplete block dependency inventory")?.is_some() && relation == "holders" {
                use_state.holders.insert(index);
            }
        }
    }
    let identify = |device: u64| numbers.get(&format!("{}:{}", libc::major(device), libc::minor(device))).copied();
    for line in text(Path::new("/proc/self/mountinfo"), 4 << 20)?.lines() {
        let (begin, end) = line.split_once(" - ").ok_or("Malformed mount inventory")?;
        let mut fields = begin.split_ascii_whitespace().skip(2);
        let number = fields.next().ok_or("Malformed mount inventory")?;
        let mount = mountpoint(fields.nth(1).ok_or("Malformed mount inventory")?)?;
        let options = fields.next().ok_or("Malformed mount inventory")?;
        let mut index = numbers.get(number).copied();
        if index.is_none() && end.starts_with("btrfs ") {
            if let Ok(file) = open_mount(&mount) { index = btrfs(&file, None)?.and_then(|(device, _)| identify(device)); }
        }
        let Some(index) = index else { continue };
        use_state.mounted.insert(index);
        if mount == Path::new("/") { use_state.root_index = Some(index); }
        if index == userdata {
            need(options.split(',').any(|value| value == "rw"), "Read-only userdata cannot be resized live")?;
            if use_state.userdata_mount.is_none() || mount == Path::new("/") { use_state.userdata_mount = Some(mount); }
        }
    }
    for line in text(Path::new("/proc/swaps"), 8192)?.lines().skip(1) {
        let path = mountpoint(line.split_ascii_whitespace().next().ok_or("Malformed swap inventory")?)?;
        let meta = fs::metadata(&path).map_err(|_| "Cannot resolve an active swap")?;
        let mut index = identify(if meta.file_type().is_block_device() { meta.rdev() } else { meta.dev() });
        if index.is_none() && meta.is_file() {
            if let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path) {
                index = btrfs(&file, None)?.and_then(|(device, _)| identify(device));
            }
        }
        if let Some(index) = index { use_state.swapping.insert(index); }
    }
    Ok(use_state)
}

pub(super) fn mounted_size(disk: &File, part_offset: u64, number: u64, part_bytes: u64, observed: &mut Filesystem, mount: &Path) -> Result<(), String> {
    let mount = open_mount(mount)?;
    match observed.name.as_str() {
        "btrfs" => {
            let mut sb = [0u8; 4096];
            disk.read_exact_at(&mut sb, part_offset + 65_536).map_err(|_| "Cannot inspect Btrfs superblock")?;
            let (device, bytes) = btrfs(&mount, Some((word(&sb, 201), &sb[32..48])))?.ok_or("Cannot prove single-device Btrfs ownership")?;
            need(device == number && bytes > 0 && bytes <= part_bytes, "Btrfs backing device differs from userdata")?;
            observed.bytes = Some(bytes);
        }
        "xfs" => {
            let device = mount.metadata().map_err(|_| "Cannot inspect mounted XFS userdata")?.dev();
            need(device == number, "XFS mount no longer belongs to the admitted partition")?;
            let mut geometry = [0u8; 112];
            need(unsafe { libc::ioctl(mount.as_raw_fd(), XFS_FS_GEOMETRY_V1, geometry.as_mut_ptr()) } == 0, "Cannot verify mounted XFS geometry")?;
            let blocksize = u64::from(u32::from_le_bytes(geometry[..4].try_into().expect("fixed XFS block size")));
            let datablocks = word(&geometry, 32);
            need((512..=65_536).contains(&blocksize) && blocksize.is_power_of_two() && datablocks > 0 && datablocks <= part_bytes / blocksize,
                "Cannot verify mounted XFS geometry")?;
            need(word(&geometry, 56) != 0 && word(&geometry, 40) == 0 && !observed.ambiguous, "External or ambiguous XFS dependencies are outside the userdata boundary")?;
            let id = filesystem::uuid(&geometry[64..80]);
            need(observed.uuid.is_empty() || observed.uuid == id, "Mounted XFS UUID differs from disk observations")?;
            observed.uuid = id;
            observed.bytes = Some(datablocks * blocksize);
        }
        _ => (),
    }
    Ok(())
}

pub(super) fn open() -> Result<Storage, String> {
    state::require_root().map_err(|_| "Run sudo uke-control singleboot or sudo uke-control multiboot")?;
    boot::require_board()?;
    let metadata = |path| fs::metadata(path).map(|value| (value.dev(), value.ino())).map_err(|_| "System mount namespace required");
    need(metadata("/proc/self/ns/mnt")? == metadata("/proc/1/ns/mnt")?, "System mount namespace required")?;
    let sys = Sysfs::new(Path::new("/sys"))?;
    let mut selected = None;
    for entry in sys.entries(Path::new("/sys/class/block"))? {
        let resolved = canonical_block(&entry)?;
        if !resolved.join("partition").is_file() { continue; }
        let uevent = text(&resolved.join("uevent"), 8192)?;
        if uevent.lines().any(|line| line == "PARTNAME=userdata") {
            need(selected.is_none(), "Ambiguous userdata label")?;
            selected = Some(resolved);
        }
    }
    let selected = selected.ok_or("Userdata partition is unavailable")?;
    let disk = selected.parent().ok_or("Cannot identify userdata parent disk")?;
    need(disk.components().any(|part| part.as_os_str() == "1d84000.ufshc") && !disk.components().any(|part| part.as_os_str() == "virtual"),
        "An identified Uke UFS LUN is required")?;
    let bus_device = canonical_block(&disk.join("device"))?;
    let trimmed = |value: String| value.trim_end_matches(['\n', '\r', ' ']).to_owned();
    let unit = ["wwid", "serial"].into_iter().find_map(|name| {
        let value = text(&bus_device.join(name), 4096).ok().map(trimmed)?;
        (!value.is_empty()).then(|| format!("{name}:{value}"))
    }).ok_or("Writable identified Uke UFS LUN is required")?;
    let (device, disk_number, bytes) = node(disk)?;
    let (partition, number, part_bytes) = node(&selected)?;
    let mut sector = 0i32;
    let mut readonly = 1i32;
    need(unsafe { libc::ioctl(device.as_raw_fd(), BLKSSZGET, &mut sector) } == 0 && sector == 4096
        && numeric(&disk.join("queue/logical_block_size"))? == 4096
        && unsafe { libc::ioctl(device.as_raw_fd(), BLKROGET, &mut readonly) } == 0 && readonly == 0,
        "A writable identified Uke UFS LUN with 4 KiB sectors is required")?;
    let _retained_partition = partition;
    let index = u32::try_from(numeric(&selected.join("partition"))?).map_err(|_| "Invalid userdata partition number")?;
    let offset = numeric(&selected.join("start"))?.checked_mul(512).ok_or("Invalid userdata byte offset")?;
    let table = gpt::inspect(&device, bytes, 4096)?;
    let entries = table["partitions"].as_array().ok_or("Cannot inspect the userdata GPT entry")?;
    let row = entries.iter().find(|row| row["index"] == index && row["label"] == "userdata").ok_or("Cannot identify the userdata GPT range")?;
    let kernel = text(&selected.join("uevent"), 8192)?;
    let uuid = kernel.lines().find_map(|line| line.strip_prefix("PARTUUID="));
    need(table["healthy"] == true && row["bytes"] == part_bytes && row["start_lba"].as_u64().and_then(|lba| lba.checked_mul(4096)) == Some(offset)
        && uuid.is_none_or(|uuid| row["partuuid"] == uuid), "GPT partition range, identity or label differs from kernel inventory")?;
    let mut filesystem = filesystem::inspect(&device, bytes, offset, part_bytes)?;
    let usage = usage(disk, index)?;
    if let Some(mount) = &usage.userdata_mount { mounted_size(&device, offset, number, part_bytes, &mut filesystem, mount)?; }
    let name = |path: &Path| path.file_name().and_then(|name| name.to_str()).unwrap_or("").to_owned();
    let model = trimmed(text(Path::new("/sys/firmware/devicetree/base/model"), 4096)?);
    let boot = trimmed(text(Path::new("/proc/sys/kernel/random/boot_id"), 4096)?);
    need(!name(&bus_device).is_empty() && !name(disk).is_empty() && !model.is_empty() && !boot.is_empty(), "Exact UFS LUN identity is unavailable")?;
    let identity = json!({"kind": "live-block", "partition": false, "unit_identity_available": true,
        "unit_identity_sha256": sha256(unit.as_bytes())?, "lun_address": name(&bus_device), "device_family": model,
        "bytes": bytes, "logical_sector_bytes": 4096, "disk_guid": table["disk_guid"], "private_record": true,
        "boot_id_sha256": sha256(boot.as_bytes())?, "kernel_name": name(disk), "sysfs_path": disk,
        "device_number": format!("{}:{}", libc::major(disk_number), libc::minor(disk_number)), "read_only_state": false});
    Ok(Storage { partition_bytes: part_bytes, filesystem, disk: device, identity, table, usage })
}

pub(super) fn external_journal(path: &Path, directory: &File, identity: &Value) -> Result<Value, String> {
    let number = directory.metadata().map_err(|_| "Cannot inspect journal volume")?.dev();
    let device_number = format!("{}:{}", libc::major(number), libc::minor(number));
    let observed = canonical_block(&Path::new("/sys/dev/block").join(&device_number))?;
    let target = identity["sysfs_path"].as_str().map(Path::new).ok_or("Target LUN identity is unavailable")?;
    need(observed != target && observed.parent() != Some(target) && !observed.starts_with("/sys/devices/virtual"),
        "The durable journal must be on a separate direct block device")?;
    let empty = |part: &Path| fs::read_dir(part).map_err(|_| "Cannot inspect journal block dependencies")?.next()
        .transpose().map(|entry| entry.is_none()).map_err(|_| "Cannot inspect journal block dependencies");
    need(empty(&observed.join("holders"))? && (!observed.join("slaves").exists() || empty(&observed.join("slaves"))?),
        "The durable journal must be on a separate direct block device")?;
    let (block, block_number, bytes) = node(&observed)?;
    need(block_number == number, "External journal device identity changed")?;
    let fs = filesystem::inspect(&block, bytes, 0, bytes)?;
    need(matches!(fs.name.as_str(), "ext4" | "xfs") && !fs.uuid.is_empty() && !fs.external_journal && !fs.ambiguous,
        "Journal requires an external native ext4 or XFS filesystem with a unique UUID and internal journal")?;
    let mut mounts = Vec::new();
    for line in text(Path::new("/proc/self/mountinfo"), 4 << 20)?.lines() {
        let mut columns = line.split_ascii_whitespace().skip(2);
        if columns.next() != Some(device_number.as_str()) { continue; }
        let root = columns.next().ok_or("Malformed external journal mount inventory")?;
        let mount = mountpoint(columns.next().ok_or("Malformed external journal mount inventory")?)?;
        if path.starts_with(&mount) { mounts.push((root == "/", mount)); }
    }
    let (direct, mount) = mounts.iter().max_by_key(|(_, path)| path.components().count()).ok_or("External journal mount is unavailable")?;
    need(*direct, "Journal must use the filesystem root, without bind mounts")?;
    let relative = path.strip_prefix(mount).map_err(|_| "Journal escapes its external mount")?;
    let relative = if relative.as_os_str().is_empty() { Path::new(".") } else { relative };
    Ok(json!({"uuid": fs.uuid, "filesystem": fs.name, "relative": relative, "device_sysfs": observed}))
}

pub(super) fn offline_journal(locator: &Value, identity: &Value) -> Result<PathBuf, String> {
    let saved = locator["device_sysfs"].as_str().map(Path::new).ok_or("Missing external journal device identity")?;
    let observed = canonical_block(saved)?;
    let target = identity["sysfs_path"].as_str().map(Path::new).ok_or("Target LUN identity is unavailable")?;
    need(observed == saved && observed != target && observed.parent() != Some(target) && !observed.starts_with("/sys/devices/virtual"),
        "Shutdown journal must be on the approved separate direct block device")?;
    let (file, _, bytes) = node(&observed)?;
    let evidence = filesystem::inspect(&file, bytes, 0, bytes)?;
    need(matches!(evidence.name.as_str(), "ext4" | "xfs") && locator["filesystem"] == evidence.name && locator["uuid"] == evidence.uuid
        && !evidence.uuid.is_empty() && !evidence.ambiguous && !evidence.external_journal,
        "Exactly one unchanged external journal filesystem is required before mounting")?;
    Ok(Path::new("/dev").join(observed.file_name().ok_or("Missing approved journal block node")?))
}
