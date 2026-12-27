// SPDX-License-Identifier: MIT

use super::{require, token};
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, c_void, CStr};
use crate::sha256::Hash;
pub(crate) use crate::sha256::sha256;
use std::fs::{File, OpenOptions};
use std::io::{Read, Result as IoResult};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::ptr::{self, NonNull};

pub(super) const BOOT_CAPACITY: u64 = 96 << 20;

pub(super) fn open_read(path: &Path) -> IoResult<File> {
    OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

pub(super) fn read_block(path: &Path) -> Result<(File, libc::dev_t), String> {
    let file = open_read(path).map_err(|_| "Cannot open a required status source")?;
    let info = file.metadata().map_err(|_| "Boot status requires a block partition")?;
    require(info.file_type().is_block_device(), "Boot status requires a block partition")?;
    Ok((file, info.rdev()))
}

pub(super) fn hash_running(path: &Path) -> Result<String, String> {
    const UNAVAILABLE: &str = "Installed running kernel Image is unavailable";
    let file = open_read(path).map_err(|_| UNAVAILABLE)?;
    let info = file.metadata().map_err(|_| UNAVAILABLE)?;
    require(info.is_file() && (65..BOOT_CAPACITY).contains(&info.len()), UNAVAILABLE)?;
    let mut file = file.take(BOOT_CAPACITY);
    let mut hash = Hash::new()?;
    let mut buffer = [0u8; 65_536];
    loop {
        let count = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("Cannot read installed running Image".into()),
        };
        require(file.limit() != 0, "Installed Image exceeds its bound")?;
        hash.update(&buffer[..count])?;
    }
    require(BOOT_CAPACITY - file.limit() == info.len(), "Installed Image changed during identity check")?;
    hash.finish()
}

#[derive(Debug)]
pub(super) struct Image { pub release: String, pub kernel_hash: String, pub boot_hash: String }

fn scan_banners(bytes: &[u8], names: &mut BTreeSet<String>) {
    let prefix = b"Linux version ";
    for index in memchr::memmem::find_iter(bytes, prefix) {
        let tail = &bytes[index + prefix.len()..];
        let Some(end) = memchr::memchr3(b' ', b'\0', b'\n', tail) else { continue };
        if let Ok(value) = std::str::from_utf8(&tail[..end]) {
            if token(value) && value.as_bytes()[0].is_ascii_digit() { names.insert(value.into()); }
        }
    }
}

#[test]
fn collects_only_complete_numeric_releases_and_preserves_ambiguity() {
    let mut names = BTreeSet::new();
    scan_banners(b"Linux version x7 Linux version \xff\0Linux version 7/4\nLinux version 7.4", &mut names);
    assert!(names.is_empty());

    for delimiter in [b' ', b'\0', b'\n'] {
        let mut bytes = b"\xffLinux version 7.4.0-31-senemos-development".to_vec();
        bytes.push(delimiter);
        let mut found = BTreeSet::new();
        scan_banners(&bytes, &mut found);
        assert_eq!(found, BTreeSet::from(["7.4.0-31-senemos-development".to_string()]));
        names.extend(found);
    }
    scan_banners(b"Linux version 7.4.0-31-senemos-development Linux version 7.4.0-32-senemos\0", &mut names);
    assert_eq!(names.len(), 2);
    assert!(names.contains("7.4.0-32-senemos"));
}

pub(super) fn image(file: &File, capacity: u64) -> Result<Image, String> {
    let mut header = [0u8; 4096];
    file.read_exact_at(&mut header, 0).map_err(|_| "Incomplete boot partition read")?;
    let word = |offset| u32::from_le_bytes(header[offset..offset + 4].try_into().expect("fixed boot header field"));
    require(&header[..8] == b"ANDROID!" && word(40) == 4 && word(20) == 1584 && word(12) == 0 && word(1580) == 0,
        "Unsupported boot image; a kernel-only Android v4 image is required")?;
    let length = u64::from(word(8));
    let start = header.len() as u64;
    require(capacity >= start && (64..=capacity - start).contains(&length), "Invalid boot kernel size")?;
    let mut kernel = Hash::new()?;
    let mut whole = Hash::new()?;
    whole.update(&header)?;
    const OVERLAP: usize = 160;
    let mut buffer = [0u8; 65_536 + OVERLAP];
    let mut overlap = 0;
    let mut offset = start;
    let mut releases = BTreeSet::new();
    while offset < capacity {
        let count = (capacity - offset).min(65_536) as usize;
        file.read_exact_at(&mut buffer[overlap..overlap + count], offset).map_err(|_| "Incomplete boot partition read")?;
        whole.update(&buffer[overlap..overlap + count])?;
        let kernel_count = (start + length).saturating_sub(offset).min(count as u64) as usize;
        if kernel_count != 0 {
            if offset == start {
                require(&buffer[..2] == b"MZ" && &buffer[56..60] == b"ARM\x64", "Unsupported uncompressed ARM64 kernel Image")?;
            }
            let end = overlap + kernel_count;
            kernel.update(&buffer[overlap..end])?;
            scan_banners(&buffer[..end], &mut releases);
            overlap = end.min(OVERLAP);
            buffer.copy_within(end - overlap..end, 0);
        }
        offset += count as u64;
    }
    require(releases.len() == 1, "Kernel release banner is missing or ambiguous")?;
    let release = releases.into_iter().next().ok_or("Kernel release banner is missing or ambiguous")?;
    Ok(Image { release, kernel_hash: kernel.finish()?, boot_hash: whole.finish()? })
}

type Handle = *mut c_void;

#[link(name = "fdisk")]
extern "C" {
    fn fdisk_new_context() -> Handle;
    fn fdisk_unref_context(ctx: Handle);
    fn fdisk_set_ask(ctx: Handle, callback: unsafe extern "C" fn(Handle, Handle, Handle) -> c_int, data: Handle) -> c_int;
    fn fdisk_disable_dialogs(ctx: Handle, disable: c_int) -> c_int;
    fn fdisk_assign_device_by_fd(ctx: Handle, fd: c_int, name: *const c_char, readonly: c_int) -> c_int;
    fn fdisk_is_labeltype(ctx: Handle, kind: c_int) -> c_int;
    fn fdisk_ask_get_type(ask: Handle) -> c_int;
    fn fdisk_get_partitions(ctx: Handle, table: *mut Handle) -> c_int;
    fn fdisk_unref_table(table: Handle);
    fn fdisk_new_iter(direction: c_int) -> Handle;
    fn fdisk_free_iter(iter: Handle);
    fn fdisk_table_next_partition(table: Handle, iter: Handle, partition: *mut Handle) -> c_int;
    fn fdisk_partition_get_name(partition: Handle) -> *const c_char;
    fn fdisk_partition_get_partno(partition: Handle) -> usize;
    fn fdisk_gpt_get_partition_attrs(ctx: Handle, partition: usize, attrs: *mut u64) -> c_int;
}

struct Context(NonNull<c_void>);
impl Drop for Context { fn drop(&mut self) { unsafe { fdisk_unref_context(self.0.as_ptr()); } } }
struct Table(NonNull<c_void>);
impl Drop for Table { fn drop(&mut self) { unsafe { fdisk_unref_table(self.0.as_ptr()); } } }
struct Iter(NonNull<c_void>);
impl Drop for Iter { fn drop(&mut self) { unsafe { fdisk_free_iter(self.0.as_ptr()); } } }

unsafe extern "C" fn ask(_: Handle, ask: Handle, data: Handle) -> c_int {
    match fdisk_ask_get_type(ask) {
        3 | 4 => { *data.cast::<bool>() = true; 0 }
        5 => 0,
        _ => -libc::EINVAL,
    }
}

pub(super) fn gpt_flags(file: &File) -> Result<[u64; 2], String> {
    const GPT: c_int = 1 << 5;
    let mut warning = false;
    // The callbacks are synchronous, and the context releases its resources before warning drops.
    unsafe {
        let context = Context(NonNull::new(fdisk_new_context()).ok_or("Cannot inspect GPT slot metadata")?);
        let ctx = context.0.as_ptr();
        require(fdisk_set_ask(ctx, ask, (&mut warning as *mut bool).cast()) == 0
            && fdisk_disable_dialogs(ctx, 1) == 0, "Cannot configure GPT status reader")?;
        require(fdisk_assign_device_by_fd(ctx, file.as_raw_fd(), c"Uke boot metadata".as_ptr(), 1) == 0
            && fdisk_is_labeltype(ctx, GPT) == 1, "Cannot read Uke GPT")?;
        let mut raw = ptr::null_mut();
        require(fdisk_get_partitions(ctx, &mut raw) == 0, "Cannot read GPT partitions")?;
        let table = Table(NonNull::new(raw).ok_or("Cannot allocate GPT status reader")?);
        let iter = Iter(NonNull::new(fdisk_new_iter(0)).ok_or("Cannot allocate GPT status reader")?);
        let mut result = [None, None];
        loop {
            let mut partition = ptr::null_mut();
            let code = fdisk_table_next_partition(table.0.as_ptr(), iter.0.as_ptr(), &mut partition);
            if code > 0 { break; }
            require(code == 0 && !partition.is_null(), "Cannot enumerate GPT partitions")?;
            let name = fdisk_partition_get_name(partition);
            if name.is_null() { continue; }
            let index = match CStr::from_ptr(name).to_bytes() { b"boot_a" => 0, b"boot_b" => 1, _ => continue };
            let mut flags = 0;
            require(result[index].is_none() && fdisk_gpt_get_partition_attrs(ctx, fdisk_partition_get_partno(partition), &mut flags) == 0,
                "Ambiguous GPT boot partition")?;
            result[index] = Some(flags);
        }
        match result {
            [Some(a), Some(b)] if !warning => Ok([a, b]),
            _ => Err("Both boot slots and warning-free GPT metadata are required".into()),
        }
    }
}
