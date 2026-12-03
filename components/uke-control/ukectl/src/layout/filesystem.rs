// SPDX-License-Identifier: MIT AND Apache-2.0

use crate::{resize, state};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fmt::Write as _;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;
use std::ptr::{self, NonNull};

#[link(name = "blkid")]
extern "C" {
    fn blkid_new_probe() -> *mut c_void;
    fn blkid_free_probe(probe: *mut c_void);
    fn blkid_probe_set_device(probe: *mut c_void, fd: c_int, offset: i64, size: i64) -> c_int;
    fn blkid_probe_enable_partitions(probe: *mut c_void, enabled: c_int) -> c_int;
    fn blkid_probe_set_superblocks_flags(probe: *mut c_void, flags: c_int) -> c_int;
    fn blkid_do_safeprobe(probe: *mut c_void) -> c_int;
    fn blkid_probe_lookup_value(probe: *mut c_void, key: *const c_char, value: *mut *const c_char, count: *mut usize) -> c_int;
}

struct Probe(NonNull<c_void>);
impl Drop for Probe { fn drop(&mut self) { unsafe { blkid_free_probe(self.0.as_ptr()); } } }

impl Probe {
    fn value(&self, key: &CStr) -> Result<Option<String>, String> {
        let mut value = ptr::null();
        let mut size = 0;
        if unsafe { blkid_probe_lookup_value(self.0.as_ptr(), key.as_ptr(), &mut value, &mut size) } != 0 { return Ok(None); }
        if value.is_null() || size == 0 || size > 4096 { return Err("Invalid filesystem observation".into()); }
        let value = unsafe { std::slice::from_raw_parts(value.cast::<u8>(), size) };
        let value = value.strip_suffix(b"\0").unwrap_or(value);
        if value.contains(&0) { return Err("Embedded NUL in filesystem observation".into()); }
        String::from_utf8(value.to_vec()).map(Some).map_err(|_| "Invalid filesystem observation".into())
    }
}

pub(super) struct Filesystem { pub name: String, pub uuid: String, pub bytes: Option<u64>, pub single_device: bool,
    pub external_journal: bool, pub ambiguous: bool, pub encryption: Option<&'static str> }

fn read(file: &File, start: u64, size: u64, within: u64, count: usize) -> Result<Vec<u8>, String> {
    if within.checked_add(count as u64).is_none_or(|end| end > size) { return Err("Filesystem field escapes its partition".into()); }
    let offset = start.checked_add(within).ok_or("Filesystem field overflows storage")?;
    let mut bytes = vec![0; count];
    file.read_exact_at(&mut bytes, offset).map_err(|_| "Cannot read bounded filesystem observation")?;
    Ok(bytes)
}

pub(super) fn uuid(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if [4, 6, 8, 10].contains(&index) { text.push('-'); }
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn signature(file: &File, offset: u64, size: u64) -> Result<Filesystem, String> {
    if size < 512 { return Err("Image is smaller than a sector".into()); }
    let head = read(file, offset, size, 0, size.min(4096) as usize)?;
    let mut result = Filesystem { name: "unknown".into(), uuid: String::new(), bytes: None, single_device: true,
        external_journal: false, ambiguous: false, encryption: None };
    let mut kind = "unknown";
    if head.starts_with(b"LUKS\xba\xbe") { kind = "encrypted"; result.encryption = Some("LUKS"); }
    else if &head[3..11] == b"-FVE-FS-" { kind = "encrypted"; result.encryption = Some("BITLK"); }
    else if &head[3..11] == b"NTFS    " { kind = "ntfs"; }
    else if &head[3..11] == b"EXFAT   " { kind = "exfat"; }
    else if &head[82..90] == b"FAT32   " || &head[54..62] == b"FAT16   " { kind = "vfat"; }
    else if head.len() >= 1144 && head[1080..1082] == [0x53, 0xef] {
        kind = "ext4";
        result.uuid = uuid(&head[1128..1144]);
    } else if head.len() >= 3208 && head[1024..1028] == 0xf2f5_2010u32.to_le_bytes() {
        kind = "f2fs";
        result.uuid = uuid(&head[1132..1148]);
    } else if head.starts_with(b"XFSB") { kind = "xfs"; }
    else if head.len() >= 1028 && head[1024..1028] == 0xe0f5_e1e2u32.to_le_bytes() { kind = "erofs"; }
    else if head.starts_with(b"MSWIM") { kind = "wim"; }
    else if size >= 65_536 + 4096 {
        let btrfs = read(file, offset, size, 65_536, 4096)?;
        if &btrfs[64..72] == b"_BHRfS_M" {
            kind = "btrfs";
            result.uuid = uuid(&btrfs[32..48]);
        }
    }
    result.name = kind.into();
    Ok(result)
}

pub(super) fn inspect(file: &File, capacity: u64, offset: u64, size: u64) -> Result<Filesystem, String> {
    if offset.checked_add(size).is_none_or(|end| end > capacity || end > i64::MAX as u64) {
        return Err("Filesystem signature range is outside selected storage".into());
    }
    let fd = file.as_raw_fd();
    if unsafe { libc::posix_fadvise(fd, offset as i64, size as i64, libc::POSIX_FADV_DONTNEED) } != 0 {
        return Err("Cannot refresh bounded filesystem observations".into());
    }
    let mut result = signature(file, offset, size)?;
    let probe = Probe(NonNull::new(unsafe { blkid_new_probe() }).ok_or("Cannot initialize bounded filesystem probe")?);
    let raw = probe.0.as_ptr();
    const FLAGS: c_int = (1 << 3) | (1 << 5) | (1 << 11); // UUID, TYPE, FSINFO.
    if unsafe { blkid_probe_set_device(raw, fd, offset as i64, size as i64) } != 0
        || unsafe { blkid_probe_enable_partitions(raw, 0) } != 0
        || unsafe { blkid_probe_set_superblocks_flags(raw, FLAGS) } != 0 {
        return Err("Cannot bound filesystem probe".into());
    }
    let status = unsafe { blkid_do_safeprobe(raw) };
    if status < 0 && status != -2 { return Err("Filesystem probe failed; storage errors cannot authorize erasure".into()); }
    result.ambiguous = status == -2;
    if let Some(kind) = probe.value(c"TYPE")?.filter(|kind| !kind.is_empty()) { result.name = kind; }
    if let Some(uuid) = probe.value(c"UUID")?.filter(|uuid| !uuid.is_empty()) { result.uuid = uuid; }
    result.external_journal = probe.value(c"EXT_JOURNAL")?.is_some_and(|value| !value.is_empty());
    if let (Some(blocks), Some(unit)) = (probe.value(c"FSLASTBLOCK")?, probe.value(c"FSBLOCKSIZE")?) {
        let blocks = state::decimal(&blocks).map_err(|_| "Invalid filesystem geometry")?;
        let unit = state::decimal(&unit).map_err(|_| "Invalid filesystem geometry")?;
        result.bytes = Some(blocks.checked_mul(unit).filter(|&bytes| unit != 0 && bytes <= size).ok_or("Filesystem exceeds its admitted partition")?);
    }
    let bytes = |within, count| read(file, offset, size, within, count);
    let nonzero = |within, count| bytes(within, count).map(|field| field.iter().any(|&byte| byte != 0));
    match result.name.as_str() {
        "ext4" => {
            let compat = bytes(1024 + 92, 4)?;
            result.external_journal |= nonzero(1024 + 228, 4)? || (compat[0] & 4 != 0 && !nonzero(1024 + 224, 4)?);
        }
        "xfs" => { result.external_journal = nonzero(16, 8)? || !nonzero(48, 8)?; }
        "btrfs" => {
            let superblock = bytes(65_536, 4096)?;
            let devices = u64::from_le_bytes(superblock[0x88..0x90].try_into().expect("fixed Btrfs superblock field"));
            let device_bytes = u64::from_le_bytes(superblock[0xd1..0xd9].try_into().expect("fixed Btrfs device size field"));
            result.single_device = devices == 1;
            result.bytes = (result.single_device && device_bytes > 0 && device_bytes <= size).then_some(device_bytes);
        }
        "f2fs" => {
            result.bytes = resize::matching_geometry(file, offset, size).ok();
            for start in [1024, 5120] { result.single_device &= !nonzero(start + 2201, 8 * 68)?; }
        }
        _ => (),
    }
    Ok(result)
}
