// SPDX-License-Identifier: MIT

use crate::{block, process};
use std::ffi::{c_char, c_int, c_long, c_uint, c_void, CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::ptr::{self, NonNull};
use std::time::Duration;

const MAX_PARTITION_BYTES: u64 = 2 << 40;
const EXT2_FLAG_SUPER_ONLY: c_int = 0x800;
const EXT2_FLAG_64BITS: c_int = 0x20000;
const MNT_ITER_BACKWARD: c_int = 1;

#[repr(C)]
struct Ext2Filesystem {
    magic: c_long,
    io: *mut c_void,
    flags: c_int,
    device_name: *mut c_char,
    superblock: *mut c_void,
    block_size: c_uint,
}

#[link(name = "ext2fs")]
extern "C" {
    static unix_io_manager: *mut c_void;
    fn ext2fs_open(
        name: *const c_char,
        flags: c_int,
        superblock: c_int,
        block_size: c_uint,
        manager: *mut c_void,
        filesystem: *mut *mut Ext2Filesystem,
    ) -> c_long;
    fn ext2fs_blocks_count(superblock: *const c_void) -> u64;
    fn ext2fs_free(filesystem: *mut Ext2Filesystem);
}

#[link(name = "mount")]
extern "C" {
    fn mnt_new_table_from_file(path: *const c_char) -> *mut c_void;
    fn mnt_unref_table(table: *mut c_void);
    fn mnt_table_find_target(table: *mut c_void, target: *const c_char, direction: c_int)
        -> *mut c_void;
    fn mnt_fs_get_fstype(mount: *mut c_void) -> *const c_char;
    fn mnt_fs_get_devno(mount: *mut c_void) -> libc::dev_t;
}

struct Filesystem(NonNull<Ext2Filesystem>);

impl Drop for Filesystem {
    fn drop(&mut self) {
        // The read-only filesystem was opened successfully by libext2fs.
        unsafe { ext2fs_free(self.0.as_ptr()) };
    }
}

struct MountTable(NonNull<c_void>);

impl Drop for MountTable {
    fn drop(&mut self) {
        // mnt_new_table_from_file transfers one reference to the caller.
        unsafe { mnt_unref_table(self.0.as_ptr()) };
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Geometry {
    blocks: u64,
    block_size: u64,
}

fn ext4_root(mountinfo: &Path, device: libc::dev_t) -> bool {
    let Ok(path) = CString::new(mountinfo.as_os_str().as_bytes()) else {
        return false;
    };
    // All pointers from libmount are checked and used while the table is live.
    unsafe {
        let Some(table) = NonNull::new(mnt_new_table_from_file(path.as_ptr())) else {
            return false;
        };
        let table = MountTable(table);
        let mount = mnt_table_find_target(table.0.as_ptr(), b"/\0".as_ptr().cast(), MNT_ITER_BACKWARD);
        if mount.is_null() {
            return false;
        }
        let filesystem = mnt_fs_get_fstype(mount);
        !filesystem.is_null()
            && CStr::from_ptr(filesystem).to_bytes() == b"ext4"
            && mnt_fs_get_devno(mount) == device
    }
}

fn read_geometry(device: &File) -> Result<Geometry, &'static str> {
    let path = CString::new(format!("/proc/self/fd/{}", device.as_raw_fd())).unwrap();
    let mut filesystem = ptr::null_mut();
    // libext2fs opens the pinned device read-only, checks the superblock, and
    // returns an owned handle containing the public struct_ext2_filsys prefix.
    unsafe {
        if ext2fs_open(
            path.as_ptr(),
            EXT2_FLAG_SUPER_ONLY | EXT2_FLAG_64BITS,
            0,
            0,
            unix_io_manager,
            &mut filesystem,
        ) != 0
        {
            return Err("Cannot read the ext4 superblock");
        }
        let filesystem = Filesystem(NonNull::new(filesystem).ok_or("Cannot read the ext4 superblock")?);
        let geometry = filesystem.0.as_ref();
        Ok(Geometry {
            blocks: ext2fs_blocks_count(geometry.superblock),
            block_size: u64::from(geometry.block_size),
        })
    }
}

fn require_full_capacity(capacity: u64, geometry: &Geometry) -> Result<u64, String> {
    let Geometry { blocks, block_size } = *geometry;
    if !(1..=MAX_PARTITION_BYTES).contains(&capacity)
        || !(1024..=65536).contains(&block_size)
        || blocks == 0
        || blocks > capacity / block_size
    {
        return Err("Invalid ext4 or partition capacity".into());
    }
    let filesystem = blocks * block_size;
    if capacity - filesystem >= block_size {
        return Err(format!(
            "EXT4 capacity incomplete: filesystem={filesystem} partition={capacity}"
        ));
    }
    Ok(filesystem)
}

fn physical_uke_profile(output: &[u8]) -> bool {
    matches!(output, b"userdata\n" | b"linux\n")
}

pub fn verify() -> Result<String, String> {
    const ROOT_REQUIRED: &str = "Mounted ext4 root required";
    const IDENTITY_REQUIRED: &str = "Cannot verify the mounted root partition identity and capacity";
    // geteuid has no pointer arguments and cannot fail on Linux.
    if unsafe { libc::geteuid() } != 0 {
        return Err("Root privileges required for capacity verification".into());
    }
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY)
        .open("/")
        .map_err(|_| ROOT_REQUIRED)?;
    let mounted = root.metadata().map_err(|_| ROOT_REQUIRED)?;
    if !ext4_root(Path::new("/proc/self/mountinfo"), mounted.dev()) {
        return Err(ROOT_REQUIRED.into());
    }

    let profile = process::capture(
        Command::new("/usr/libexec/senemos-uke/uke-install-profile").arg("check"),
        Duration::from_secs(5),
        256,
    );
    if !matches!(profile, Ok((status, output)) if status.success() && physical_uke_profile(&output)) {
        return Err("Verified physical Uke root required".into());
    }
    let number = mounted.dev();
    let path = format!("/dev/block/{}:{}", libc::major(number), libc::minor(number));
    let device = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| IDENTITY_REQUIRED)?;
    let capacity = block::capacity(&device, number).map_err(|_| IDENTITY_REQUIRED)?;
    let geometry = read_geometry(&device)?;

    const ROOT_CHANGED: &str = "Mounted root changed during capacity verification";
    let current = fs::metadata("/").map_err(|_| ROOT_CHANGED)?;
    if current.dev() != number || current.ino() != mounted.ino() {
        return Err(ROOT_CHANGED.into());
    }
    let filesystem = require_full_capacity(capacity, &geometry)?;
    Ok(format!(
        "EXT4 full capacity verified: filesystem={filesystem} partition={capacity} block_size={}",
        geometry.block_size
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn accepts_the_two_physical_fedora_root_profiles() {
        assert!(physical_uke_profile(b"userdata\n"));
        assert!(physical_uke_profile(b"linux\n"));
        assert!(!physical_uke_profile(b"linux\nuserdata\n"));
        assert!(!physical_uke_profile(b"linux"));
        assert!(!physical_uke_profile(b"android\n"));
    }

    #[test]
    fn validates_mount_type_and_device_identity() {
        let path = std::env::temp_dir().join(format!("ukectl-mountinfo-{}", std::process::id()));
        let mut contents = OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
        for filesystem in ["ext4", "ext3"] {
            contents.set_len(0).unwrap();
            contents.seek(SeekFrom::Start(0)).unwrap();
            writeln!(contents, "25 1 259:16 / / rw,relatime - {filesystem} /dev/fixture rw").unwrap();
            assert_eq!(ext4_root(&path, libc::makedev(259, 16)), filesystem == "ext4");
            assert!(!ext4_root(&path, libc::makedev(259, 17)));
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_real_ext4_superblocks_and_rejects_invalid_images() {
        const LENGTH: u64 = 16 << 20;
        let path = std::env::temp_dir().join(format!("ukectl-ext4-{}", std::process::id()));
        let image = OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
        image.set_len(LENGTH).unwrap();
        assert!(read_geometry(&image).is_err());
        for block_size in [1024, 4096] {
            let status = Command::new("mke2fs")
                .args(["-Fq", "-t", "ext4", "-b", &block_size.to_string()])
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success());
            let geometry = read_geometry(&image).unwrap();
            assert_eq!(geometry, Geometry { blocks: LENGTH / block_size, block_size });
            assert_eq!(require_full_capacity(LENGTH, &geometry), Ok(LENGTH));
            assert_eq!(require_full_capacity(LENGTH + block_size - 1, &geometry), Ok(LENGTH));
            for capacity in [0, LENGTH - 1, LENGTH + block_size, MAX_PARTITION_BYTES + 1] {
                assert!(require_full_capacity(capacity, &geometry).is_err());
            }
        }
        fs::remove_file(path).unwrap();
    }
}
