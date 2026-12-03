// SPDX-License-Identifier: MIT
// Device-local FAT/VFAT reader ported from Uke's retained fat.hpp.

use std::collections::BTreeSet;
use std::fs::File;
use std::io;

use crate::sha256::Hash;

use super::storage::{read_exact, require};

const DIRECTORY_LIMIT: usize = 1024 * 1024;

fn word16(bytes: &[u8], position: usize) -> io::Result<u16> {
    let field = bytes.get(position..).and_then(|bytes| bytes.first_chunk::<2>())
        .ok_or_else(|| io::Error::other("Short FAT field"))?;
    Ok(u16::from_le_bytes(*field))
}

fn word32(bytes: &[u8], position: usize) -> io::Result<u32> {
    let field = bytes.get(position..).and_then(|bytes| bytes.first_chunk::<4>())
        .ok_or_else(|| io::Error::other("Short FAT field"))?;
    Ok(u32::from_le_bytes(*field))
}

struct Entry { cluster: u32, length: usize, directory: bool }

struct LongName {
    text: [u16; 260],
    remaining: usize,
    count: usize,
    checksum: u8,
}

impl Default for LongName {
    fn default() -> Self { Self { text: [0xffff; 260], remaining: 0, count: 0, checksum: 0 } }
}

impl LongName {
    fn active(&self) -> bool { self.count != 0 }

    fn append(&mut self, slot: &[u8]) -> io::Result<()> {
        let order = usize::from(slot[0] & 0x1f);
        require(slot[0] & 0xa0 == 0 && (1..=20).contains(&order) && slot[12] == 0 && word16(slot, 26)? == 0,
            "Invalid FAT long-name slot")?;
        if slot[0] & 0x40 != 0 {
            require(!self.active(), "Interrupted FAT long-name sequence")?;
            self.text.fill(0xffff);
            self.remaining = order;
            self.count = order;
            self.checksum = slot[13];
        }
        require(self.active() && self.remaining == order && self.checksum == slot[13], "Unordered FAT long-name sequence")?;
        for (index, offset) in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30].into_iter().enumerate() {
            self.text[(order - 1) * 13 + index] = word16(slot, offset)?;
        }
        self.remaining -= 1;
        Ok(())
    }

    fn matches(&mut self, slot: &[u8], name: &[u8]) -> io::Result<bool> {
        if !self.active() { return Ok(false); }
        require(self.remaining == 0, "Truncated FAT long-name sequence")?;
        let actual = slot[..11].iter().fold(0u8, |value, byte| value.rotate_right(1).wrapping_add(*byte));
        require(actual == self.checksum, "FAT long-name checksum mismatch")?;
        let entries = &self.text[..self.count * 13];
        let length = entries.iter().position(|word| *word == 0).unwrap_or(entries.len());
        require(length != 0, "Empty FAT long name")?;
        require(length <= 255 && !entries[..length].contains(&0xffff), "Invalid FAT long-name length")?;
        if length < entries.len() {
            require(entries[length + 1..].iter().all(|word| *word == 0xffff), "Invalid FAT long-name padding")?;
        }
        let matches = length == name.len() && entries[..length].iter().zip(name).all(|(&word, &byte)| {
            (0x20..=0x7e).contains(&word) && (word as u8).eq_ignore_ascii_case(&byte)
        });
        self.count = 0;
        Ok(matches)
    }
}

fn short_matches(slot: &[u8], name: &[u8]) -> bool {
    fn field(bytes: &[u8]) -> &[u8] {
        let length = bytes.iter().rposition(|byte| *byte != b' ').map_or(0, |last| last + 1);
        &bytes[..length]
    }
    let base = field(&slot[..8]);
    let extension = field(&slot[8..11]);
    if extension.is_empty() { return base.eq_ignore_ascii_case(name); }
    name.get(..base.len()).is_some_and(|name| base.eq_ignore_ascii_case(name))
        && name.get(base.len()) == Some(&b'.')
        && extension.eq_ignore_ascii_case(&name[base.len() + 1..])
}

pub(super) struct Fat<'a> {
    file: &'a File,
    limit: u64,
    first_fat: u64,
    second_fat: u64,
    root: u64,
    data: u64,
    cluster_end: u32,
    root_cluster: u32,
    root_bytes: usize,
    cluster_bytes: usize,
    fat32: bool,
}

impl<'a> Fat<'a> {
    pub(super) fn new(file: &'a File, actual: u64) -> io::Result<Self> {
        require(actual >= 512, "FAT read exceeds its volume")?;
        let boot = read_exact(file, 512, 0)?;
        require(boot[510..512] == [0x55, 0xaa], "Invalid FAT boot signature")?;
        let sector = u32::from(word16(&boot, 11)?);
        let spc = u32::from(boot[13]);
        let reserved = u64::from(word16(&boot, 14)?);
        let copies = u64::from(boot[16]);
        let entries = u64::from(word16(&boot, 17)?);
        let short_sectors = word16(&boot, 19)?;
        let sectors = u64::from(if short_sectors != 0 { u32::from(short_sectors) } else { word32(&boot, 32)? });
        let short_fat = word16(&boot, 22)?;
        let fat_sectors = u64::from(if short_fat != 0 { u32::from(short_fat) } else { word32(&boot, 36)? });
        require((512..=4096).contains(&sector) && sector.is_power_of_two() && spc <= 128 && spc.is_power_of_two()
            && reserved != 0 && copies == 2 && sectors != 0 && fat_sectors != 0, "Unsupported FAT geometry")?;
        let sector = u64::from(sector);
        let root_sectors = (entries * 32).div_ceil(sector);
        let first = reserved + copies * fat_sectors + root_sectors;
        require(first < sectors && sectors * sector <= actual, "FAT volume exceeds the source partition")?;
        let clusters = (sectors - first) / u64::from(spc);
        let fat32 = short_fat == 0 && entries == 0;
        require(clusters >= 4085 && fat32 == (clusters >= 65525), "FAT12 or inconsistent FAT type refused")?;
        let fat_bytes = fat_sectors * sector;
        require((clusters + 2) * (if fat32 { 4 } else { 2 }) <= fat_bytes, "FAT allocation table is too short")?;
        if fat32 { require(word16(&boot, 40)? & 0x80 == 0 && word16(&boot, 42)? == 0, "Non-mirrored or versioned FAT32 refused")?; }
        let root_cluster = if fat32 { word32(&boot, 44)? } else { 0 };
        let cluster_end = u32::try_from(clusters + 2).map_err(|_| io::Error::other("Invalid FAT cluster"))?;
        let first_fat = reserved * sector;
        let second_fat = first_fat + fat_bytes;
        Ok(Self { file, limit: sectors * sector, first_fat, second_fat, root: second_fat + fat_bytes, data: first * sector,
            cluster_end, root_cluster, root_bytes: (root_sectors * sector) as usize, cluster_bytes: (sector * u64::from(spc)) as usize, fat32 })
    }

    fn range(&self, offset: u64, size: usize) -> io::Result<Vec<u8>> {
        require(offset <= self.limit && size as u64 <= self.limit - offset, "FAT read exceeds its volume")?;
        read_exact(self.file, size, offset)
    }

    fn next(&self, cluster: u32) -> io::Result<u32> {
        require((2..self.cluster_end).contains(&cluster), "FAT cluster outside data area")?;
        let width = if self.fat32 { 4 } else { 2 };
        let offset = u64::from(cluster) * width as u64;
        let first = self.range(self.first_fat + offset, width)?;
        let second = self.range(self.second_fat + offset, width)?;
        require(first == second, "FAT allocation mirrors disagree")?;
        let (value, end) = if self.fat32 { (word32(&first, 0)? & 0x0fffffff, 0x0ffffff8) }
            else { (u32::from(word16(&first, 0)?), 0xfff8) };
        if value >= end { return Ok(0); }
        require((2..self.cluster_end).contains(&value), "Free, reserved or invalid FAT link")?;
        Ok(value)
    }

    fn chain(&self, mut cluster: u32, maximum: usize, exact: bool) -> io::Result<Vec<u8>> {
        let mut output = Vec::new();
        let mut seen = BTreeSet::new();
        while cluster != 0 {
            require(seen.insert(cluster) && seen.len() <= 65_536, "Cyclic or oversized FAT chain")?;
            require((2..self.cluster_end).contains(&cluster), "Invalid FAT cluster")?;
            let offset = self.data + u64::from(cluster - 2) * self.cluster_bytes as u64;
            let bytes = self.range(offset, self.cluster_bytes)?;
            let count = bytes.len().min(maximum - output.len());
            output.extend_from_slice(&bytes[..count]);
            cluster = self.next(cluster)?;
            if output.len() == maximum {
                require(!exact || cluster == 0, "FAT file owns excess clusters")?;
                return Ok(output);
            }
        }
        require(!exact || output.len() == maximum, "FAT file chain is truncated")?;
        Ok(output)
    }

    fn lookup(&self, directory: &[u8], name: &str) -> io::Result<Entry> {
        let mut found = None;
        let mut long = LongName::default();
        for slot in directory.chunks_exact(32) {
            if slot[0] == 0 { break; }
            if slot[0] == 0xe5 { long.count = 0; continue; }
            if slot[11] == 0x0f { long.append(slot)?; continue; }
            let alias = long.matches(slot, name.as_bytes())?;
            if slot[11] & 8 != 0 || (!short_matches(slot, name.as_bytes()) && !alias) { continue; }
            require(found.is_none(), "Duplicate FAT file entry")?;
            require(slot[11] & 0xc0 == 0, "Unknown FAT attribute")?;
            let low = u32::from(word16(slot, 26)?);
            let high = if self.fat32 { u32::from(word16(slot, 20)?) << 16 } else { 0 };
            found = Some(Entry { cluster: high | low, length: word32(slot, 28)? as usize, directory: slot[11] & 0x10 != 0 });
        }
        require(!long.active(), "Dangling FAT long-name sequence")?;
        found.ok_or_else(|| io::Error::other(format!("Required fixed stock file is absent: {name}")))
    }

    pub(super) fn image_file(&self, name: &str, maximum: usize) -> io::Result<Vec<u8>> {
        require(name.len() <= 12 && name.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'.')),
            "Only fixed CDSP short filenames are admitted")?;
        let root = if self.fat32 { self.chain(self.root_cluster, DIRECTORY_LIMIT, false)? } else { self.range(self.root, self.root_bytes)? };
        let image = self.lookup(&root, "IMAGE")?;
        require(image.directory, "FAT IMAGE is not a directory")?;
        let directory = self.chain(image.cluster, DIRECTORY_LIMIT, false)?;
        let entry = self.lookup(&directory, name)?;
        require(!entry.directory && (1..=maximum).contains(&entry.length), "FAT firmware file size is outside bounds")?;
        self.chain(entry.cluster, entry.length, true)
    }

    pub(super) fn volume_bytes(&self) -> u64 { self.limit }

    pub(super) fn volume_digest(&self) -> io::Result<String> {
        require(self.limit <= 512 * 1024 * 1024, "Stock FAT identity hashing exceeds its bounded volume")?;
        let mut hash = Hash::new().map_err(|_| io::Error::other("Cannot initialize stock volume identity"))?;
        let mut offset = 0u64;
        while offset < self.limit {
            let length = (1024 * 1024).min(self.limit - offset) as usize;
            hash.update(&self.range(offset, length)?).map_err(|_| io::Error::other("Cannot hash stock volume identity"))?;
            offset += length as u64;
        }
        hash.finish().map_err(|_| io::Error::other("Cannot finish stock volume identity"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::os::fd::FromRawFd;
    use std::os::unix::fs::FileExt;

    fn fixture() -> File {
        let mut name = *b"/tmp/uke-fat-fixture.XXXXXX\0";
        let raw = unsafe { libc::mkstemp(name.as_mut_ptr().cast()) };
        assert!(raw >= 0);
        let file = unsafe { File::from_raw_fd(raw) };
        std::fs::remove_file(CStr::from_bytes_with_nul(&name).unwrap().to_str().unwrap()).unwrap();
        file
    }

    fn set16(bytes: &mut [u8], position: usize, field: u16) {
        bytes[position..position + 2].copy_from_slice(&field.to_le_bytes());
    }

    fn entry(name: &[u8; 11], directory: bool, cluster: u16, size: u32) -> [u8; 32] {
        let mut row = [0; 32];
        row[..11].copy_from_slice(name);
        row[11] = u8::from(directory) << 4;
        set16(&mut row, 26, cluster);
        row[28..32].copy_from_slice(&size.to_le_bytes());
        row
    }

    fn fat16(file: &File) -> u64 {
        const SIZE: u64 = 8192 * 512;
        file.set_len(SIZE).unwrap();
        let mut header = [0; 512];
        set16(&mut header, 11, 512);
        header[13] = 1;
        set16(&mut header, 14, 1);
        header[16] = 2;
        set16(&mut header, 17, 16);
        set16(&mut header, 19, 8192);
        set16(&mut header, 22, 32);
        header[510..].copy_from_slice(&[0x55, 0xaa]);
        file.write_all_at(&header, 0).unwrap();
        let table: Vec<_> = [0xfff8u16, 0xffff, 0xffff, 4, 0xffff].into_iter().flat_map(u16::to_le_bytes).collect();
        for offset in [512, 33 * 512] { file.write_all_at(&table, offset).unwrap(); }
        file.write_all_at(&entry(b"IMAGE      ", true, 2, 0), 65 * 512).unwrap();
        file.write_all_at(&entry(b"CDSP    MDT", false, 3, 700), 66 * 512).unwrap();
        let payload: Vec<_> = (0..700).map(|value| value as u8).collect();
        file.write_all_at(&payload, 67 * 512).unwrap();
        SIZE
    }

    #[test]
    fn reads_only_the_mirrored_exact_chain_and_fixed_names() {
        let file = fixture();
        let volume = fat16(&file);
        let fat = Fat::new(&file, volume).unwrap();
        assert_eq!(fat.volume_bytes(), volume);
        let bytes = fat.image_file("CDSP.MDT", 700).unwrap();
        assert_eq!(bytes, (0..700).map(|value| value as u8).collect::<Vec<_>>());
        assert!(fat.image_file("../CDSP.MDT", 700).is_err());
        assert!(fat.image_file("CDSP.MDT", 699).is_err());
        file.write_all_at(&3u16.to_le_bytes(), 33 * 512 + 6).unwrap();
        assert!(fat.image_file("CDSP.MDT", 700).unwrap_err().to_string().contains("mirrors"));
        file.write_all_at(&3u16.to_le_bytes(), 512 + 6).unwrap();
        assert!(fat.image_file("CDSP.MDT", 700).unwrap_err().to_string().contains("Cyclic"));
    }

    #[test]
    fn validates_long_alias_order_checksum_padding_and_hidden_duplicate() {
        let file = fixture();
        let volume = fat16(&file);
        let fat = Fat::new(&file, volume).unwrap();
        let short = entry(b"COSCAL~1MDT", false, 3, 700);
        let mut long = [0; 32];
        long[0] = 0x41;
        long[11] = 0x0f;
        long[13] = short[..11].iter().fold(0u8, |value, byte| value.rotate_right(1).wrapping_add(*byte));
        let name = b"CDSP.MDT";
        for (index, offset) in [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30].into_iter().enumerate() {
            let word = name.get(index).map_or(if index == name.len() { 0 } else { 0xffff }, |byte| u16::from(*byte));
            set16(&mut long, offset, word);
        }
        file.write_all_at(&long, 66 * 512).unwrap();
        file.write_all_at(&short, 66 * 512 + 32).unwrap();
        assert_eq!(fat.image_file("CDSP.MDT", 700).unwrap().len(), 700);
        file.write_all_at(&entry(b"CDSP    MDT", false, 3, 700), 66 * 512 + 64).unwrap();
        assert!(fat.image_file("CDSP.MDT", 700).unwrap_err().to_string().contains("Duplicate"));
        file.write_all_at(&[0; 32], 66 * 512 + 64).unwrap();
        file.write_all_at(&[long[13] ^ 1], 66 * 512 + 13).unwrap();
        assert!(fat.image_file("CDSP.MDT", 700).unwrap_err().to_string().contains("checksum"));
        file.write_all_at(&[long[13]], 66 * 512 + 13).unwrap();
        file.write_all_at(&[2, 0], 66 * 512 + 22).unwrap();
        assert!(fat.image_file("CDSP.MDT", 700).unwrap_err().to_string().contains("padding"));
    }
}
