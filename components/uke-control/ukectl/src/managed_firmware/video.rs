// SPDX-License-Identifier: MIT
// The retained, hash-pinned Uke Iris firmware importer.

use std::ffi::{CStr, CString};
use std::fs::{File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::install_profile::stored::Directory;
use crate::sha256::sha256;

use super::stock;
use super::storage::{component, present, read_file, require};

const FILE: &CStr = c"vpu30_2v.mbn";
const SIZE: usize = 2_331_336;
const CEILING: usize = 8 * 1024 * 1024;
const FACTORY: &str = "/usr/lib/firmware/qcom/uke/video/vpu30_2v.mbn";

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("checked firmware ELF field"))
}

fn check_layout(bytes: &[u8]) -> io::Result<()> {
    const HEADERS: usize = 22 * 32;
    require(bytes.len() >= HEADERS && bytes.starts_with(b"\x7fELF\x01\x01") && word(bytes, 16) >> 16 == 94
        && word(bytes, 28) as usize <= bytes.len() - HEADERS && word(bytes, 40) >> 16 == 32
        && word(bytes, 44) & 0xffff == 22, "Admitted firmware ELF layout differs")?;
    let table = word(bytes, 28) as usize;
    let mut low = u64::MAX;
    let mut high = 0;
    for header in bytes[table..table + HEADERS].chunks_exact(32) {
        let flags = word(header, 24);
        let memory = word(header, 20);
        if word(header, 0) != 1 || memory == 0 || flags & 0x0700_0000 == 0x0200_0000 { continue; }
        let offset = word(header, 4) as usize;
        let size = word(header, 16) as usize;
        require(offset <= bytes.len() && size <= bytes.len() - offset && size <= memory as usize,
            "Firmware segment bounds differ")?;
        let address = u64::from(word(header, 12));
        low = low.min(address & !4095);
        high = high.max((address + u64::from(memory)).next_multiple_of(4096));
    }
    require(low < high && high - low == 0x80_0000, "Firmware exceeds the qualified video memory span")
}

fn admitted(bytes: &[u8]) -> io::Result<bool> {
    if bytes.len() != SIZE { return Ok(false); }
    let hash = sha256(bytes).map_err(io::Error::other)?;
    if !matches!(hash.as_str(),
        "2ad782a1eace4556f13178c82480e672bb2063818f438864f45067347ccdeb2a" |
        "3a4cac666ed1cd1ab5cb55f975dc724fd3e10603713b382f390484c37548d231")
    {
        return Ok(false);
    }
    check_layout(bytes)?;
    Ok(true)
}

pub(crate) fn local(super_partition: impl FnOnce() -> io::Result<(File, u64)>) -> io::Result<Vec<u8>> {
    let path = Path::new(FACTORY);
    if present(path)? {
        let image = read_file(path, CEILING)?;
        require(admitted(&image)?, "Packaged OEM input is not already admitted")?;
        return Ok(image);
    }
    let (source, size) = super_partition()?;
    stock::from_super(&source, size, "cat /firmware/vpu30_2v.mbn", CEILING, admitted)?
        .ok_or_else(|| io::Error::other("No hash-admitted local video firmware found"))
}

fn destination(directory: &Directory, name: &CStr) -> io::Result<Directory> {
    directory.child(name, Some(0o700))?.ok_or_else(|| io::Error::other("Missing protected video firmware directory"))
}

pub(crate) fn import(
    release: &str, running: &str, apply: bool, super_partition: impl FnOnce() -> io::Result<(File, u64)>,
) -> io::Result<()> {
    require(component(release), "Invalid versioned video firmware release")?;
    let root = Path::new("/usr/lib/firmware");
    let path = root.join(release).join("qcom/uke/vpu30_2v.mbn");
    if present(&path)? {
        require(admitted(&read_file(&path, CEILING)?)?, "Existing versioned video firmware is not admitted")?;
        println!("Versioned device-local video firmware already verified");
        return Ok(());
    }
    require(release != running, "Firmware import is confined to a non-running kernel release")?;
    let image = local(super_partition)?;
    if !apply { return Ok(()); }
    let name = CString::new(release).map_err(io::Error::other)?;
    let target = destination(&Directory::open(root, false)?, &name)?;
    let target = destination(&destination(&target, c"qcom")?, c"uke")?;
    let pending = target.temporary(".uke-video-")?;
    pending.file().set_permissions(Permissions::from_mode(0o644))?;
    pending.file().write_all(&image)?;
    match pending.commit_once(FILE) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error),
    }
    let published = read_file(&path, CEILING)?;
    require(published == image, "Versioned firmware readback differs")?;
    println!("Imported hash-admitted device-local video firmware for {release}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_video_elf_segments_and_keeps_hash_admission_independent() {
        let mut image = vec![0; SIZE];
        image[..6].copy_from_slice(b"\x7fELF\x01\x01");
        for (offset, value) in [(16, 94u32 << 16), (28, 64), (40, 32u32 << 16), (44, 22),
            (64, 1), (68, 4096), (76, 0x100_0000), (80, 4096), (84, 0x80_0000)]
        {
            image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        check_layout(&image).unwrap();
        assert!(!admitted(&image).unwrap());
        image[84..88].copy_from_slice(&0x80_0001u32.to_le_bytes());
        assert!(check_layout(&image).is_err());
        image[68..72].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(check_layout(&image).unwrap_err().to_string().contains("segment bounds"));
    }
}
