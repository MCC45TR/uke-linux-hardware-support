// SPDX-License-Identifier: GPL-2.0-only
// Ported from Uke's uke-fs19xx-acdb.hpp.
// ACDB format reference: AudioReach graphservices 76d04ffb, BSD-3-Clause.

use std::collections::BTreeMap;
use std::ffi::c_uchar;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::calibration::Result;

const INVALID: &str = "unsupported or invalid generic speaker DSP data";
pub(crate) const FILE_SIZE: usize = 2_838_166;
const FILE_SHA256: &str = "bd3f9b8834b80c23f86241756e263e36ddf92b2b8993ed83ff71c310af952f3e";
const ZERO_FLAGS: &str = "af5570f5a1810b7af78caf4bc70a660f0df51e42baf91d4de5b2328de0e83dfc";
const ENABLE_FLAG: &str = "67abdd721024f0ff4e0b3f4c2fc13bc5bad42d0b7851d456d88d203d15aaa450";

pub(crate) type Parameters = [Vec<u8>; 5];

struct Parameter {
    instance: u32,
    id: u32,
    length: usize,
    digest: &'static str,
}

const PARAMETERS: [Parameter; 5] = [
    Parameter { instance: 0x4040, id: 0x10001fb0, length: 5360, digest: "ae2fb662cefab77744a31a1b89b753e247a41c3a8bd231483c1240bd22b6de5a" },
    Parameter { instance: 0x4040, id: 0x10001fc2, length: 8, digest: ZERO_FLAGS },
    Parameter { instance: 0x49fd, id: 0x10001fc2, length: 8, digest: ZERO_FLAGS },
    Parameter { instance: 0x4040, id: 0x11111611, length: 4, digest: ENABLE_FLAG },
    Parameter { instance: 0x49fd, id: 0x11111601, length: 4, digest: ENABLE_FLAG },
];

#[link(name = "crypto")]
extern "C" {
    fn SHA256(data: *const c_uchar, size: usize, output: *mut c_uchar) -> *mut c_uchar;
}

fn digest_matches(bytes: &[u8], expected: &str) -> bool {
    let mut digest = [0u8; 32];
    if unsafe { SHA256(bytes.as_ptr(), bytes.len(), digest.as_mut_ptr()) }.is_null() { return false; }
    let hex = b"0123456789abcdef";
    expected.len() == 64 && digest.iter().zip(expected.as_bytes().chunks_exact(2)).all(|(&byte, encoded)| {
        encoded == [hex[usize::from(byte >> 4)], hex[usize::from(byte & 15)]]
    })
}

fn require(condition: bool) -> Result<()> { condition.then_some(()).ok_or(INVALID) }

struct View<'a>(&'a [u8]);

impl<'a> View<'a> {
    fn take(&mut self, size: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(size).ok_or(INVALID)?;
        self.0 = tail;
        Ok(head)
    }

    fn word(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn count(&mut self, stride: usize) -> Result<usize> {
        let count = self.word()? as usize;
        require(count <= self.0.len() / stride)?;
        Ok(count)
    }
}

fn at(bytes: &[u8], offset: u32) -> Result<View<'_>> {
    Ok(View(bytes.get(offset as usize..).ok_or(INVALID)?))
}

fn parse_chunks(bytes: &[u8]) -> Result<Parameters> {
    let mut file = View(bytes);
    require(file.word()? == 0x42444341 && file.word()? == 0)?;
    require(file.word()? as usize == file.0.len())?;
    let mut chunks = BTreeMap::new();
    while !file.0.is_empty() {
        let tag: [u8; 4] = file.take(4)?.try_into().unwrap();
        let size = file.word()? as usize;
        require(chunks.insert(tag, file.take(size)?).is_none())?;
    }
    let [groups, keys, values, definitions, offsets, pool] = [b"CSLU", b"CAKT", b"CDLU", b"CDDE", b"CDDO", b"POOL"]
        .map(|tag| chunks.get(tag).copied());
    let mut groups = View(groups.ok_or(INVALID)?);
    let (keys, values, definitions, offsets, pool) = (
        keys.ok_or(INVALID)?, values.ok_or(INVALID)?, definitions.ok_or(INVALID)?, offsets.ok_or(INVALID)?, pool.ok_or(INVALID)?,
    );
    let mut result = Parameters::default();
    for _ in 0..groups.count(8)? {
        let group = groups.word()?;
        for _ in 0..groups.count(8)? {
            let key_offset = groups.word()?;
            let lookup_offset = groups.word()?;
            if !matches!(group, 0xb0000002 | 0xb00000d5) { continue; }
            require(at(keys, key_offset)?.word()? == 0)?;
            let mut lookup = at(values, lookup_offset)?;
            require(lookup.word()? == 0 && lookup.count(12)? == 1)?;
            let mut entries = at(definitions, lookup.word()?)?;
            let mut payload_offsets = at(offsets, lookup.word()?)?;
            // Consume the persistent table offset without following it.
            lookup.word()?;
            let count = entries.count(8)?;
            require(payload_offsets.count(4)? == count)?;
            for _ in 0..count {
                let instance = entries.word()?;
                let id = entries.word()?;
                let offset = payload_offsets.word()?;
                if let Some((slot, expected)) = PARAMETERS.iter().enumerate().find(|(_, parameter)| {
                    (parameter.instance, parameter.id) == (instance, id)
                }) {
                    require(result[slot].is_empty())?;
                    let mut payload = at(pool, offset)?;
                    require(payload.word()? as usize == expected.length)?;
                    let data = payload.take(expected.length)?;
                    require(digest_matches(data, expected.digest))?;
                    result[slot] = data.to_vec();
                }
            }
        }
    }
    require(groups.0.is_empty() && result.iter().zip(PARAMETERS).all(|(bytes, parameter)| bytes.len() == parameter.length))?;
    Ok(result)
}

pub(crate) fn generic_data_matches(bytes: &[u8]) -> bool {
    bytes.len() == FILE_SIZE && digest_matches(bytes, FILE_SHA256)
}

fn parse(bytes: &[u8]) -> Result<Parameters> {
    require(generic_data_matches(bytes))?;
    parse_chunks(bytes)
}

pub(crate) fn read(path: &Path) -> Result<Parameters> {
    let mut file = File::open(path).map_err(|_| INVALID)?;
    require(file.metadata().map_err(|_| INVALID)?.len() == FILE_SIZE as u64)?;
    let mut bytes = vec![0; FILE_SIZE];
    file.read_exact(&mut bytes).map_err(|_| INVALID)?;
    parse(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_partial_or_wrong_digest_without_decoding_tuning() {
        assert!(parse(&vec![0; FILE_SIZE - 1]).is_err());
        assert!(parse(&vec![0; FILE_SIZE]).is_err());
        assert!(digest_matches(&[0; 8], ZERO_FLAGS));
        assert!(digest_matches(&1u32.to_le_bytes(), ENABLE_FLAG));
        assert!(!digest_matches(&[0; 4], ENABLE_FLAG));
    }

    #[test]
    fn enforces_chunk_bounds_and_unique_complete_acdb_structure() {
        let mut header: Vec<_> = [0x42444341u32, 0, 16].into_iter().flat_map(u32::to_le_bytes).collect();
        header.extend_from_slice(b"CSLU\0\0\0\0CSLU\0\0\0\0");
        assert!(parse_chunks(&header).is_err());
        header[16] = 100;
        assert!(parse_chunks(&header).is_err());
        let mut view = View(b"\x03\0\0\0abcdefgh");
        assert!(view.count(4).is_err());
    }
}
