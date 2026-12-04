// SPDX-License-Identifier: Apache-2.0
// Derived from recovery-uke-ofox multiboot.cpp and Uke Control's userdata-only checks.

use super::{allocation::Allocation, gpt::{self, Region, RegionName}};
use crate::update_status::disk::sha256;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs::File;
use std::os::fd::FromRawFd;
use std::os::unix::fs::FileExt;

const WIDTH: usize = 128;
const LINUX: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";

fn require(value: bool, message: &'static str) -> Result<(), String> {
    if value { Ok(()) } else { Err(message.into()) }
}

fn index(row: &Value) -> Result<usize, String> {
    row["index"].as_u64().and_then(|index| usize::try_from(index).ok()).filter(|index| (1..=128).contains(index))
        .ok_or_else(|| "Invalid GPT partition index".into())
}

fn guid(id: &str) -> Result<[u8; 16], String> {
    const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    require(id.len() == 36 && id.bytes().enumerate().all(|(index, byte)| {
        if [8, 13, 18, 23].contains(&index) { byte == b'-' } else { byte.is_ascii_hexdigit() }
    }), "GPT GUID is invalid")?;
    let hex = id.bytes().filter(|&byte| byte != b'-').collect::<Vec<_>>();
    let mut result = [0u8; 16];
    for (index, pair) in hex.chunks_exact(2).enumerate() {
        let high = char::from(pair[0]).to_digit(16).ok_or("GPT GUID is invalid")?;
        let low = char::from(pair[1]).to_digit(16).ok_or("GPT GUID is invalid")?;
        result[ORDER[index]] = (high * 16 + low) as u8;
    }
    require(result != [0; 16], "GPT GUID is zero")?;
    Ok(result)
}

fn derived_guid(original: &str, request: &Value, role: &str) -> Result<String, String> {
    let input = format!("{original}\n{request}\n{role}");
    let hex = sha256(input.as_bytes())?;
    let mut id = hex.as_bytes()[..32].to_vec();
    id[12] = b'4';
    id[16] = b"89ab"[usize::from(id[16]) % 4];
    for separator in [20, 16, 12, 8] { id.insert(separator, b'-'); }
    String::from_utf8(id).map_err(|_| "Cannot encode allocated GPT GUID".into())
}

fn extent(row: &Value, sector: u64) -> Result<(u64, u64), String> {
    let start = row["start_lba"].as_u64().and_then(|lba| lba.checked_mul(sector)).ok_or("Invalid GPT row start")?;
    let end = row["end_lba"].as_u64().and_then(|lba| lba.checked_add(1)).and_then(|lba| lba.checked_mul(sector)).ok_or("Invalid GPT row end")?;
    require(start < end, "Invalid GPT row geometry")?;
    Ok((start, end))
}

fn lookup(regions: &[Region], name: RegionName) -> Result<&Region, String> {
    let mut matching = regions.iter().filter(|region| region.name == name);
    match (matching.next(), matching.next()) {
        (Some(region), None) => Ok(region), _ => Err("Missing or ambiguous GPT metadata region".into()),
    }
}

pub(super) struct Proposal { pub rows: Vec<Value>, pub before: Vec<Region>, pub after: Vec<Region> }

// An ownership record is admitted by the journal layer before its exact row
// identities are passed here. Every other live record is protected verbatim.
pub(super) fn propose(file: &File, current: &Value, original: &Value, owned: &[Value], original_seal: &str,
    allocation: &Allocation) -> Result<Proposal, String> {
    require(current["healthy"] == true && original["healthy"] == true && current["disk_guid"] == original["disk_guid"],
        "Current and original GPT evidence differ")?;
    require(original_seal.len() == 64 && original_seal.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
        "Invalid original GPT manifest identity")?;
    let bytes = current["bytes"].as_u64().ok_or("Missing GPT target size")?;
    let sector = current["sector_bytes"].as_u64().ok_or("Missing GPT target sector size")?;
    require(matches!(sector, 512 | 4096) && bytes <= i64::MAX as u64 && original["bytes"] == bytes && original["sector_bytes"] == sector,
        "Original disk geometry differs from current GPT")?;
    require(gpt::inspect(file, bytes, sector)? == *current, "Current GPT changed before planning")?;
    for side in ["primary", "backup"] {
        require(current[side]["entry_size"] == WIDTH && original[side]["entry_size"] == WIDTH, "Multiboot requires standard GPT records")?;
        for field in ["first_usable_lba", "last_usable_lba", "table_lba"] {
            require(current[side][field].is_u64() && current[side][field] == original[side][field], "Protected GPT geometry changed")?;
        }
    }
    let rows = |value: &Value| value.as_array().cloned().ok_or_else(|| "Missing GPT partition rows".to_string());
    let original_rows = rows(&original["partitions"])?;
    let on_disk = rows(&current["partitions"])?;
    let mut userdata = original_rows.iter().filter(|row| row["label"] == "userdata");
    let old = userdata.next().ok_or("Original userdata row is unavailable")?;
    require(userdata.next().is_none() && old["attributes"] == 0, "Attributed or ambiguous userdata must be preserved")?;
    let (start, end) = extent(old, sector)?;
    require(start % (1 << 20) == 0 && end - start <= (512u64 << 30), "Original userdata extent is outside the reviewed geometry")?;
    let row_key = |a: &Value, b: &Value| ["index", "label", "partuuid", "type_guid", "start_lba", "end_lba", "attributes"]
        .iter().all(|field| a[*field] == b[*field]);
    let mut current_userdata = on_disk.iter().filter(|row| row["label"] == "userdata");
    let user_row = current_userdata.next().ok_or("Current userdata row is unavailable")?;
    require(current_userdata.next().is_none() && ["index", "start_lba", "partuuid", "type_guid", "attributes"].iter().all(|field| user_row[*field] == old[*field]),
        "Userdata start, GUID and index differ from the original records")?;
    let mut protected = Vec::new();
    let mut admitted = Vec::new();
    for row in &on_disk {
        let (a, b) = extent(row, sector)?;
        if a >= end || b <= start { protected.push(row.clone()); }
        else {
            require(a >= start && b <= end, "A live GPT partition crosses the original userdata boundary")?;
            if row["label"] != "userdata" {
                require(owned.iter().filter(|proof| row_key(proof, row)).count() == 1,
                    "An existing partition has no exact completed project ownership record")?;
                admitted.push(row);
            }
        }
    }
    for source in original_rows.iter().filter(|row| row["label"] != "userdata") {
        require(protected.iter().filter(|row| row_key(row, source)).count() == 1, "A protected OEM GPT record differs from the original")?;
    }
    require(protected.len() + 1 == original_rows.len(), "A current GPT record outside userdata has no original evidence")?;
    require(current["reserved_records"] == original["reserved_records"], "Protected OEM GPT reservations changed")?;
    protected.extend(rows(&current["reserved_records"])?);
    let mut occupied = BTreeSet::new();
    let mut labels = BTreeSet::new();
    let mut guids = BTreeSet::new();
    for row in &protected {
        occupied.insert(index(row)?);
        labels.insert(row["label"].as_str().ok_or("Protected GPT label unavailable")?.to_owned());
        guids.insert(row["partuuid"].as_str().ok_or("Protected GPT GUID unavailable")?.to_owned());
    }
    let old_count = usize::try_from(current["primary"]["entry_count"].as_u64().ok_or("Missing current GPT table size")?)
        .map_err(|_| "Invalid current GPT table size")?;
    let restore = allocation.request["action"] == "restore-default";
    let mut count = if restore { original["primary"]["entry_count"].as_u64().and_then(|count| usize::try_from(count).ok())
        .ok_or("Missing original GPT table size")? } else { old_count };
    while count <= 128 && (count.saturating_sub(occupied.len()) < allocation.rows.len()
        || occupied.iter().any(|&record| record > count) || index(old)? > count) { count += 32; }
    require(old_count <= 128 && count <= 128, "The GPT reservation cannot hold selected partitions")?;
    let before = gpt::regions(file, bytes, sector, current)?;
    let mut after = before.clone();
    let mut table = lookup(&before, RegionName::PrimaryTable)?.bytes.clone();
    require(table.len() >= WIDTH * count.max(old_count), "The GPT reservation cannot hold selected partitions")?;
    if count > old_count {
        for name in [RegionName::PrimaryTable, RegionName::BackupTable] {
            let candidate = &lookup(&before, name)?.bytes;
            require(candidate.get(WIDTH * old_count..WIDTH * count).is_some_and(|range| range.iter().all(|&byte| byte == 0)),
                "Metadata expansion needs independently verified empty GPT reservation bytes")?;
        }
    }
    for row in 1..=count.max(old_count) {
        if !occupied.contains(&row) { table[(row - 1) * WIDTH..row * WIDTH].fill(0); }
    }
    let mut cursor = start;
    let mut planned = Vec::new();
    let userdata_index = index(old)?;
    for settings in &allocation.rows {
        let role = settings["role"].as_str().ok_or("Missing selected GPT role")?;
        let name = settings["label"].as_str().ok_or("Missing selected GPT label")?;
        let length = settings["bytes"].as_u64().ok_or("Missing selected GPT partition size")?;
        let next = cursor.checked_add(length).ok_or("Invalid proposed GPT extent")?;
        require(length != 0 && cursor % sector == 0 && length % sector == 0 && next <= end, "New GPT partition escapes its original userdata pool")?;
        let kind = if role == "userdata" { old["type_guid"].as_str().ok_or("Missing original userdata type")? }
            else { match role { "esp" => "c12a7328-f81f-11d2-ba4b-00a0c93ec93b", "windows" | "shared" => "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7",
                "linux_swap" => "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f", _ => LINUX } };
        let matching = admitted.iter().find(|row| row["label"] == name && row["type_guid"] == kind
            && extent(row, sector).is_ok_and(|range| range == (cursor, next)));
        let old_identity = matching.and_then(|row| row["partuuid"].as_str());
        let id = if role == "userdata" { old["partuuid"].as_str().ok_or("Missing original userdata GUID")?.into() }
            else if let Some(id) = old_identity { id.into() } else { derived_guid(original_seal, &allocation.request, role)? };
        let record = if role == "userdata" { userdata_index }
            else if let Some(index) = matching.and_then(|row| index(row).ok()).filter(|index| *index <= count && !occupied.contains(index)) { index }
            else { (1..=count).find(|index| *index != userdata_index && !occupied.contains(index)).ok_or("No unused GPT record is available")? };
        require(occupied.insert(record) && labels.insert(name.into()) && guids.insert(id.clone()), "Proposed GPT label, index or GUID is ambiguous")?;
        let row = &mut table[(record - 1) * WIDTH..record * WIDTH];
        row[..16].copy_from_slice(&guid(kind)?);
        row[16..32].copy_from_slice(&guid(&id)?);
        let first_lba = cursor / sector;
        let last_lba = next / sector - 1;
        row[32..40].copy_from_slice(&first_lba.to_le_bytes());
        row[40..48].copy_from_slice(&last_lba.to_le_bytes());
        for (slot, byte) in row[56..].chunks_exact_mut(2).zip(name.bytes()) { slot[0] = byte; }
        let mut result = settings.clone();
        for (key, value) in [("index", json!(record)), ("partuuid", json!(id)), ("type_guid", json!(kind)), ("offset", json!(cursor)),
            ("pool_offset", json!(cursor - start)), ("start_lba", json!(first_lba)), ("end_lba", json!(last_lba)), ("attributes", json!(0u64))] {
            result[key] = value;
        }
        planned.push(result);
        cursor = next;
    }
    let checksum = gpt::crc32(&table[..count * WIDTH]);
    for region in &mut after {
        match region.name {
            RegionName::PrimaryTable | RegionName::BackupTable => {
                let changed = count * WIDTH;
                require(region.bytes.len() >= changed, "New GPT table exceeds the reserved extent")?;
                region.bytes[..changed].copy_from_slice(&table[..changed]);
            }
            RegionName::PrimaryHeader | RegionName::BackupHeader => {
                region.bytes[80..84].copy_from_slice(&(count as u32).to_le_bytes());
                region.bytes[88..92].copy_from_slice(&checksum.to_le_bytes());
                region.bytes[16..20].fill(0);
                let header = gpt::crc32(&region.bytes[..92]);
                region.bytes[16..20].copy_from_slice(&header.to_le_bytes());
            }
            RegionName::ProtectiveMbr => (),
        }
    }
    // Independently decode the complete proposed sparse GPT before returning it.
    let fd = unsafe { libc::memfd_create(c"uke-layout-preview".as_ptr(), libc::MFD_CLOEXEC) };
    require(fd >= 0, "Cannot construct a private metadata preview")?;
    let preview = unsafe { File::from_raw_fd(fd) };
    preview.set_len(bytes).map_err(|_| "Cannot bound the private metadata preview")?;
    for region in &after { preview.write_all_at(&region.bytes, region.offset).map_err(|_| "Cannot populate metadata preview")?; }
    let checked = gpt::inspect(&preview, bytes, sector)?;
    require(checked["healthy"] == true && checked["disk_guid"] == current["disk_guid"], "Proposed GPT is unhealthy or changes disk identity")?;
    for row in &protected {
        let row_index = index(row)?;
        let at = (row_index - 1) * WIDTH;
        for side in [RegionName::PrimaryTable, RegionName::BackupTable] {
            let old = &lookup(&before, side)?.bytes;
            let new = &lookup(&after, side)?.bytes;
            require(old.get(at..at + WIDTH).zip(new.get(at..at + WIDTH)).is_some_and(|(old, new)| old == new),
                "A protected OEM GPT record was modified")?;
        }
    }
    let now = gpt::regions(file, bytes, sector, current)?;
    require(before.iter().zip(now).all(|(first, second)| first.name == second.name && first.offset == second.offset
        && first.bytes == second.bytes), "Current GPT changed during planning")?;
    Ok(Proposal { rows: planned, before, after })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::allocation;

    #[test]
    fn renders_userdata_pool_only_and_refuses_unproven_children() {
        let Some(path) = std::env::var_os("UKE_LAYOUT_POOL_FIXTURE") else { return };
        let file = File::open(path).unwrap();
        let length = file.metadata().unwrap().len();
        let image = gpt::inspect(&file, length, 512).unwrap();
        let original = image["partitions"].as_array().unwrap().last().unwrap();
        let original_extent = original["bytes"].as_u64().unwrap();
        let request = json!({"schema": 1, "format": "uke-multiboot-request", "action": "setup", "advanced": false,
            "keep_userdata": true, "userdata_filesystem": "ext4", "partitions": [
                {"role": "linux", "size": "40", "unit": "GiB", "filesystem": "btrfs"}]});
        let allocation = allocation::normalize(&request, original_extent).unwrap();
        let original_seal = "a".repeat(64);
        let proposed = propose(&file, &image, &image, &[], &original_seal, &allocation).unwrap();
        assert_eq!(proposed.rows[0]["start_lba"], original["start_lba"]);
        assert_eq!(proposed.rows[0]["partuuid"], original["partuuid"]);
        assert_eq!(proposed.rows[1]["bytes"], 40u64 << 30);
        let same_factory_record = |region| {
            lookup(&proposed.before, region).unwrap().bytes[..128] == lookup(&proposed.after, region).unwrap().bytes[..128]
        };
        assert!(same_factory_record(RegionName::PrimaryTable) && same_factory_record(RegionName::BackupTable));
        assert_eq!(gpt::inspect(&file, length, 512).unwrap(), image);
        let fd = unsafe { libc::memfd_create(c"uke-layout-test-plan".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let fixture = unsafe { File::from_raw_fd(fd) };
        fixture.set_len(length).unwrap();
        for region in &proposed.after { fixture.write_all_at(&region.bytes, region.offset).unwrap(); }
        let staged = gpt::inspect(&fixture, length, 512).unwrap();
        assert!(propose(&fixture, &staged, &image, &[], &original_seal, &allocation).is_err());
        let retained = propose(&fixture, &staged, &image, &proposed.rows[1..], &original_seal, &allocation).unwrap();
        assert_eq!(retained.rows[1]["partuuid"], proposed.rows[1]["partuuid"]);
        println!("PASS: Rust layout preserved OEM metadata and required child ownership on a sparse GPT");
    }
}
