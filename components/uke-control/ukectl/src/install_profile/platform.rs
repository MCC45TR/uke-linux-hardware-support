// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsStr};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::{classify, root_mount, Profile, RootMount};

// These Linux UAPI requests return filesystem and member identity.
const BTRFS_IOC_FS_INFO: libc::c_ulong = 0x8400_941f;
const BTRFS_IOC_DEV_INFO: libc::c_ulong = 0xd000_941e;
const BTRFS_SUPER_MAGIC: libc::c_long = 0x9123_683e;

#[repr(C)]
struct BtrfsFilesystemInfo {
    max_id: u64,
    num_devices: u64,
    unused: [u8; 1008],
}

#[repr(C)]
struct BtrfsDeviceInfo {
    id: u64,
    uuid: [u8; 16],
    unused: [u8; 3048],
    path: [u8; 1024],
}

const _: () = assert!(std::mem::size_of::<BtrfsFilesystemInfo>() == 1024);
const _: () = assert!(std::mem::size_of::<BtrfsDeviceInfo>() == 4096);
const _: () = assert!(std::mem::offset_of!(BtrfsDeviceInfo, path) == 3072);

fn number(device: libc::dev_t) -> (u32, u32) {
    (libc::major(device), libc::minor(device))
}

fn btrfs_root_device(expected: (u32, u32)) -> Result<(u32, u32), &'static str> {
    const SINGLE: &str = "Single-device Btrfs root identity required";
    const MEMBER: &str = "Btrfs root member is missing or is not a block device";
    let root = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY).open("/").map_err(|_| SINGLE)?;
    if number(root.metadata().map_err(|_| SINGLE)?.dev()) != expected {
        return Err(SINGLE);
    }
    let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
    // fstatfs initializes the output on success.
    if unsafe { libc::fstatfs(root.as_raw_fd(), filesystem.as_mut_ptr()) } != 0
        || unsafe { filesystem.assume_init() }.f_type != BTRFS_SUPER_MAGIC
    {
        return Err(SINGLE);
    }
    let mut info = BtrfsFilesystemInfo { max_id: 0, num_devices: 0, unused: [0; 1008] };
    if unsafe { libc::ioctl(root.as_raw_fd(), BTRFS_IOC_FS_INFO, &mut info) } != 0
        || info.num_devices != 1 || info.max_id == 0
    {
        return Err(SINGLE);
    }
    let mut member = BtrfsDeviceInfo { id: info.max_id, uuid: [0; 16], unused: [0; 3048], path: [0; 1024] };
    if unsafe { libc::ioctl(root.as_raw_fd(), BTRFS_IOC_DEV_INFO, &mut member) } != 0 {
        return Err(MEMBER);
    }
    member_number(&member, |path| fs::metadata(path), MEMBER)
}

fn member_number(
    member: &BtrfsDeviceInfo,
    metadata: impl FnOnce(&Path) -> std::io::Result<fs::Metadata>,
    refusal: &'static str,
) -> Result<(u32, u32), &'static str> {
    let path = CStr::from_bytes_until_nul(&member.path).map_err(|_| refusal)?;
    let path = Path::new(OsStr::from_bytes(path.to_bytes()));
    if !path.is_absolute() || member.uuid == [0; 16] { return Err(refusal); }
    let device = metadata(path).map_err(|_| refusal)?;
    if !device.file_type().is_block_device() { return Err(refusal); }
    Ok(number(device.rdev()))
}

fn read_file(file: File, limit: u64) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "Profile input unreadable or oversized";
    let mut output = Vec::new();
    file.take(limit + 1).read_to_end(&mut output).map_err(|_| UNREADABLE)?;
    if output.len() as u64 > limit { return Err(UNREADABLE); }
    Ok(output)
}

pub(super) fn observation(path: &Path, limit: u64) -> Result<Vec<u8>, &'static str> {
    let input = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(|_| "Cannot open profile descriptor")?;
    read_file(input, limit)
}

pub(crate) fn inspect_root() -> Result<(RootMount, Profile), &'static str> {
    let mounts = observation(Path::new("/proc/self/mountinfo"), 1024 * 1024)?;
    let root = root_mount(&mounts, btrfs_root_device)?;
    let (major, minor) = root.device;
    let real = Path::new("/sys/dev/block").join(format!("{major}:{minor}"))
        .canonicalize().map_err(|_| "Physical partition root required")?;
    if !real.starts_with("/sys/devices") || real.components().any(|part| part.as_os_str() == "virtual")
        || !real.join("partition").is_file()
    {
        return Err("Physical partition root required");
    }
    let path = real.as_os_str().as_bytes();
    let physical = path.windows(b"/1d84000.ufshc/".len()).any(|part| part == b"/1d84000.ufshc/")
        && path.windows(b"/block/".len()).any(|part| part == b"/block/");
    let uevent = observation(&real.join("uevent"), 8192)?;
    let cmdline = observation(Path::new("/proc/cmdline"), 8192)?;
    let profile = if super::unified::requested(&cmdline) {
        if root.device != (major, minor) || !physical {
            return Err("Unified boot requires a directly mounted physical UFS partition");
        }
        super::unified::inspect(&root, &uevent, &cmdline)?
    } else {
        classify(&uevent, &cmdline, physical, root.filesystem)?
    };
    Ok((root, profile))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn btrfs_member_path_is_absolute_terminated_and_identified_before_lookup() {
        let mut member = BtrfsDeviceInfo { id: 7, uuid: [0; 16], unused: [0; 3048], path: [0; 1024] };
        let reject_lookup = |_: &Path| panic!("invalid member must fail before lookup");
        member.path[..8].copy_from_slice(b"/dev/foo");
        assert!(member_number(&member, reject_lookup, "fixture").is_err());
        member.uuid[0] = 1;
        member.path[0] = b'x';
        assert!(member_number(&member, reject_lookup, "fixture").is_err());
        member.path.fill(b'x');
        member.path[0] = b'/';
        assert!(member_number(&member, reject_lookup, "fixture").is_err());
        member.path.fill(0);
        member.path[..8].copy_from_slice(b"/dev/foo");
        let looked_up = std::cell::Cell::new(false);
        assert!(member_number(&member, |path| {
            assert_eq!(path, Path::new("/dev/foo"));
            looked_up.set(true);
            fs::metadata("/dev/null")
        }, "fixture").is_err());
        assert!(looked_up.get());
    }
}
