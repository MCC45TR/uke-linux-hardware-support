// SPDX-License-Identifier: Apache-2.0
// Ported from recovery-uke-ofox storage.cpp at 8395560393f78bcbe2adeaedc44057c0aa7141de.

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs::File;
use std::os::unix::fs::FileExt;

const TABLE_LIMIT: usize = 4 << 20;

fn le32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("bounded GPT field"))
}

fn le64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("bounded GPT field"))
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 { crc = (crc >> 1) ^ 0xedb8_8320 * (crc & 1); }
    }
    !crc
}

fn guid(bytes: &[u8]) -> String {
    const ORDER: [usize; 16] = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    let mut id = String::with_capacity(36);
    for (index, offset) in ORDER.into_iter().enumerate() {
        if [4, 6, 8, 10].contains(&index) { id.push('-'); }
        let _ = write!(id, "{:02x}", bytes[offset]);
    }
    id
}

fn read(file: &File, offset: u64, count: usize) -> Result<Vec<u8>, &'static str> {
    if count == 0 || count > TABLE_LIMIT || offset.checked_add(count as u64).is_none() { return Err("invalid-gpt"); }
    let mut value = vec![0; count];
    file.read_exact_at(&mut value, offset).map_err(|_| "read-error")?;
    Ok(value)
}

struct Header {
    value: Value,
    entries: Vec<u8>,
    first: u64,
    last: u64,
    count: usize,
    entry_size: usize,
    disk: [u8; 16],
    intact: bool,
}

fn header(file: &File, lba: u64, sector: u64, sectors: u64) -> Result<Header, &'static str> {
    let mut bytes = read(file, lba * sector, sector as usize)?;
    if &bytes[..8] != b"EFI PART" || le32(&bytes, 8) != 0x0001_0000 || le32(&bytes, 12) != 92
        || bytes[92..].iter().any(|&byte| byte != 0) || le32(&bytes, 20) != 0 {
        return Err("invalid-gpt");
    }
    let expected_crc = le32(&bytes, 16);
    bytes[16..20].fill(0);
    let current = le64(&bytes, 24);
    let alternate = le64(&bytes, 32);
    let first = le64(&bytes, 40);
    let last = le64(&bytes, 48);
    let disk: [u8; 16] = bytes[56..72].try_into().expect("fixed GPT disk GUID");
    let table = le64(&bytes, 72);
    let count = le32(&bytes, 80) as usize;
    let entry_size = le32(&bytes, 84) as usize;
    let paired = if lba == 1 { sectors - 1 } else { 1 };
    if current != lba || alternate != paired
        || first <= 1 || first > last || last >= sectors - 1 || count == 0 || count > 4096
        || !matches!(entry_size, 128 | 256 | 512) || table <= 1 || table >= sectors || disk == [0; 16] {
        return Err("invalid-gpt");
    }
    let length = count * entry_size;
    let reserved = (length as u64).max(16_384).div_ceil(sector);
    if length > TABLE_LIMIT || reserved > sectors - table { return Err("invalid-gpt"); }
    let end = table + reserved - 1;
    if (lba == 1 && end >= first) || (lba != 1 && (table <= last || end >= current))
        || (table..=end).contains(&current) || (table..=end).contains(&alternate) {
        return Err("invalid-gpt");
    }
    let entries = read(file, table * sector, length)?;
    let header_crc = crc32(&bytes[..92]) == expected_crc;
    let entries_crc = crc32(&entries) == le32(&bytes, 88);
    let value = json!({"header_crc_valid": header_crc, "entries_crc_valid": entries_crc, "disk_guid": guid(&disk),
        "current_lba": current, "alternate_lba": alternate, "first_usable_lba": first, "last_usable_lba": last,
        "table_lba": table, "entry_count": count, "entry_size": entry_size});
    Ok(Header { value, entries, first, last, count, entry_size, disk, intact: header_crc && entries_crc })
}

fn label(entry: &[u8]) -> (String, bool) {
    let words = entry[56..128].chunks_exact(2).map(|part| u16::from_le_bytes([part[0], part[1]])).take_while(|&word| word != 0);
    let mut label = String::new();
    for character in char::decode_utf16(words) {
        match character { Ok(character) => label.push(character), Err(_) => return (label, false) }
    }
    (label, true)
}

struct Partitions { valid: bool, entries: Vec<Value>, reserved: Vec<Value> }

fn layout(header: &Header, sector: u64) -> Partitions {
    let mut list = Partitions { valid: true, entries: Vec::new(), reserved: Vec::new() };
    let mut ranges = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, row) in header.entries.chunks_exact(header.entry_size).enumerate() {
        if row.iter().all(|&byte| byte == 0) { continue; }
        let unused = row[..16] == [0; 16];
        let id = &row[16..32];
        let first = le64(row, 32);
        let last = le64(row, 40);
        let flags = le64(row, 48);
        let (name, valid_label) = label(row);
        let range = first >= header.first && last <= header.last && first <= last && id != &[0; 16] && ids.insert(id)
            && valid_label && row[128..].iter().all(|&byte| byte == 0);
        // This specific vendor marker reserves a range while using the zero type GUID.
        let reserved = unused && sector == 4096 && matches!(header.count, 32 | 64 | 96 | 128)
            && name == "last_parti" && valid_label && flags == 1 << 60 && last == header.last;
        let aligned = first.checked_mul(sector).is_some_and(|offset| offset % (1 << 20) == 0);
        let mut record = json!({"index": index + 1, "type_guid": guid(row), "partuuid": guid(id),
            "start_lba": first, "end_lba": last, "attributes": flags, "label": name, "label_encoding_valid": valid_label,
            "aligned_1mib": aligned, "range_valid": range});
        list.valid &= range && (!unused || reserved);
        if range {
            record["bytes"] = ((last - first + 1) * sector).into();
            ranges.push((first, last));
        }
        if reserved {
            record["kind"] = "OEM_ZERO_TYPE_RESERVED_RECORD".into();
            record["is_partition"] = false.into();
            list.reserved.push(record);
        } else { list.entries.push(record); }
    }
    ranges.sort_unstable();
    list.valid &= ranges.windows(2).all(|pair| pair[1].0 > pair[0].1);
    list
}

pub(super) fn inspect(file: &File, bytes: u64, sector: u64) -> Result<Value, String> {
    if !matches!(sector, 512 | 4096) || bytes % sector != 0 || bytes / sector < 6 {
        return Err("Storage geometry cannot hold GPT".into());
    }
    let count = bytes / sector;
    let mbr = read(file, 0, 512)?;
    let mut protective = 0;
    let mut hybrid = false;
    let mut standard = true;
    let mut saturated = true;
    for entry in mbr[446..510].chunks_exact(16) {
        if entry[4] == 0xee {
            protective += 1;
            let start = entry[0] == 0 && le32(entry, 8) == 1;
            let length = u64::from(le32(entry, 12));
            standard &= start && length == (count - 1).min(u64::from(u32::MAX));
            saturated &= start && length == u64::from(u32::MAX);
        } else { hybrid |= entry.iter().any(|&byte| byte != 0); }
    }
    let protective_header = mbr[510..512] == [0x55, 0xaa] && protective == 1 && !hybrid;
    let standard = protective_header && standard;
    let oem_candidate = protective_header && sector == 4096 && saturated && !standard;
    let read_copy = |lba| {
        match header(file, lba, sector, count) {
            Err(error) => (json!({"error": error, "valid": false}), None),
            Ok(header) => {
                let partitions = header.intact.then(|| layout(&header, sector)).filter(|value| value.valid);
                let mut description = header.value.clone();
                description["valid"] = partitions.is_some().into();
                (description, partitions.map(|partitions| (header, partitions)))
            }
        }
    };
    let (primary, primary_data) = read_copy(1);
    let (backup, backup_data) = read_copy(count - 1);
    let mut report = json!({"bytes": bytes, "sector_bytes": sector, "read_only": true, "protective_mbr_valid": standard,
        "protective_mbr_classification": if standard { "STANDARD" } else { "INVALID" },
        "protective_mbr_oem_saturated_candidate": oem_candidate, "hybrid_mbr": hybrid,
        "primary": primary, "backup": backup, "healthy": false, "state": "NO_VALID_GPT", "partitions": [], "reserved_records": []});
    let Some((header, partitions)) = primary_data.as_ref().or(backup_data.as_ref()) else { return Ok(report) };
    let matching = primary_data.as_ref().zip(backup_data.as_ref()).is_some_and(|((a, _), (b, _))| {
        a.entries == b.entries && a.count == b.count && a.entry_size == b.entry_size && a.disk == b.disk && a.first == b.first && a.last == b.last
    });
    let oem = matching && oem_candidate;
    let healthy = matching && (standard || oem);
    if oem {
        report["protective_mbr_valid"] = true.into();
        report["protective_mbr_classification"] = "OEM_SATURATED_4K".into();
    }
    report["disk_guid"] = guid(&header.disk).into();
    report["layout_valid"] = true.into();
    report["partitions"] = json!(partitions.entries);
    report["reserved_records"] = json!(partitions.reserved);
    report["copies_match"] = matching.into();
    report["healthy"] = healthy.into();
    report["state"] = (if healthy { "HEALTHY" } else { "INSPECTION_REQUIRED" }).into();
    Ok(report)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RegionName { PrimaryTable, PrimaryHeader, BackupTable, BackupHeader, ProtectiveMbr }

impl RegionName {
    pub(super) fn file(self) -> &'static str {
        match self {
            Self::PrimaryTable => "primary_table.bin",
            Self::PrimaryHeader => "primary_header.bin",
            Self::BackupTable => "backup_table.bin",
            Self::BackupHeader => "backup_header.bin",
            Self::ProtectiveMbr => "protective_mbr.bin",
        }
    }
}

#[derive(Clone)]
pub(super) struct Region { pub name: RegionName, pub offset: u64, pub bytes: Vec<u8> }

pub(super) fn regions(file: &File, capacity: u64, sector: u64, table: &Value) -> Result<Vec<Region>, String> {
    if table["healthy"] != true || !matches!(sector, 512 | 4096) || capacity % sector != 0
        || table["bytes"] != capacity || table["sector_bytes"] != sector {
        return Err("Both healthy GPT copies are required before preparing a layout".into());
    }
    let part = |side: &str, key: &str| table[side][key].as_u64().ok_or_else(|| "Incomplete GPT metadata geometry".to_string());
    let count = capacity / sector;
    let mut result = Vec::with_capacity(5);
    for (side, table, header) in [("primary", RegionName::PrimaryTable, RegionName::PrimaryHeader),
        ("backup", RegionName::BackupTable, RegionName::BackupHeader)] {
        let table_lba = part(side, "table_lba")?;
        let entry_size = part(side, "entry_size")?;
        let entry_count = part(side, "entry_count")?;
        let memory = entry_size.checked_mul(entry_count).ok_or("GPT metadata size overflow")?.max(16_384);
        let sectors = memory.div_ceil(sector);
        let last = table_lba.checked_add(sectors).ok_or("GPT metadata extent overflow")?;
        if table_lba <= 1 || last >= count || sectors * sector >= TABLE_LIMIT as u64
            || (side == "primary" && last > part(side, "first_usable_lba")?)
            || (side == "backup" && table_lba <= part(side, "last_usable_lba")?) {
            return Err("Cannot bound both GPT metadata copies without overlapping usable space".into());
        }
        let offset = table_lba * sector;
        result.push(Region { name: table, offset, bytes: read(file, offset, (sectors * sector) as usize)? });
        let offset = if side == "primary" { sector } else { (count - 1) * sector };
        result.push(Region { name: header, offset, bytes: read(file, offset, sector as usize)? });
    }
    result.push(Region { name: RegionName::ProtectiveMbr, offset: 0, bytes: read(file, 0, sector as usize)? });
    Ok(result)
}
