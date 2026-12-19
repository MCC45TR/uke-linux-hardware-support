// SPDX-License-Identifier: MIT
// Snapshot and write-boundary validation from the retained slot-control.hpp.

use std::collections::BTreeSet;
use std::ffi::{c_uint, c_ulong};
use std::fs::File;
use std::os::unix::fs::FileExt;

use super::transaction::require;

const HEADER: usize = 92;
const ENTRY: usize = 128;
const TABLE_LIMIT: usize = 4 * 1024 * 1024;

#[link(name = "z")]
extern "C" {
    fn crc32(crc: c_ulong, bytes: *const u8, length: c_uint) -> c_ulong;
}

fn crc(bytes: &[u8]) -> u32 {
    // Every caller has already bounded its header or table below c_uint::MAX.
    unsafe { crc32(0, bytes.as_ptr(), bytes.len() as c_uint) as u32 }
}

fn word(header: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(header[offset..offset + 4].try_into().expect("bounded GPT field"))
}

fn wide(header: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(header[offset..offset + 8].try_into().expect("bounded GPT field"))
}

fn bounded_read(
    mut read: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
    offset: u64,
    size: usize,
) -> Result<Vec<u8>, &'static str> {
    require((1..=TABLE_LIMIT).contains(&size) && offset <= i64::MAX as u64 - size as u64,
        "GPT read exceeds bounds")?;
    let mut bytes = vec![0; size];
    read(offset, &mut bytes).map_err(|_| "Incomplete GPT read")?;
    Ok(bytes)
}

fn write_header_crc(header: &mut [u8]) {
    let length = word(header, 12) as usize;
    header[16..20].fill(0);
    let value = crc(&header[..length]).to_le_bytes();
    header[16..20].copy_from_slice(&value);
}

fn validate_header(header: &[u8], here: u64, other: u64) -> Result<(), &'static str> {
    require(header.len() >= HEADER && header.starts_with(b"EFI PART")
        && word(header, 8) == 0x0001_0000
        && (HEADER..=header.len()).contains(&(word(header, 12) as usize))
        && word(header, 20) == 0 && wide(header, 24) == here && wide(header, 32) == other,
        "Unsupported or misplaced GPT header")?;
    let mut check = header.to_vec();
    write_header_crc(&mut check);
    require(word(&check, 16) == word(header, 16), "GPT header CRC mismatch")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) mbr: Vec<u8>,
    pub(crate) primary: Vec<u8>,
    pub(crate) backup: Vec<u8>,
    pub(crate) entries: Vec<u8>,
    pub(crate) backup_array: Vec<u8>,
    pub(crate) primary_entries: u64,
    pub(crate) backup_entries: u64,
    pub(crate) last: u64,
    pub(crate) sector: u64,
}

impl Snapshot {
    pub(crate) fn read(file: &File, bytes: u64, sector: u64, admit_backup_crc: bool) -> Result<Self, &'static str> {
        Self::read_with(bytes, sector, admit_backup_crc, |offset, data| file.read_exact_at(data, offset))
    }

    fn read_with(
        bytes: u64,
        sector: u64,
        admit_backup_crc: bool,
        mut read: impl FnMut(u64, &mut [u8]) -> std::io::Result<()>,
    ) -> Result<Self, &'static str> {
        require(matches!(sector, 512 | 4096) && bytes <= (2u64 << 40) && bytes % sector == 0 && bytes / sector > 10,
            "Unsupported GPT geometry")?;
        let last = bytes / sector - 1;
        let mbr = bounded_read(&mut read, 0, sector as usize)?;
        let primary = bounded_read(&mut read, sector, sector as usize)?;
        let backup = bounded_read(&mut read, last * sector, sector as usize)?;
        validate_header(&primary, 1, last)?;
        validate_header(&backup, last, 1)?;
        require(word(&primary, 12) == word(&backup, 12) && primary[40..72] == backup[40..72] && primary[80..88] == backup[80..88],
            "GPT primary/backup identity differs")?;
        let count = word(&primary, 80) as usize;
        require((1..=4096).contains(&count) && word(&primary, 84) == ENTRY as u32, "Unsupported GPT entry array")?;
        let length = count * ENTRY;
        let first = wide(&primary, 40);
        let end = wide(&primary, 48);
        let primary_lba = wide(&primary, 72);
        let backup_lba = wide(&backup, 72);
        require(primary_lba < last && backup_lba < last, "GPT entry LBA exceeds device")?;
        let primary_entries = primary_lba * sector;
        let backup_entries = backup_lba * sector;
        require(first < end && end < last && primary_entries >= 2 * sector
            && primary_entries <= first * sector && length as u64 <= first * sector - primary_entries
            && backup_entries > end * sector && backup_entries < last * sector
            && length as u64 <= last * sector - backup_entries, "GPT arrays overlap usable storage")?;
        let entries = bounded_read(&mut read, primary_entries, length)?;
        let backup_array = bounded_read(&mut read, backup_entries, length)?;
        require(crc(&entries) == word(&primary, 88), "GPT primary array CRC differs")?;
        require(entries == backup_array || (admit_backup_crc && stale_boot_retry(&entries, &backup_array)),
            "GPT primary and backup arrays differ outside a boot retry decrement")?;
        require(admit_backup_crc || word(&backup, 88) == word(&primary, 88), "GPT backup array CRC differs")?;
        Ok(Self { mbr, primary, backup, entries, backup_array, primary_entries, backup_entries, last, sector })
    }

    pub(crate) fn needs_backup_repair(&self) -> bool {
        word(&self.backup, 88) != word(&self.primary, 88) || self.entries != self.backup_array
    }

    pub(crate) fn normalized(&self) -> Self {
        let mut normalized = self.clone();
        if self.needs_backup_repair() {
            normalized.backup_array.clone_from(&self.entries);
            normalized.backup[88..92].copy_from_slice(&self.primary[88..92]);
            write_header_crc(&mut normalized.backup);
        }
        normalized
    }

    pub(crate) fn bytes_for_backup(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.mbr.len() + self.primary.len() + self.backup.len() + self.entries.len());
        for part in [&self.mbr, &self.primary, &self.backup, &self.entries] {
            data.extend_from_slice(part);
        }
        // Keep the exact observed backup for forensic recovery when its boot
        // retry count differs. Matching arrays retain the existing format.
        if self.entries != self.backup_array {
            data.extend_from_slice(&self.backup_array);
        }
        data
    }

    pub(crate) fn validate_slot_changes(&self, after: &Self, paired_entries: &BTreeSet<usize>) -> Result<(), &'static str> {
        require(after.primary_entries == self.primary_entries && after.backup_entries == self.backup_entries
            && after.last == self.last && after.sector == self.sector, "GPT write changed geometry")?;
        require(same_header(&self.primary, &after.primary) && same_header(&self.backup, &after.backup),
            "GPT header changed outside CRC fields")?;
        require(self.entries.len() == after.entries.len(), "GPT entry count changed")?;
        require(self.entries.iter().zip(&after.entries).enumerate().all(|(at, (before, after))| {
            let offset = at % ENTRY;
            before == after || (paired_entries.contains(&(at / ENTRY)) && (offset < 16 || offset == 54))
        }), "GPT changed outside slot type GUIDs and flags")
    }
}

// A QTI bootloader may decrement the selected, not-yet-successful boot
// partition's retry count before synchronizing the backup GPT. Admit only
// the single observed one-step transition. All geometry, GUIDs, partition
// names, other attributes and other entries must match byte for byte.
fn stale_boot_retry(primary: &[u8], backup: &[u8]) -> bool {
    let mut changed = false;
    for (current, old) in primary.chunks_exact(ENTRY).zip(backup.chunks_exact(ENTRY)) {
        if current == old { continue; }
        if changed || current[..54] != old[..54] || current[55..] != old[55..] { return false; }
        let label = &current[56..];
        let boot = label.starts_with(b"b\0o\0o\0t\0_\0a\0") || label.starts_with(b"b\0o\0o\0t\0_\0b\0");
        if !boot || label[12..].iter().any(|&byte| byte != 0) { return false; }
        let (flags, previous) = (current[54], old[54]);
        const RETRIES: u8 = 0x38;
        if flags & !RETRIES != previous & !RETRIES
            || flags & 0xc4 != 0x04 || flags & 0x03 == 0
            || (previous & RETRIES) >> 3 != ((flags & RETRIES) >> 3) + 1 {
            return false;
        }
        changed = true;
    }
    changed
}

fn same_header(before: &[u8], after: &[u8]) -> bool {
    before.len() == after.len() && before.len() >= HEADER
        && before[..16] == after[..16] && before[20..88] == after[20..88] && before[92..] == after[92..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put32(data: &mut [u8], at: usize, value: u32) {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put64(data: &mut [u8], at: usize, value: u64) {
        data[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn fixture(sector: u64) -> Vec<u8> {
        const END: usize = 15;
        let width = sector as usize;
        let mut data = vec![0; (END + 1) * width];
        let entries = [0xa5; 2 * ENTRY];
        let mut header = vec![0; width];
        header[..8].copy_from_slice(b"EFI PART");
        put32(&mut header, 8, 0x0001_0000);
        put32(&mut header, 12, HEADER as u32);
        put64(&mut header, 40, 4);
        put64(&mut header, 48, 10);
        put32(&mut header, 80, 2);
        put32(&mut header, 84, ENTRY as u32);
        put32(&mut header, 88, crc(&entries));
        for (here, other, array) in [(1, END, 2), (END, 1, END - 1)] {
            put64(&mut header, 24, here as u64);
            put64(&mut header, 32, other as u64);
            put64(&mut header, 72, array as u64);
            write_header_crc(&mut header);
            data[here * width..(here + 1) * width].copy_from_slice(&header);
            data[array * width..array * width + entries.len()].copy_from_slice(&entries);
        }
        data
    }

    fn read(data: &[u8], sector: u64, allow: bool) -> Result<Snapshot, &'static str> {
        Snapshot::read_with(data.len() as u64, sector, allow, |at, output| {
            output.copy_from_slice(&data[at as usize..at as usize + output.len()]);
            Ok(())
        })
    }

    #[test]
    fn normalizes_only_a_stale_backup_crc_after_validating_both_arrays() {
        for sector in [512, 4096] {
            let mut data = fixture(sector);
            let exact = read(&data, sector, false).unwrap();
            let backup_lba = (15 * sector) as usize;
            let backup = &mut data[backup_lba..];
            let before = word(backup, 88);
            put32(backup, 88, before ^ 1);
            write_header_crc(backup);
            assert!(read(&data, sector, false).is_err());
            let stale = read(&data, sector, true).unwrap();
            assert!(stale.needs_backup_repair());
            assert_eq!(stale.normalized(), exact);
            assert_ne!(stale.bytes_for_backup(), exact.bytes_for_backup());
            data[(14 * sector) as usize] ^= 1;
            assert!(read(&data, sector, true).is_err());
        }
    }

    #[test]
    fn admits_only_one_decrement_of_the_active_boot_retry_count() {
        for sector in [512, 4096] {
            let mut data = fixture(sector);
            let mut entries = read(&data, sector, false).unwrap().entries;
            entries[56..ENTRY].fill(0);
            entries[56..68].copy_from_slice(b"b\0o\0o\0t\0_\0a\0");
            entries[54] = 0x37;
            let primary = (2 * sector) as usize;
            let backup = (14 * sector) as usize;
            data[primary..primary + entries.len()].copy_from_slice(&entries);
            data[backup..backup + entries.len()].copy_from_slice(&entries);
            let head = &mut data[sector as usize..(2 * sector) as usize];
            put32(head, 88, crc(&entries));
            write_header_crc(head);
            let head = &mut data[(15 * sector) as usize..];
            put32(head, 88, crc(&entries));
            write_header_crc(head);
            let exact = read(&data, sector, false).unwrap();
            data[backup + 54] = 0x3f;
            let head = &mut data[(15 * sector) as usize..];
            put32(head, 88, crc(&entries) ^ 1);
            write_header_crc(head);
            assert!(read(&data, sector, false).is_err());
            let stale = read(&data, sector, true).unwrap();
            assert!(stale.needs_backup_repair());
            assert_eq!(stale.normalized(), exact);
            assert_eq!(stale.bytes_for_backup().len(), exact.bytes_for_backup().len() + entries.len());
            assert_eq!(stale.backup_array[54], 0x3f);
            data[backup + 54] = 0x2f;
            assert!(read(&data, sector, true).is_err());
            data[backup + 54] = 0x3f;
            data[backup + 32] ^= 1;
            assert!(read(&data, sector, true).is_err());
        }
    }

    #[test]
    fn permits_only_paired_guid_and_slot_flag_byte_changes() {
        let baseline = read(&fixture(512), 512, false).unwrap();
        let mut next = baseline.clone();
        let paired = [1].into_iter().collect();
        next.backup[88] ^= 1;
        next.entries[ENTRY + 15] ^= 1;
        next.entries[ENTRY + 54] ^= 1;
        assert!(baseline.validate_slot_changes(&next, &paired).is_ok());
        next.entries[ENTRY + 55] ^= 1;
        assert!(baseline.validate_slot_changes(&next, &paired).is_err());
        next.entries[ENTRY + 55] ^= 1;
        next.entries[0] ^= 1;
        assert!(baseline.validate_slot_changes(&next, &paired).is_err());
    }
}
