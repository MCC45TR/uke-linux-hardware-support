// SPDX-License-Identifier: MIT
// Read-only stock input and ODM fallback from the published Uke helper.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::{block, process};

use super::idle::sysfile;
use super::images::{self, factory_mcu};
use super::logical::{self, Extent};
use super::storage::{read_file, require, MAXIMUM};

pub(super) struct Source { pub(super) file: File, pub(super) size: u64, parent: PathBuf }

fn compatible(bytes: &[u8], expected: &[u8]) -> io::Result<bool> {
    for token in bytes.split_inclusive(|byte| *byte == 0) {
        let value = token.strip_suffix(&[0]).ok_or_else(|| io::Error::other("Unterminated board identity"))?;
        if value == expected { return Ok(true); }
    }
    Ok(false)
}

fn sys_block(device: libc::dev_t) -> io::Result<PathBuf> {
    Path::new("/sys/dev/block").join(format!("{}:{}", libc::major(device), libc::minor(device))).canonicalize()
}

fn source(label: &str) -> io::Result<Source> {
    let path = Path::new("/dev/disk/by-partlabel").join(label).canonicalize()?;
    require(path.parent() == Some(Path::new("/dev")), "Unexpected stock partition symlink target")?;
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let device = file.metadata()?.rdev();
    let size = block::capacity(&file, device).map_err(|_| io::Error::other("Stock source is not a readable block partition"))?;
    require(size != 0, "Stock source is not a readable block partition")?;
    let sys = sys_block(device)?;
    require(sys.join("partition").exists(), "Stock source is not a partition")?;
    let controller = Path::new("/sys/bus/platform/devices/1d84000.ufshc").canonicalize()?;
    require(sys.starts_with(&controller) && sys != controller
        && controller.join("driver").canonicalize()? == Path::new("/sys/bus/platform/drivers/ufshcd-qcom"),
        "Stock source is outside the exact Uke UFS controller")?;
    let parent = sys.parent().ok_or_else(|| io::Error::other("Stock source is not a partition"))?.to_path_buf();
    Ok(Source { file, size, parent })
}

pub(super) fn open() -> io::Result<(Source, Source)> {
    require(unsafe { libc::geteuid() } == 0, "Administrator authentication is required for read-only stock partition access")?;
    let board = sysfile(Path::new("/sys/firmware/devicetree/base/compatible"), 1024)?;
    require(compatible(&board, b"xiaomi,uke")? && compatible(&board, b"qcom,sm7675")?, "Exact Uke/SM7675 identity required")?;
    let modem = source("modem_a")?;
    Ok((modem, root_super()?))
}

fn root_super() -> io::Result<Source> {
    let super_partition = source("super")?;
    let root = fs::metadata("/").map_err(|_| io::Error::other("Cannot identify Fedora root filesystem"))?;
    require(sys_block(root.dev())?.parent() == Some(super_partition.parent.as_path()), "Stock sources are outside the Fedora root disk")?;
    Ok(super_partition)
}

const LOOP_CTL_GET_FREE: libc::c_ulong = 0x4c82;
const LOOP_GET_STATUS64: libc::c_ulong = 0x4c05;
const LOOP_CONFIGURE: libc::c_ulong = 0x4c0a;
const LOOP_FLAGS: u32 = 1 | 4; // LO_FLAGS_READ_ONLY | LO_FLAGS_AUTOCLEAR

#[repr(C)]
struct LoopInfo64 {
    device: u64,
    inode: u64,
    rdevice: u64,
    offset: u64,
    size_limit: u64,
    number: u32,
    encrypt_type: u32,
    encrypt_key_size: u32,
    flags: u32,
    file_name: [u8; 64],
    crypt_name: [u8; 64],
    encrypt_key: [u8; 32],
    init: [u64; 2],
}

#[repr(C)]
struct LoopConfig { fd: u32, block_size: u32, info: LoopInfo64, reserved: [u64; 8] }

fn capture(program: &str, arguments: &[&str], maximum: usize) -> io::Result<Vec<u8>> {
    let mut command = Command::new(program);
    command.env_clear().env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").args(arguments);
    let (status, output) = process::capture_stdout(&mut command, Duration::from_secs(15), maximum)?;
    require(status.success(), "Read-only helper failed")?;
    Ok(output)
}

fn readonly_loop(source: &File, extent: Extent) -> io::Result<(File, String)> {
    let control_path = c"/dev/loop-control";
    if unsafe { libc::access(control_path.as_ptr(), libc::F_OK) } != 0 {
        capture("/usr/sbin/modprobe", &["loop"], 4096)?;
    }
    let control = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open("/dev/loop-control")?;
    for _ in 0..8 {
        let index = unsafe { libc::ioctl(control.as_raw_fd(), LOOP_CTL_GET_FREE) };
        require((0..1_048_576).contains(&index), "Cannot allocate read-only loop device")?;
        let path = format!("/dev/loop{index}");
        let view = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(&path)?;
        let info = view.metadata()?;
        require(info.file_type().is_block_device() && info.rdev() == libc::makedev(7, index as u32), "Loop device identity differs")?;
        let mut request: LoopConfig = unsafe { std::mem::zeroed() };
        request.fd = source.as_raw_fd() as u32;
        request.info.offset = extent.offset;
        request.info.size_limit = extent.size;
        request.info.flags = LOOP_FLAGS;
        if unsafe { libc::ioctl(view.as_raw_fd(), LOOP_CONFIGURE, &request) } < 0 {
            require(io::Error::last_os_error().raw_os_error() == Some(libc::EBUSY), "Cannot configure read-only OEM view")?;
            continue;
        }
        let mut actual = std::mem::MaybeUninit::<LoopInfo64>::uninit();
        require(unsafe { libc::ioctl(view.as_raw_fd(), LOOP_GET_STATUS64, actual.as_mut_ptr()) } == 0,
            "OEM view is not the requested read-only autoclear loop")?;
        let actual = unsafe { actual.assume_init() };
        require(actual.offset == extent.offset && actual.size_limit == extent.size && actual.flags & LOOP_FLAGS == LOOP_FLAGS,
            "OEM view is not the requested read-only autoclear loop")?;
        return Ok((view, path));
    }
    Err(io::Error::other("Read-only loop allocation stayed busy"))
}

pub(super) fn mcu(source: &Source) -> io::Result<Vec<u8>> {
    if let Some(bytes) = factory_mcu(Path::new("/usr/lib/firmware/qcom/uke/nanosic/MCU_Upgrade.bin"))? {
        return Ok(bytes);
    }
    from_super(&source.file, source.size, "cat /firmware/MCU_Upgrade.bin", 1024 * 1024, images::admitted_mcu)?
        .ok_or_else(|| io::Error::other("No hash-admitted Uke MCU image found in stock ODM/vendor"))
}

pub(super) fn from_super(
    source: &File, size: u64, operation: &str, maximum: usize,
    admit: impl Fn(&[u8]) -> io::Result<bool>,
) -> io::Result<Option<Vec<u8>>> {
    read_file(Path::new("/usr/bin/debugfs"), MAXIMUM)?;
    let partitions = logical::partitions(source, size)?;
    for label in ["odm_a", "vendor_a"] {
        let Some(&extent) = partitions.get(label) else { continue; };
        let bytes = read_extent(source, extent, operation, maximum)?;
        if admit(&bytes)? { return Ok(Some(bytes)); }
    }
    Ok(None)
}

fn read_extent(source: &File, extent: Extent, operation: &str, maximum: usize) -> io::Result<Vec<u8>> {
    let (_view, device) = readonly_loop(source, extent)?;
    capture("/usr/bin/debugfs", &["-R", operation, &device], maximum)
}

pub(crate) fn read_fitted_odm(operation: &str, maximum: usize) -> io::Result<Vec<u8>> {
    require(unsafe { libc::geteuid() } == 0, "Administrator authentication is required for stock ODM access")?;
    let source = root_super()?;
    let partitions = logical::partitions(&source.file, source.size)?;
    let extent = *partitions.get("odm_a").ok_or_else(|| io::Error::other("Stock ODM extent is absent"))?;
    read_file(Path::new("/usr/bin/debugfs"), MAXIMUM)?;
    read_extent(&source.file, extent, operation, maximum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_layout_and_board_tokens_match_the_linux_contract() {
        assert_eq!(std::mem::size_of::<LoopInfo64>(), 232);
        assert_eq!(std::mem::size_of::<LoopConfig>(), 304);
        assert_eq!(std::mem::offset_of!(LoopInfo64, offset), 24);
        assert_eq!(std::mem::offset_of!(LoopInfo64, size_limit), 32);
        assert_eq!(std::mem::offset_of!(LoopInfo64, flags), 52);
        assert!(compatible(b"qcom,sm7675\0xiaomi,uke\0", b"xiaomi,uke").unwrap());
        assert!(!compatible(b"xiaomi,ukec\0", b"xiaomi,uke").unwrap());
        assert!(compatible(b"xiaomi,uke", b"xiaomi,uke").is_err());
    }
}
