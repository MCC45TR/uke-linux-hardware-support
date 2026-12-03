// SPDX-License-Identifier: MIT

use super::executor::utility;
use crate::{block, state};
use serde_json::Value;
use std::ffi::{CString, OsStr};
use std::fs::{self, File, OpenOptions};
use std::os::unix::{ffi::OsStrExt, fs::{FileTypeExt, MetadataExt, OpenOptionsExt}};
use std::path::{Path, PathBuf};

const NODES: &str = "/run/uke-control-layout-nodes";
const DEPENDENCY: &str = "Partition is mounted, swapped, held or unavailable";

fn number(text: &str) -> Result<u64, String> {
    let (major, minor) = text.trim_end_matches('\n').split_once(':').ok_or("Invalid block device number")?;
    let parse = |value: &str| state::decimal(value.trim()).ok().and_then(|digits| u32::try_from(digits).ok()).ok_or("Invalid block device number");
    Ok(libc::makedev(parse(major)?, parse(minor)?))
}

fn text(path: &Path, size: u64) -> Result<String, String> {
    String::from_utf8(state::read_bounded(path, size).map_err(|_| "Cannot read bounded block identity")?)
        .map_err(|_| "Invalid kernel block identity".into())
}

fn name(identity: &Value) -> Result<&str, String> {
    identity["kernel_name"].as_str().filter(|value| !value.is_empty() && value.len() <= 64
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)))
        .ok_or_else(|| "Invalid admitted UFS LUN name".into())
}

fn assert_node(path: &Path, expected: u64, owned: bool) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "Cannot inspect exact partition handle")?;
    if !meta.file_type().is_block_device() || meta.rdev() != expected ||
        (owned && (meta.uid() != 0 || meta.nlink() != 1 || meta.mode() & 0o7777 != 0o600)) {
        return Err("Untrusted partition handle".into());
    }
    Ok(())
}

fn create_node(path: &Path, device: u64, allow_owned_stale: bool) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if allow_owned_stale && meta.file_type().is_block_device() && meta.uid() == 0 && meta.nlink() == 1 && meta.mode() & 0o7777 == 0o600 => {
            if meta.rdev() == device { return Ok(()); }
            fs::remove_file(path).map_err(|_| "Cannot remove stale owned layout partition handle")?;
        }
        Ok(_) => return Err("An untrusted pre-existing partition handle was preserved".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("Cannot inspect private partition handle".into()),
    }
    let filename = CString::new(path.as_os_str().as_bytes()).map_err(|_| "Invalid private partition handle")?;
    if unsafe { libc::mknod(filename.as_ptr(), libc::S_IFBLK | 0o600, device) } != 0 { return Err("Cannot create private partition handle".into()); }
    assert_node(path, device, true)
}

pub(super) fn writable_disk(identity: &Value, expected: &File, exclusive: bool) -> Result<File, String> {
    let path = Path::new("/dev").join(name(identity)?);
    let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK | if exclusive { libc::O_EXCL } else { 0 };
    let disk = OpenOptions::new().read(true).write(true).custom_flags(flags).open(path).map_err(|_| "Cannot retain the exact admitted UFS LUN for writing")?;
    let before = expected.metadata().map_err(|_| "Cannot inspect the observed disk")?;
    let now = disk.metadata().map_err(|_| "Cannot inspect the admitted disk")?;
    if !now.file_type().is_block_device() || before.rdev() != now.rdev() ||
        Some(block::capacity(&disk, now.rdev()).map_err(|_| "Cannot inspect admitted disk capacity")?) != identity["bytes"].as_u64() {
        return Err("Writable UFS LUN differs from the previously observed disk".into());
    }
    Ok(disk)
}

pub(super) struct Node { pub path: PathBuf, pub number: u64, pub bytes: u64, index: u32 }

impl Node {
    pub(super) fn open(identity: &Value, row: &Value) -> Result<Self, String> {
        let index = row["index"].as_u64().filter(|value| (1..=128).contains(value)).ok_or("Invalid partition index")? as u32;
        let base = name(identity)?;
        let separator = if base.as_bytes().last().is_some_and(u8::is_ascii_digit) { "p" } else { "" };
        let name = format!("{base}{separator}{index}");
        let sysfs = Path::new("/sys/class/block").join(&name);
        let actual = sysfs.canonicalize().map_err(|_| "The reviewed kernel partition is unavailable")?;
        let expected_path = identity["sysfs_path"].as_str().map(Path::new).ok_or("Missing admitted UFS identity")?;
        if actual.parent() != Some(expected_path) { return Err("Partition no longer belongs to the admitted UFS LUN".into()); }
        let bytes = |key| state::decimal(text(&actual.join(key), 128)?.trim_end_matches('\n'))?.checked_mul(512)
            .ok_or_else(|| "Kernel partition geometry overflow".to_string());
        let offset = bytes("start")?;
        let bytes = bytes("size")?;
        if row["offset"] != offset || row["bytes"] != bytes { return Err("Kernel partition range differs from the reviewed plan".into()); }
        let device = number(&text(&actual.join("dev"), 128)?)?;
        state::private_directory(Path::new(NODES))?;
        let path = Path::new(NODES).join(name);
        create_node(&path, device, true)?;
        Ok(Self { path, number: device, bytes, index })
    }

    pub(super) fn file(&self, exclusive: bool) -> Result<File, String> {
        let flags = libc::O_NOFOLLOW | libc::O_NONBLOCK | if exclusive { libc::O_EXCL } else { 0 };
        let file = OpenOptions::new().read(true).custom_flags(flags).open(&self.path).map_err(|_| DEPENDENCY)?;
        let metadata = file.metadata().map_err(|_| DEPENDENCY)?;
        if !metadata.file_type().is_block_device() || metadata.rdev() != self.number || metadata.uid() != 0
            || metadata.mode() & 0o7777 != 0o600 || metadata.nlink() != 1 ||
            block::capacity(&file, self.number).map_err(|_| DEPENDENCY)? != self.bytes {
            return Err("Partition handle changed after it was admitted".into());
        }
        Ok(file)
    }
}

pub(super) struct View { pub path: PathBuf, pub number: u64, pub bytes: u64, index: u32, name: String, active: bool }

impl View {
    pub(super) fn open(node: &Node) -> Result<Self, String> {
        drop(node.file(true)?);
        let name = format!("uke-layout-{}-{}", std::process::id(), node.index);
        let id = format!("UKE-LAYOUT-{name}");
        let table = format!("0 {} linear {}:{} 0", node.bytes / 512, libc::major(node.number), libc::minor(node.number));
        let call = |args: &[&str]| utility("dmsetup", &args.iter().map(OsStr::new).collect::<Vec<_>>(), None);
        call(&["--noudevsync", "create", &name, "--uuid", &id, "--table", &table])?;
        let mut result = Self { path: PathBuf::new(), number: 0, bytes: node.bytes, index: node.index, name, active: true };
        let output = call(&["info", "-c", "--noheadings", "--separator", ":", "-o", "major,minor", &result.name])?;
        result.number = number(std::str::from_utf8(&output).map_err(|_| "Invalid bounded view identity")?)?;
        let sysfs = Path::new("/sys/dev/block").join(format!("{}:{}", libc::major(result.number), libc::minor(result.number))).canonicalize()
            .map_err(|_| "Cannot identify the bounded view in sysfs")?;
        let peers = fs::read_dir(sysfs.join("slaves")).map_err(|_| "Cannot read bounded dependency inventory")?
            .map(|entry| entry.map(|entry| entry.path())).collect::<Result<Vec<_>, _>>().map_err(|_| "Cannot read bounded dependency inventory")?;
        if text(&sysfs.join("dm/uuid"), 256)?.trim_end_matches('\n') != id || peers.len() != 1 || number(&text(&peers[0].join("dev"), 128)?)? != node.number {
            return Err("Bounded view has different ownership or backing devices".into());
        }
        let path = Path::new(NODES).join(&result.name);
        create_node(&path, result.number, false)?;
        result.path = path;
        drop(result.volume().file(false)?);
        Ok(result)
    }

    pub(super) fn volume(&self) -> Node {
        Node { path: self.path.clone(), number: self.number, bytes: self.bytes, index: self.index }
    }

    pub(super) fn close(&mut self) -> Result<(), String> {
        if !self.active { return Ok(()); }
        utility("dmsetup", &[OsStr::new("--noudevsync"), OsStr::new("remove"), OsStr::new(&self.name)], None)
            .map_err(|error| format!("Cannot release bounded view {}: {error}", self.name))?;
        self.active = false;
        if !self.path.as_os_str().is_empty() {
            assert_node(&self.path, self.number, true)?;
            fs::remove_file(&self.path).map_err(|_| "Cannot remove the private bounded handle")?;
        }
        Ok(())
    }
}

impl Drop for View { fn drop(&mut self) { let _ = self.close(); } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_one_complete_dm_device_number() {
        assert_eq!(number("   254: 17\n").unwrap(), libc::makedev(254, 17));
        assert!(number("254:17\n252:12\n").is_err());
        assert!(number("254:17:a\n").is_err());
        assert!(number("+254:17\n").is_err());
    }
}
