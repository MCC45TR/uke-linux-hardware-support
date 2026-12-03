// SPDX-License-Identifier: MIT

use crate::{block, output, state};
use serde_json::json;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub(crate) mod maintenance;

const BLOCK_SIZE: u64 = 4096;
const F2FS_MAGIC: u32 = 0xf2f5_2010;
const HEADER_BYTES: usize = 144;
const BLKROGET: libc::c_ulong = 0x125e;

type Header = [u8; HEADER_BYTES];

struct Geometry {
    filesystem_bytes: u64,
    partition_bytes: u64,
    growth_required: bool,
}

struct Volume {
    device: PathBuf,
    file: File,
    number: String,
    first: Header,
    layout: Geometry,
}

fn geometry(first: &Header, second: &Header, partition_bytes: u64) -> Result<Geometry, String> {
    // This prefix follows the signed F2FS userdata contract and kernel superblock.
    let field = |offset| u32::from_le_bytes(first[offset..offset + 4].try_into().unwrap());
    let segments_per_section = field(24);
    if first != second || field(0) != F2FS_MAGIC || field(16) != 12 || field(20) != 9
        || !(1..=1024).contains(&segments_per_section) || !(1..=1024).contains(&field(28))
        || partition_bytes % BLOCK_SIZE != 0
    {
        return Err("invalid or inconsistent F2FS geometry".into());
    }
    let blocks = u64::from_le_bytes(first[36..44].try_into().unwrap());
    if !(32768..=partition_bytes / BLOCK_SIZE).contains(&blocks) {
        return Err("filesystem exceeds the partition or has invalid size".into());
    }
    let label = &first[124..142];
    if !label.chunks_exact(2).zip(b"UKE_LINUX").all(|(symbol, expected)| symbol == [*expected, 0]) {
        return Err("userdata does not have the provisioned label".into());
    }
    if first[108..124].iter().all(|byte| *byte == 0) || first[142..144] != [0, 0] {
        return Err("invalid filesystem identity".into());
    }
    let filesystem_bytes = blocks * BLOCK_SIZE;
    let section_bytes = u64::from(segments_per_section) * 512 * BLOCK_SIZE;
    Ok(Geometry { filesystem_bytes, partition_bytes, growth_required: partition_bytes - filesystem_bytes >= section_bytes })
}

fn root_device(table: &str, expected: &str) -> Result<(), String> {
    let mut roots = 0;
    for line in table.lines() {
        let mut items = line.split_ascii_whitespace();
        let device = items.nth(2).ok_or("Malformed mount table")?;
        let root = items.next().ok_or("Malformed mount table")?;
        let mount = items.next().ok_or("Malformed mount table")?;
        let flags = items.next().ok_or("Malformed mount table")?;
        if mount != "/" {
            continue;
        }
        let separator = items.find(|item| *item == "-");
        if root != "/" || device != expected || separator.is_none() || items.next() != Some("f2fs") {
            return Err("Only the full physical F2FS userdata root is supported".into());
        }
        if !flags.split(',').any(|flag| flag == "rw") {
            return Err("Writable root required".into());
        }
        roots += 1;
    }
    if roots != 1 {
        return Err("Ambiguous root mount".into());
    }
    Ok(())
}

fn observation(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let value = state::read_bounded(path, limit + 1).map_err(|_| "Required resize observation is unavailable")?;
    if value.len() as u64 > limit {
        return Err("Resize input is oversized or unreadable".into());
    }
    Ok(value)
}

fn inspect() -> Result<Volume, String> {
    state::require_root().map_err(|_| "Use sudo uke-control resize system")?;
    let compatible = observation(Path::new("/sys/firmware/devicetree/base/compatible"), 8192)?;
    if compatible.last() != Some(&0) || ![b"xiaomi,uke".as_slice(), b"qcom,sm7675"].iter()
        .all(|id| compatible.split(|byte| *byte == 0).any(|name| name == *id))
    {
        return Err("Exact Uke/SM7675 identity required".into());
    }
    let current = fs::metadata("/proc/self/ns/mnt").map_err(|_| "System mount namespace required")?;
    let system = fs::metadata("/proc/1/ns/mnt").map_err(|_| "System mount namespace required")?;
    if (current.dev(), current.ino()) != (system.dev(), system.ino()) {
        return Err("System mount namespace required".into());
    }

    let device = fs::canonicalize("/dev/disk/by-partlabel/userdata")
        .map_err(|_| "Writable physical userdata partition required")?;
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&device)
        .map_err(|_| "Cannot open resize descriptor")?;
    let number = file.metadata().map_err(|_| "Writable physical userdata partition required")?.rdev();
    let partition_bytes = block::capacity(&file, number).map_err(|_| "Writable physical userdata partition required")?;
    let mut read_only: libc::c_int = 1;
    // The fixed Linux BLKROGET command writes one int to the provided pointer.
    if unsafe { libc::ioctl(file.as_raw_fd(), BLKROGET, &mut read_only) } != 0 || read_only != 0 {
        return Err("Writable physical userdata partition required".into());
    }
    let number = format!("{}:{}", libc::major(number), libc::minor(number));
    let sys = fs::canonicalize(Path::new("/sys/dev/block").join(&number))
        .map_err(|_| "Unheld Uke UFS partition required")?;
    let unheld = || -> std::io::Result<bool> { Ok(fs::read_dir(sys.join("holders"))?.next().transpose()?.is_none()) };
    if !sys.components().any(|item| item.as_os_str() == "1d84000.ufshc")
        || sys.components().any(|item| item.as_os_str() == "virtual")
        || !sys.join("partition").is_file() || !unheld().unwrap_or(false)
    {
        return Err("Unheld Uke UFS partition required".into());
    }
    let uevent = observation(&sys.join("uevent"), 8192)?;
    if !uevent.split_inclusive(|byte| *byte == b'\n').any(|line| line == b"PARTNAME=userdata\n") {
        return Err("Partition label mismatch".into());
    }

    let first = header(&file, 1024)?;
    let layout = geometry(&first, &header(&file, 5120)?, partition_bytes)?;
    Ok(Volume { device, file, number, first, layout })
}

fn header(file: &File, offset: u64) -> Result<Header, String> {
    let mut bytes = [0; HEADER_BYTES];
    file.read_exact_at(&mut bytes, offset).map_err(|_| "Cannot read F2FS superblock")?;
    Ok(bytes)
}

pub(crate) fn matching_geometry(file: &File, offset: u64, size: u64) -> Result<u64, String> {
    let read = |within| header(file, offset.checked_add(within).ok_or("F2FS header position overflows storage")?);
    Ok(geometry(&read(1024)?, &read(5120)?, size)?.filesystem_bytes)
}

fn show_layout(layout: &Geometry, as_json: bool) {
    if as_json {
        println!("{}", json!({
            "schema": "org.uke.control.resize.v1",
            "filesystem_bytes": layout.filesystem_bytes,
            "partition_bytes": layout.partition_bytes,
            "growth_required": layout.growth_required,
            "prepared": false,
            "reboot_requested": false,
        }));
    } else {
        println!("Filesystem bytes: {}\nUserdata partition bytes: {}", layout.filesystem_bytes, layout.partition_bytes);
        if layout.growth_required {
            println!("Growth is required: F2FS must be unmounted. Expansion runs during normal reboot, before the next boot.");
        } else {
            println!("Filesystem already fills userdata within F2FS section alignment.");
        }
    }
}

fn run(action: &str, as_json: bool) -> Result<(), maintenance::Failure> {
    let volume = inspect()?;
    if action == "--offline" {
        return maintenance::offline(&volume);
    }
    let mounts = observation(Path::new("/proc/self/mountinfo"), 1024 * 1024)?;
    root_device(std::str::from_utf8(&mounts).map_err(|_| "Malformed mount table")?, &volume.number)?;
    show_layout(&volume.layout, as_json);
    if !volume.layout.growth_required || as_json {
        return Ok(());
    }
    match action {
        "--check" => {
            println!("Check only; nothing was prepared. Run sudo uke-control resize system to confirm preparation and reboot.");
            Ok(())
        }
        "--interactive" => maintenance::interactive(&volume).map_err(Into::into),
        "--prepare" => maintenance::prepare(&volume).map_err(Into::into),
        _ => unreachable!("the action was validated before inspecting userdata"),
    }
}

pub fn command(arguments: &[OsString]) -> u8 {
    let json = arguments.iter().any(|argument| argument == "--json");
    let action = match arguments {
        [check, format] if check == "--check" && format == "--json" => Some("--check"),
        [prepare, confirmation] if prepare == "--prepare" && confirmation == "--confirmed-offline-f2fs" => Some("--prepare"),
        [action] => action.to_str().filter(|action| matches!(*action,
            "--check" | "--interactive" | "--offline")),
        _ => None,
    };
    let result = action.map_or_else(
        || Err("Internal resize helper: expected --check [--json], --interactive, --prepare --confirmed-offline-f2fs or --offline".into()),
        |action| run(action, json),
    );
    match result {
        Ok(()) => 0,
        Err(maintenance::Failure::PossibleWrite(message)) => {
            eprintln!("UKE_RESIZE_SYSTEM_RECOVERY_REQUIRED: Filesystem check or growth may have written data: {message}; do not retry or boot normally");
            2
        }
        Err(maintenance::Failure::Refused(message)) => {
            if json {
                output::error(&message, true, 1);
            } else {
                eprintln!("UKE_RESIZE_SYSTEM_REFUSED: {message}");
            }
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_both_f2fs_headers_and_preserves_section_alignment() {
        let mut first = [0u8; HEADER_BYTES];
        for (offset, value) in [(0, F2FS_MAGIC), (16, 12), (20, 9), (24, 1), (28, 1)] {
            first[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        let blocks = 32768u64;
        first[36..44].copy_from_slice(&blocks.to_le_bytes());
        first[108] = 1;
        for (letter, cell) in b"UKE_LINUX".iter().zip(first[124..142].chunks_exact_mut(2)) {
            cell[0] = *letter;
        }
        let bytes = blocks * BLOCK_SIZE;
        assert!(!geometry(&first, &first, bytes + 511 * BLOCK_SIZE).unwrap().growth_required);
        assert!(geometry(&first, &first, bytes + 512 * BLOCK_SIZE).unwrap().growth_required);
        assert!(geometry(&first, &first, bytes - BLOCK_SIZE).is_err());
        let mut incomplete = first;
        incomplete[124] = 0;
        assert!(geometry(&first, &incomplete, bytes).is_err());
        assert!(geometry(&incomplete, &incomplete, bytes).is_err());
        let mut unnamed = first;
        unnamed[108] = 0;
        assert!(geometry(&unnamed, &unnamed, bytes).is_err());
    }

    #[test]
    fn refuses_ambiguous_read_only_or_mismatched_root_mounts() {
        let mount = "20 1 8:42 / / rw,relatime - f2fs /dev/sda42 rw\n";
        assert!(root_device(mount, "8:42").is_ok());
        assert!(root_device(mount, "8:43").is_err());
        assert!(root_device(&format!("{mount}{mount}"), "8:42").is_err());
        assert!(root_device(&mount.replace("rw,relatime", "ro"), "8:42").is_err());
        assert!(root_device(&mount.replace("f2fs", "ext4"), "8:42").is_err());
    }
}
