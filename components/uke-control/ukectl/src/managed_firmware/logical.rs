// SPDX-License-Identifier: MIT
// Ported from Uke's oem-video.hpp. Android LP format reference: AOSP
// system/core fs_mgr/liblp/metadata_format.h at a3b721a (Apache-2.0).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io;

use crate::sha256::sha256;

use super::storage::{component, read_exact, require};

const MAXIMUM: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Extent { pub(super) offset: u64, pub(super) size: u64 }

fn range(file: &File, offset: u64, count: u64, limit: u64) -> io::Result<Vec<u8>> {
    require((1..=MAXIMUM).contains(&count) && offset <= limit && count <= limit - offset
        && offset <= i64::MAX as u64 - count, "LP read exceeds the physical super partition")?;
    read_exact(file, count as usize, offset).map_err(|_| io::Error::other("Incomplete LP metadata read"))
}

fn field<const N: usize>(bytes: &[u8], position: usize) -> io::Result<[u8; N]> {
    bytes.get(position..).and_then(|bytes| bytes.first_chunk::<N>()).copied()
        .ok_or_else(|| io::Error::other("LP field exceeds its buffer"))
}

pub(crate) fn word(bytes: &[u8], position: usize) -> io::Result<u32> { field(bytes, position).map(u32::from_le_bytes) }
pub(crate) fn quad(bytes: &[u8], position: usize) -> io::Result<u64> { field(bytes, position).map(u64::from_le_bytes) }

fn digest_matches(bytes: &[u8], checksum: &[u8; 32]) -> io::Result<bool> {
    let digest = sha256(bytes).map_err(|_| io::Error::other("SHA-256 failed"))?;
    let hex = b"0123456789abcdef";
    Ok(checksum.iter().zip(digest.as_bytes().chunks_exact(2)).all(|(&byte, encoded)| {
        encoded == [hex[usize::from(byte >> 4)], hex[usize::from(byte & 15)]]
    }))
}

pub(crate) fn name(bytes: &[u8], position: usize) -> io::Result<String> {
    let entry: [u8; 36] = field(bytes, position)?;
    let end = entry.iter().position(|byte| *byte == 0).ok_or_else(|| io::Error::other("Unterminated LP name"))?;
    let name = std::str::from_utf8(&entry[..end]).map_err(|_| io::Error::other("Unsafe LP name"))?;
    require(component(name), "Unsafe LP name")?;
    Ok(name.to_owned())
}

#[derive(Clone, Copy)]
pub(crate) struct Geometry {
    pub(crate) maximum: u64,
    pub(crate) slots: u64,
    pub(crate) block: u32,
}

pub(crate) fn geometry(geometry: &[u8], mirror: &[u8]) -> io::Result<Geometry> {
    require(geometry == mirror && word(geometry, 0)? == 0x616c_4467 && word(geometry, 4)? == 52,
        "LP geometry copies/version differ")?;
    let mut body: [u8; 52] = field(geometry, 0)?;
    body[8..40].fill(0);
    require(digest_matches(&body, &field(geometry, 8)?)?, "LP geometry checksum differs")?;
    let maximum = u64::from(word(geometry, 40)?);
    let slots = u64::from(word(geometry, 44)?);
    let block = word(geometry, 48)?;
    require((4096..=MAXIMUM).contains(&maximum) && maximum % 4096 == 0 && (1..=4).contains(&slots)
        && (512..=65_536).contains(&block) && block.is_power_of_two(), "Unsupported LP geometry bounds")?;
    Ok(Geometry { maximum, slots, block })
}

impl Geometry {
    pub(crate) fn offset(self, slot: u64, backup: bool) -> u64 {
        12_288 + self.maximum * (slot + if backup { self.slots } else { 0 })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Table<'a> {
    bytes: &'a [u8],
    width: usize,
}

impl<'a> Table<'a> {
    pub(crate) fn count(self) -> usize {
        self.bytes.len() / self.width
    }

    pub(crate) fn entries(self) -> impl Iterator<Item = &'a [u8]> {
        self.bytes.chunks_exact(self.width)
    }

    pub(crate) fn get(self, index: usize) -> io::Result<&'a [u8]> {
        self.entries().nth(index).ok_or_else(|| io::Error::other("LP table entry exceeds bounds"))
    }
}

pub(crate) struct Metadata<'a> {
    pub(crate) tables: [Table<'a>; 4],
    pub(crate) version: u32,
    pub(crate) bytes: usize,
}

pub(crate) fn metadata<'a>(data: &'a [u8], copy: &[u8]) -> io::Result<Metadata<'a>> {
    let header = word(data, 8)? as usize;
    let size = word(data, 44)? as usize;
    let version = word(data, 4)?;
    require(word(data, 0)? == 0x414c_5030 && version & 0xffff == 10 && version >> 16 <= 2
        && matches!(header, 128 | 256) && size > 0 && header <= data.len() && size <= data.len() - header,
        "Unsupported or oversized LP metadata header")?;
    let end = header + size;
    require(copy.get(..end) == Some(&data[..end]), "LP metadata primary/backup differ")?;
    let mut header_data = data[..header].to_vec();
    header_data[12..44].fill(0);
    let table = &data[header..end];
    require(digest_matches(&header_data, &field(data, 12)?)? && digest_matches(table, &field(data, 48)?)?,
        "LP metadata header/table checksum differs")?;
    if header == 256 { require(word(data, 128)? & !1 == 0, "LP overlay/unknown state is not admitted")?; }
    let mut tables = [Table { bytes: &[], width: 1 }; 4];
    let mut spans = [(0, 0); 4];
    for (index, width) in [52usize, 24, 48, 64].into_iter().enumerate() {
        let at = 80 + index * 12;
        let offset = word(data, at)? as usize;
        let count = word(data, at + 4)? as usize;
        require(word(data, at + 8)? as usize == width && (1..=4096).contains(&count)
            && offset <= size && count * width <= size - offset, "LP descriptor bounds differ")?;
        spans[index] = (offset, offset + count * width);
        tables[index] = Table { bytes: &table[spans[index].0..spans[index].1], width };
    }
    spans.sort_unstable();
    require(spans.windows(2).all(|pair| pair[0].1 <= pair[1].0), "LP tables overlap")?;
    Ok(Metadata { tables, version, bytes: end })
}

pub(super) fn partitions(file: &File, limit: u64) -> io::Result<BTreeMap<String, Extent>> {
    let parameters = geometry(&range(file, 4096, 4096, limit)?, &range(file, 8192, 4096, limit)?)?;
    let data = range(file, parameters.offset(0, false), parameters.maximum, limit)?;
    let mirror = range(file, parameters.offset(0, true), parameters.maximum, limit)?;
    let [partitions, extents, groups, devices] = metadata(&data, &mirror)?.tables;
    require(devices.count() == 1, "Only the measured single-super layout is supported")?;
    let device = devices.get(0)?;
    let first = quad(device, 0)?;
    let bytes = quad(device, 16)?;
    require(name(device, 24)? == "super" && word(device, 60)? == 0 && bytes == limit && bytes % 512 == 0
        && first >= parameters.offset(parameters.slots - 1, true).saturating_add(parameters.maximum).div_ceil(512)
        && first < bytes / 512,
        "LP physical device identity/bounds differ")?;
    let mut seen = BTreeSet::new();
    let mut result = BTreeMap::new();
    for partition in partitions.entries() {
        let label = name(partition, 0)?;
        require(seen.insert(label.clone()), "Duplicate LP partition name")?;
        if !matches!(label.as_str(), "odm_a" | "vendor_a") { continue; }
        let index = word(partition, 40)? as usize;
        require(word(partition, 36)? == 1 && word(partition, 44)? == 1
            && index < extents.count() && (word(partition, 48)? as usize) < groups.count(),
            "OEM partition is not one read-only linear extent")?;
        let extent = extents.get(index)?;
        let sectors = quad(extent, 0)?;
        let start = quad(extent, 12)?;
        require(word(extent, 8)? == 0 && word(extent, 20)? == 0 && sectors != 0 && (first..bytes / 512).contains(&start)
            && sectors <= bytes / 512 - start, "OEM extent source/type/bounds differ")?;
        result.insert(label, Extent { offset: start * 512, size: sectors * 512 });
    }
    require(!result.is_empty(), "No admitted ODM/vendor partition found")?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::os::fd::FromRawFd;
    use std::os::unix::fs::FileExt;

    fn set32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }
    fn set64(bytes: &mut [u8], at: usize, value: u64) { bytes[at..at + 8].copy_from_slice(&value.to_le_bytes()); }

    fn digest_bytes(bytes: &[u8]) -> [u8; 32] {
        let digest = sha256(bytes).unwrap();
        std::array::from_fn(|index| u8::from_str_radix(&digest[2 * index..2 * index + 2], 16).unwrap())
    }

    #[test]
    fn checks_both_mirrors_and_the_exact_single_read_only_extent() {
        let mut name = *b"/tmp/uke-logical-fixture.XXXXXX\0";
        let raw = unsafe { libc::mkstemp(name.as_mut_ptr().cast()) };
        assert!(raw >= 0);
        let file = unsafe { File::from_raw_fd(raw) };
        std::fs::remove_file(CStr::from_bytes_with_nul(&name).unwrap().to_str().unwrap()).unwrap();
        let limit = 256 * 1024;
        file.set_len(limit).unwrap();
        let mut geometry = [0; 4096];
        for (at, value) in [(0, 0x616c_4467), (4, 52), (40, 4096), (44, 1), (48, 4096)] {
            set32(&mut geometry, at, value);
        }
        let checksum = digest_bytes(&geometry[..52]);
        geometry[8..40].copy_from_slice(&checksum);
        for position in [4096, 8192] { file.write_all_at(&geometry, position).unwrap(); }
        let mut data = [0; 4096];
        for (at, value) in [(0, 0x414c_5030), (4, 10), (8, 128), (44, 188)] { set32(&mut data, at, value); }
        for (index, (at, width)) in [(0, 52), (52, 24), (76, 48), (124, 64)].into_iter().enumerate() {
            set32(&mut data, 80 + index * 12, at);
            set32(&mut data, 84 + index * 12, 1);
            set32(&mut data, 88 + index * 12, width);
        }
        let table = &mut data[128..316];
        table[..5].copy_from_slice(b"odm_a");
        set32(table, 36, 1);
        set32(table, 44, 1);
        set64(table, 52, 32);
        set64(table, 64, 128);
        set64(table, 124, 64);
        set64(table, 140, limit);
        table[148..153].copy_from_slice(b"super");
        let checksum = digest_bytes(table);
        data[48..80].copy_from_slice(&checksum);
        let checksum = digest_bytes(&data[..128]);
        data[12..44].copy_from_slice(&checksum);
        for position in [12_288, 16_384] { file.write_all_at(&data, position).unwrap(); }
        let candidates = partitions(&file, limit).unwrap();
        assert_eq!(candidates, BTreeMap::from([("odm_a".to_owned(), Extent { offset: 128 * 512, size: 32 * 512 })]));
        file.write_all_at(&[2], 16_384 + 160).unwrap();
        assert!(partitions(&file, limit).unwrap_err().to_string().contains("primary/backup"));
        file.write_all_at(&data, 16_384).unwrap();
        for position in [12_288, 16_384] { file.write_all_at(&[2], position + 160).unwrap(); }
        assert!(partitions(&file, limit).unwrap_err().to_string().contains("checksum"));
    }
}
