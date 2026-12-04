// SPDX-License-Identifier: MIT
// Stock source format and identities retained from Uke's firmware importer.

use std::io;
use std::path::Path;

use crate::sha256::sha256;

use super::fat::Fat;
use super::publish::Family;
use super::storage::{present, read_file, require};

const MAXIMUM_MDT: usize = 1024 * 1024;
const AUTH_SIZE: usize = 147_544;
const AUTH_SHA: &str = "00ac86c1fab57ef36de58816d303d13eb576f2f0a466309cdd73e149ff3d9ef6";
const MCU_SIZE: usize = 82_740;
const MCU_SHA: &str = "b17fa938cf5613dfa550179d6fc40cfbaa831d534a16a22282e2904e845fa7c4";

fn digest(bytes: &[u8]) -> io::Result<String> {
    sha256(bytes).map_err(|_| io::Error::other("SHA-256 failed"))
}

fn field(bytes: &[u8], position: usize, width: usize, reason: &'static str) -> io::Result<u64> {
    let input = bytes.get(position..).and_then(|input| input.get(..width)).ok_or_else(|| io::Error::other(reason))?;
    let mut word = [0; 8];
    word[..width].copy_from_slice(input);
    Ok(u64::from_le_bytes(word))
}

fn mdt_table(mdt: &[u8]) -> io::Result<(usize, usize)> {
    let word = |position, width| field(mdt, position, width, "Truncated firmware field");
    require((52..=MAXIMUM_MDT).contains(&mdt.len()), "Stock CDSP MDT size is outside bounds")?;
    let count = word(44, 2)? as usize;
    require(mdt[..7] == [0x7f, b'E', b'L', b'F', 1, 1, 1] && word(40, 2)? == 52 && word(42, 2)? == 32
        && (1..=64).contains(&count), "Stock CDSP ELF32 layout differs")?;
    let offset = word(28, 4)? as usize;
    require(offset >= 52 && offset <= mdt.len() && count * 32 <= mdt.len() - offset, "CDSP program table exceeds MDT bounds")?;
    Ok((offset, count))
}

pub(super) fn mdt_summary(mdt: &[u8]) -> io::Result<String> {
    let (offset, count) = mdt_table(mdt)?;
    let end = offset + count * 32;
    Ok(format!("bytes={} sha256={} elf_table_bytes={end} elf_table_sha256={}", mdt.len(), digest(mdt)?, digest(&mdt[..end])?))
}

pub(super) fn admitted_mcu(bytes: &[u8]) -> io::Result<bool> {
    Ok(bytes.len() == MCU_SIZE && digest(bytes)? == MCU_SHA)
}

pub(super) fn factory_mcu(path: &Path) -> io::Result<Option<Vec<u8>>> {
    if !present(path)? { return Ok(None); }
    let bytes = read_file(path, MCU_SIZE)?;
    require(admitted_mcu(&bytes)?, "Packaged MCU identity differs from the exact admitted Uke image")?;
    Ok(Some(bytes))
}

pub(super) fn cdsp_family(fat: &Fat<'_>) -> io::Result<Family> {
    let descriptors = [
        ("cdsp", "CDSP", "a09aef39a76724011483fc2450c2cdbf00b7bead7d35aedaa0ff0e91956d27e2", 0x1400000usize),
        ("cdsp_dtb", "CDSP_DTB", "e2d7230f7850c42e66a04087dd4b94256bc505943e12e86085620c734c177110", 0x80000usize),
    ];
    let mut out = Family::new();
    for (name, upper, identity, maximum) in descriptors {
        let mdt = fat.image_file(&format!("{upper}.MDT"), MAXIMUM_MDT)?;
        require(digest(&mdt)? == identity, "Stock CDSP MDT identity is not admitted")?;
        let (offset, count) = mdt_table(&mdt)?;
        let mut total = 0;
        for (index, header) in mdt[offset..offset + 32 * count].chunks_exact(32).enumerate() {
            let word = |position| u32::from_le_bytes(header[position..position + 4].try_into().unwrap());
            let start = word(4) as usize;
            let length = word(16) as usize;
            let flags = word(24);
            if length == 0 || (word(0) != 1 && flags & 0x0700_0000 != 0x0200_0000) { continue; }
            require(length <= maximum, "CDSP split image exceeds its reserved region")?;
            if start <= mdt.len() && length <= mdt.len() - start { continue; }
            total += length;
            require(total <= maximum + MAXIMUM_MDT, "CDSP split family is oversized")?;
            let data = fat.image_file(&format!("{upper}.B{index:02}"), maximum)?;
            require(data.len() == length, "CDSP split image size differs from its authenticated metadata")?;
            out.insert(format!("{name}.b{index:02}"), data);
        }
        out.insert(format!("{name}.mdt"), mdt);
    }
    Ok(out)
}

fn join(mdt: &[u8], mut read: impl FnMut(&str, usize) -> io::Result<Vec<u8>>) -> io::Result<Vec<u8>> {
    let word = |position, width| field(mdt, position, width, "Truncated authentication ELF field");
    require((64..=MAXIMUM_MDT).contains(&mdt.len()) && mdt.starts_with(b"\x7fELF")
        && matches!(mdt[4], 1 | 2) && mdt[5..7] == [1, 1] && word(18, 2)? == 183,
        "Authentication metadata is not the retained little-endian AArch64 ELF")?;
    let elf64 = mdt[4] == 2;
    let (header, length, field_width) = if elf64 { (64, 56, 8) } else { (52, 32, 4) };
    let offset = word(if elf64 { 32 } else { 28 }, field_width)?;
    let count = word(if elf64 { 56 } else { 44 }, 2)? as usize;
    require(word(if elf64 { 52 } else { 40 }, 2)? == header && word(if elf64 { 54 } else { 42 }, 2)? == length as u64
        && count == 9 && (header..=mdt.len() as u64).contains(&offset)
        && count * length <= mdt.len() - offset as usize, "Authentication program table differs from the retained nine-part image")?;
    let mut bytes = vec![0; AUTH_SIZE];
    let mut written = vec![false; AUTH_SIZE];
    for index in 0..count {
        let cursor = offset as usize + index * length;
        let start = word(cursor + if elf64 { 8 } else { 4 }, field_width)?;
        let size = word(cursor + if elf64 { 32 } else { 16 }, field_width)?;
        require(start <= AUTH_SIZE as u64 && size <= AUTH_SIZE as u64 - start, "Authentication segment exceeds the fixed image")?;
        if size == 0 { continue; }
        let part = read(&format!("DEVAUTH.B{index:02}"), AUTH_SIZE)?;
        require(part.len() as u64 == size, "Authentication split size differs from its metadata")?;
        for (index, value) in (start as usize..).zip(part) {
            require(!written[index] || bytes[index] == value, "Authentication split overlaps disagree")?;
            written[index] = true;
            bytes[index] = value;
        }
    }
    Ok(bytes)
}

pub(super) fn admitted_auth(bytes: &[u8]) -> io::Result<bool> {
    Ok(bytes.len() == AUTH_SIZE && digest(bytes)? == AUTH_SHA)
}

pub(super) fn inspect_auth(fat: &Fat<'_>) -> io::Result<Vec<u8>> {
    let mdt = fat.image_file("DEVAUTH.MDT", MAXIMUM_MDT)?;
    join(&mdt, |name, maximum| fat.image_file(name, maximum))
}

pub(super) fn auth_image(fat: &Fat<'_>) -> io::Result<Vec<u8>> {
    let bytes = inspect_auth(fat)?;
    require(admitted_auth(&bytes)?, "Reconstructed authentication image is not the retained Uke TA")?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_only_checked_elf_class_and_consistent_synthetic_parts() {
        let mut mdt = vec![0; 52 + 9 * 32];
        mdt[..7].copy_from_slice(b"\x7fELF\x01\x01\x01");
        mdt[18..20].copy_from_slice(&183u16.to_le_bytes());
        mdt[28..32].copy_from_slice(&52u32.to_le_bytes());
        for (position, value) in [(40, 52u16), (42, 32), (44, 9)] {
            mdt[position..position + 2].copy_from_slice(&value.to_le_bytes());
        }
        for index in 0..9 {
            let offset = 52 + index * 32;
            mdt[offset + 4..offset + 8].copy_from_slice(&(index as u32 * 32).to_le_bytes());
            mdt[offset + 16..offset + 20].copy_from_slice(&8u32.to_le_bytes());
        }
        let payload = |name: &str, maximum| {
            assert_eq!(maximum, AUTH_SIZE);
            Ok(vec![name.as_bytes()[10]; 8])
        };
        let bytes = join(&mdt, payload).unwrap();
        assert_eq!(&bytes[32..40], b"11111111");
        assert!(!admitted_auth(&bytes).unwrap());
        mdt[88..92].fill(0);
        assert!(join(&mdt, payload).unwrap_err().to_string().contains("overlaps"));
        mdt[44] = 8;
        assert!(join(&mdt, payload).unwrap_err().to_string().contains("nine-part"));
    }
}
