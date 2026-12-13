// SPDX-License-Identifier: MIT

use crate::{block, boot, install_profile, output, process, state};
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, CString};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::time::Duration;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
const SWAP_FILE_TYPE: &str = "system_u:object_r:swapfile_t:s0";
const EXT4: libc::c_long = 0xef53;
const XFS: libc::c_long = 0x5846_5342;
const F2FS: libc::c_long = 0xf2f5_2010;
const F2FS_SET_PIN_FILE: libc::c_ulong = 0x4004_f50d;
const PREFERRED_SWAP_PRIORITY: c_int = 0x8000 | 10;
const SWAP_ADMITTED: &str = "/run/uke-control-swap/admitted";
const LOGICAL_SWAP: &str = "/dev/mapper/linux_swap";
const LOGICAL_HELPER: &str = "/usr/libexec/uke-control/super-swap/prepare.sh";

#[link(name = "selinux")]
extern "C" {
    fn is_selinux_enabled() -> c_int;
    fn fsetfilecon(fd: c_int, context: *const c_char) -> c_int;
    fn setfilecon(path: *const c_char, context: *const c_char) -> c_int;
}

struct ActiveSwap {
    path: PathBuf,
    size: u64,
    used: u64,
}

fn read_text(path: &Path, limit: u64, error: &str) -> Result<String, String> {
    let bytes = state::read_bounded(path, limit).map_err(|_| error)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn size_mib(policy: &str, memory: u64) -> Result<u64, String> {
    let size = match policy {
        "half" => memory / (2 * MIB),
        "full" => memory / MIB,
        value => state::decimal(value)?,
    };
    if !(64..=65536).contains(&size) {
        return Err("Swap size must be 64..65536 MiB".into());
    }
    Ok(size)
}

fn memory(key: &str) -> Result<u64, String> {
    const UNKNOWN: &str = "Memory information unavailable";
    let meminfo = read_text(Path::new("/proc/meminfo"), MIB, UNKNOWN)?;
    for line in meminfo.lines() {
        let mut fields = line.split_ascii_whitespace();
        if fields.next() == Some(key) {
            let amount = state::decimal(fields.next().ok_or(UNKNOWN)?)?;
            if fields.next() != Some("kB") {
                return Err(UNKNOWN.into());
            }
            return amount.checked_mul(1024).ok_or_else(|| UNKNOWN.into());
        }
    }
    Err(UNKNOWN.into())
}

fn active() -> Result<Vec<ActiveSwap>, String> {
    const INVALID: &str = "Malformed active swap inventory";
    let swaps = read_text(Path::new("/proc/swaps"), MIB, INVALID)?;
    swaps
        .lines()
        .skip(1)
        .map(|line| {
            let mut row = line.split_ascii_whitespace();
            let path = PathBuf::from(row.next().ok_or(INVALID)?);
            row.next().ok_or(INVALID)?; // Kernel swap type.
            let size = row.next().and_then(|size| size.parse::<u64>().ok()).ok_or(INVALID)?;
            let used = row.next().and_then(|size| size.parse::<u64>().ok()).ok_or(INVALID)?;
            row.next().and_then(|priority| priority.parse::<i32>().ok()).ok_or(INVALID)?;
            Ok(ActiveSwap {
                path,
                size: size.checked_mul(1024).ok_or(INVALID)?,
                used: used.checked_mul(1024).ok_or(INVALID)?,
            })
        })
        .collect()
}

fn execute(command: &mut Command, seconds: u64) -> Result<(ExitStatus, Vec<u8>), String> {
    process::capture(command, Duration::from_secs(seconds), 16 << 20)
        .map_err(|error| format!("Cannot execute {}: {error}", command.get_program().to_string_lossy()))
}

fn trusted_logical_helper() -> bool {
    matches!(fs::symlink_metadata(LOGICAL_HELPER), Ok(attrs) if attrs.is_file() && attrs.uid() == 0 && attrs.mode() & 0o022 == 0)
}

fn logical_swap_helper(operation: &str, path: Option<&Path>) -> Result<(), String> {
    if !trusted_logical_helper() {
        return Err("Install the reviewed logical swap integration from uke-control".into());
    }
    let mut command = Command::new(LOGICAL_HELPER);
    command.arg(operation);
    if let Some(path) = path {
        command.arg(path);
    }
    let (status, output) = execute(&mut command, 20)?;
    if !status.success() {
        return Err(format!("Logical swap admission failed; no swap file will be allocated: {}", String::from_utf8_lossy(&output)));
    }
    Ok(())
}

fn candidates() -> Result<BTreeSet<PathBuf>, String> {
    let mut devices = BTreeSet::new();
    let (status, output) = execute(
        Command::new("/usr/bin/lsblk").args(["--raw", "--noheadings", "--output", "PATH,PARTLABEL"]),
        20,
    )?;
    if !status.success() {
        return Err("Cannot enumerate partition labels".into());
    }
    for line in String::from_utf8_lossy(&output).lines().filter(|line| !line.is_empty()) {
        let mut fields = line.split_ascii_whitespace();
        let path = fields.next().filter(|path| path.starts_with("/dev/")).ok_or("Unexpected partition path")?;
        let label = fields.next();
        if fields.next().is_some() {
            return Err("Malformed partition-label metadata".into());
        }
        if label == Some("linux_swap") {
            devices.insert(fs::canonicalize(path).map_err(|error| error.to_string())?);
        }
    }
    let (status, output) = execute(Command::new("/usr/bin/blkid").args(["-t", "LABEL=linux_swap", "-o", "device"]), 20)?;
    if !matches!(status.code(), Some(0 | 2)) {
        return Err("Cannot enumerate linux_swap candidates".into());
    }
    for path in String::from_utf8_lossy(&output).lines() {
        if !path.starts_with("/dev/") {
            return Err("Unexpected swap candidate".into());
        }
        devices.insert(fs::canonicalize(path).map_err(|error| error.to_string())?);
    }
    if devices.len() > 1 {
        return Err("Multiple linux_swap candidates; select a unique partition before applying swap".into());
    }
    Ok(devices)
}

fn swap_signature(path: &Path, failure: &str) -> Result<(), String> {
    let (status, output) = execute(
        Command::new("/usr/bin/blkid").args(["-p", "-s", "TYPE", "-o", "value"]).arg(path),
        20,
    )?;
    if !status.success() || output != b"swap\n" {
        return Err(failure.into());
    }
    Ok(())
}

fn sysfs_block(path: &Path) -> Result<PathBuf, String> {
    let name = path.file_name().ok_or("Unexpected block-device path")?;
    Ok(Path::new("/sys/class/block").join(name))
}

fn partition() -> Result<Option<PathBuf>, String> {
    let Some(path) = candidates()?.into_iter().next() else {
        return Ok(None);
    };
    if !matches!(fs::metadata(&path), Ok(attrs) if attrs.file_type().is_block_device()) {
        return Err("linux_swap is not a block partition".into());
    }
    if !sysfs_block(&path)?.join("partition").try_exists().map_err(|error| error.to_string())? {
        logical_swap_helper("--verify", Some(&path))?;
    }
    swap_signature(&path, "linux_swap exists without a valid Linux swap signature; no partition will be formatted")?;
    Ok(Some(path))
}

fn physical_swap_partition(disk: &Path) -> Result<Option<PathBuf>, String> {
    let mut selected = None;
    for entry in fs::read_dir(disk).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if !entry.file_type().map_err(|error| error.to_string())?.is_dir()
            || !path.join("partition").try_exists().map_err(|error| error.to_string())?
        {
            continue;
        }
        let uevent = read_text(&path.join("uevent"), 8193, "Cannot read the Uke partition name")?;
        if uevent.len() > 8192 {
            return Err("Oversized Uke partition identity".into());
        }
        let mut names = uevent.lines().filter_map(|line| line.strip_prefix("PARTNAME="));
        let name = names.next();
        if names.next().is_some() {
            return Err("Duplicate Uke partition name field".into());
        }
        if name == Some("linux_swap") && selected.replace(path).is_some() {
            return Err("Multiple linux_swap partitions on the Fedora UFS disk".into());
        }
    }
    Ok(selected)
}

fn physical_swap(root_device: (u32, u32)) -> Result<Option<PathBuf>, String> {
    let (major, minor) = root_device;
    let root = fs::canonicalize(format!("/sys/dev/block/{major}:{minor}")).map_err(|error| error.to_string())?;
    let disk = root.parent().ok_or("Cannot identify the Fedora UFS disk")?;
    let Some(partition) = physical_swap_partition(disk)? else {
        return Ok(None);
    };
    let device = Path::new("/dev").join(partition.file_name().ok_or("Invalid swap partition name")?);
    let attrs = fs::symlink_metadata(&device).map_err(|error| error.to_string())?;
    let number = attrs.rdev();
    let observed = format!("/sys/dev/block/{}:{}", libc::major(number), libc::minor(number));
    if !attrs.file_type().is_block_device() || fs::canonicalize(observed).ok().as_ref() != Some(&partition) {
        return Err("Swap device does not match the Uke GPT partition".into());
    }
    swap_signature(&device, "linux_swap exists without a valid Linux swap signature; no partition will be formatted")?;
    Ok(Some(device))
}

fn prepared_partition() -> Result<Option<PathBuf>, String> {
    let (root, profile) = install_profile::inspect_root()?;
    if profile == install_profile::Profile::Linux {
        return physical_swap(root.device);
    }
    if let Ok(mapper) = fs::canonicalize(LOGICAL_SWAP) {
        if mapper.parent() == Some(Path::new("/dev")) && sysfs_block(&mapper)?.join("dm").is_dir() {
            let target = partition()?;
            if target.as_ref() != Some(&mapper) {
                return Err("The logical swap candidate changed during admission".into());
            }
            return Ok(target);
        }
    }
    logical_swap_helper("--prepare", None)?;
    partition()
}

fn owns_swap_file(path: &Path, directory: &Path) -> bool {
    if path.parent() != Some(directory) {
        return false;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("swap-"))
        .is_some_and(|digits| matches!(state::decimal(digits), Ok(64..=65536)))
}

pub fn self_test() -> Result<(), String> {
    let memory = 8 * GIB;
    if size_mib("half", memory) != Ok(4096) || size_mib("full", memory) != Ok(8192) || size_mib("512", memory) != Ok(512) {
        return Err("Swap sizing regression".into());
    }
    for policy in ["0", "63", "65537", "-1", "+512", "1G", "512\n", "18446744073709551616"] {
        if size_mib(policy, memory).is_ok() {
            return Err("Unsafe swap argument accepted".into());
        }
    }
    let directory = Path::new("/var/lib/uke-control/swap");
    if !owns_swap_file(&directory.join("swap-512"), directory)
        || owns_swap_file(&directory.join("../swap-512"), directory)
        || owns_swap_file(&directory.join("swap-512.allocating"), directory)
        || owns_swap_file(Path::new("/swapfile"), directory)
    {
        return Err("Swap ownership boundary regression".into());
    }
    let literal = "$HOME;\x60id\x60";
    let (code, output) = process::report(Command::new("/usr/bin/printf").args(["%s", literal]), Duration::from_secs(2), 4096);
    if code != 0 || output != literal.as_bytes() {
        return Err("Command arguments interpreted as shell code".into());
    }
    let (code, _) = process::report(Command::new("/usr/bin/sleep").arg("2"), Duration::from_secs(1), 4096);
    if code != 124 {
        return Err("Command timeout failed".into());
    }
    Ok(())
}

fn c_path(path: &Path) -> Result<CString, String> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| "Invalid swap path".into())
}

fn check_allocation_space(directory: &Path, size: u64) -> Result<bool, String> {
    let path = c_path(directory)?;
    let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
    let mut space = MaybeUninit::<libc::statvfs>::uninit();
    // The structures are used only after successful libc calls initialize them.
    let fs_type = if unsafe { libc::statfs(path.as_ptr(), filesystem.as_mut_ptr()) } == 0 {
        unsafe { filesystem.assume_init().f_type }
    } else {
        0
    };
    if !matches!(fs_type, EXT4 | XFS | F2FS) {
        return Err("Automatic swap-file creation supports ext4, XFS and F2FS only".into());
    }
    if unsafe { libc::statvfs(path.as_ptr(), space.as_mut_ptr()) } != 0 {
        return Err("Cannot measure free storage".into());
    }
    let space = unsafe { space.assume_init() };
    let free = space.f_bavail.saturating_mul(space.f_frsize);
    let reserve = (2 * GIB).max(space.f_blocks.saturating_mul(space.f_frsize) / 10);
    if free <= size.saturating_add(reserve) {
        return Err("Insufficient free storage after reserve; existing swap remains active".into());
    }
    Ok(fs_type == F2FS)
}

fn initialize_file(file: &mut File, size: u64, f2fs: bool, temporary: &Path) -> Result<(), String> {
    if f2fs {
        let pin = 1u32;
        // The F2FS ioctl reads one u32, followed by allocation on this new file.
        if unsafe { libc::ioctl(file.as_raw_fd(), F2FS_SET_PIN_FILE, &pin) } < 0 {
            return Err("Cannot pin the new F2FS swap file".into());
        }
        if unsafe { libc::fallocate(file.as_raw_fd(), 0, 0, size as libc::off_t) } != 0 {
            return Err("Cannot preallocate the pinned F2FS swap file".into());
        }
    }
    let zeros = vec![0; MIB as usize];
    for _ in 0..size / MIB {
        file.write_all(&zeros).map_err(|_| "Swap allocation failed")?;
    }
    file.sync_all().map_err(|_| "Swap allocation sync failed")?;
    let (status, output) = execute(Command::new("/usr/bin/mkswap").arg("--quiet").arg(temporary), 30)?;
    if !status.success() {
        return Err(format!("Command failed: /usr/bin/mkswap\n{}", String::from_utf8_lossy(&output)));
    }
    let label = CString::new(SWAP_FILE_TYPE).unwrap();
    // SELinux receives a valid label and the still-open private allocation.
    if unsafe { is_selinux_enabled() > 0 && fsetfilecon(file.as_raw_fd(), label.as_ptr()) != 0 } {
        return Err("Cannot label swap file for SELinux".into());
    }
    Ok(())
}

fn prepare_file(directory: &Path, size: u64) -> Result<PathBuf, String> {
    state::private_directory(directory)?;
    let name = format!("swap-{}", size / MIB);
    let path = directory.join(&name);
    if !path.try_exists().map_err(|error| error.to_string())? {
        let f2fs = check_allocation_space(directory, size)?;
        let temporary = directory.join(format!("{name}.allocating"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temporary)
            .map_err(|_| "Interrupted allocation exists; inspect and remove only its inactive .allocating file")?;
        let commit = initialize_file(&mut file, size, f2fs, &temporary).and_then(|()| {
            fs::rename(&temporary, &path).map_err(|_| "Cannot commit allocated swap".into())
        });
        if let Err(error) = commit {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
    }
    if !matches!(fs::symlink_metadata(&path), Ok(attrs) if attrs.is_file() && attrs.uid() == 0 && attrs.nlink() == 1 && attrs.mode() & 0o077 == 0 && attrs.len() == size) {
        return Err("Untrusted or incorrectly sized managed swap file".into());
    }
    let file_path = c_path(&path)?;
    let label = CString::new(SWAP_FILE_TYPE).unwrap();
    // The path identifies the verified managed file in the locked private directory.
    if unsafe { is_selinux_enabled() > 0 && setfilecon(file_path.as_ptr(), label.as_ptr()) != 0 } {
        return Err("Cannot restore swap SELinux label".into());
    }
    swap_signature(&path, "Managed swap signature invalid; no existing file will be reformatted")?;
    Ok(path)
}

fn replace_swap(directory: &Path, selected: &str) -> Result<(), String> {
    boot::require_board()?;
    let before = active()?;
    let partition = prepared_partition()?;
    let size = size_mib(selected, memory("MemTotal:")?)? * MIB;
    let target = match partition {
        Some(path) => path,
        None => prepare_file(directory, size)?,
    };
    if !before.iter().any(|swap| swap.path == target) {
        let path = c_path(&target)?;
        // Only admitted partitions and verified managed files reach swapon.
        if unsafe { libc::swapon(path.as_ptr(), PREFERRED_SWAP_PRIORITY) } != 0 {
            return Err(format!("Cannot activate selected swap: {}", io::Error::last_os_error()));
        }
    }
    for old in before.iter().filter(|swap| swap.path != target && owns_swap_file(&swap.path, directory)) {
        if memory("MemAvailable:")? < old.used.saturating_add(256 * MIB) {
            eprintln!("Old managed swap retained: memory pressure prevents safe retirement");
            continue;
        }
        let path = c_path(&old.path)?;
        // The former active swap is manager-owned and can be retired now.
        if unsafe { libc::swapoff(path.as_ptr()) } != 0 {
            eprintln!("Old managed swap retained: {}", io::Error::last_os_error());
        }
    }
    let live = active()?;
    if directory.try_exists().map_err(|error| error.to_string())? {
        for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path == target || !owns_swap_file(&path, directory) || live.iter().any(|swap| swap.path == path) {
                continue;
            }
            if matches!(fs::symlink_metadata(&path), Ok(attrs) if attrs.is_file() && attrs.uid() == 0 && attrs.nlink() == 1) {
                fs::remove_file(&path).map_err(|error| error.to_string())?;
            }
        }
    }
    Ok(())
}

fn admission(selected: &str) -> Result<String, String> {
    const UNKNOWN: &str = "Cannot identify this boot's block inventory";
    let boot = read_text(Path::new("/proc/sys/kernel/random/boot_id"), 128, UNKNOWN)?;
    let partitions = read_text(Path::new("/proc/partitions"), 32768, UNKNOWN)?;
    if boot.len() != 37 || !boot.ends_with('\n') || partitions.len() >= 32768 || !partitions.contains("major minor") {
        return Err(UNKNOWN.into());
    }
    Ok(format!("uke-swap-ready-v1\n{boot}{selected}\n{partitions}"))
}

fn owned_mapper_change(before: &str, after: &str, major: u32, minor: u32, name: &str) -> bool {
    if !name.strip_prefix("dm-").is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())) {
        return false;
    }
    let mut unchanged = String::new();
    let mut found = false;
    for line in after.lines() {
        let mut fields = line.split_ascii_whitespace();
        let row = (
            fields.next().and_then(|field| field.parse::<u64>().ok()),
            fields.next().and_then(|field| field.parse::<u64>().ok()),
            fields.next().and_then(|field| field.parse::<u64>().ok()),
            fields.next(),
            fields.next(),
        );
        if matches!(row, (Some(a), Some(b), Some(_), Some(node), None) if a == u64::from(major) && b == u64::from(minor) && node == name) {
            if found {
                return false;
            }
            found = true;
        } else {
            unchanged.push_str(line);
            unchanged.push('\n');
        }
    }
    found && unchanged == before
}

fn save_admission(path: &Path, selected: &str, before: &str) -> Result<(), String> {
    let after = admission(selected)?;
    if before != after {
        let Ok(device) = fs::canonicalize(LOGICAL_SWAP) else {
            return Ok(());
        };
        let attrs = fs::metadata(&device).map_err(|error| error.to_string())?;
        let name = device.file_name().and_then(|value| value.to_str()).unwrap_or("");
        let number = attrs.rdev();
        if !attrs.file_type().is_block_device()
            || !owned_mapper_change(before, &after, libc::major(number), libc::minor(number), name)
        {
            return Ok(());
        }
    }
    state::private_directory(path.parent().unwrap())?;
    state::atomic_write(path, after.as_bytes())
}

fn policy(directory: &Path) -> Result<String, String> {
    let policy = directory.join("swap-policy");
    if !policy.try_exists().map_err(|error| error.to_string())? {
        return Ok("half".into());
    }
    let mut value = read_text(&policy, 64, "Cannot read swap policy")?;
    if value.ends_with('\n') {
        value.pop();
    }
    size_mib(&value, memory("MemTotal:")?)?;
    Ok(value)
}

fn invalidate_admission() -> Result<(), String> {
    if let Err(error) = fs::remove_file(SWAP_ADMITTED) {
        if error.kind() != io::ErrorKind::NotFound {
            return Err("Cannot invalidate swap startup admission".into());
        }
    }
    Ok(())
}

fn apply_locked(directory: &Path, selected: &str) -> Result<(), String> {
    invalidate_admission()?;
    let before = admission(selected).ok();
    replace_swap(&directory.join("swap"), selected)?;
    if let Some(before) = before {
        if let Err(error) = save_admission(Path::new(SWAP_ADMITTED), selected, &before) {
            eprintln!("Swap startup reuse unavailable: {error}");
        }
    }
    Ok(())
}

pub fn apply() -> Result<(), String> {
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, true)?;
    apply_locked(directory, &policy(directory)?)
}

fn reusable_geometry(uuid: &str, page: u64, capacity: u64, active_bytes: u64) -> bool {
    if page != 4096 || capacity <= page || capacity % page != 0 || active_bytes != capacity - page {
        return false;
    }
    let Some((major, minor)) = uuid.strip_prefix("UKE-SWAP-v1-").and_then(|suffix| suffix.split_once('-')) else {
        return false;
    };
    uuid.len() <= 96 && [major, minor].iter().all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn logical_ready(directory: &Path, selected: &str) -> Result<bool, String> {
    let receipt = Path::new(SWAP_ADMITTED);
    let parent = fs::symlink_metadata(receipt.parent().unwrap()).map_err(|error| error.to_string())?;
    if !parent.is_dir() || parent.uid() != 0 || parent.mode() & 0o777 != 0o700 || !trusted_logical_helper() {
        return Ok(false);
    }
    let file = state::open_private(receipt, 0o777).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if !(1..32768).contains(&size) {
        return Ok(false);
    }
    let mut cached = Vec::new();
    file.take(32768).read_to_end(&mut cached).map_err(|error| error.to_string())?;
    if cached != admission(selected)?.as_bytes() {
        return Ok(false);
    }

    let target = fs::canonicalize(LOGICAL_SWAP).map_err(|error| error.to_string())?;
    let attrs = fs::metadata(&target).map_err(|error| error.to_string())?;
    if !attrs.file_type().is_block_device() {
        return Ok(false);
    }
    let number = attrs.rdev();
    let device = format!("{}:{}", libc::major(number), libc::minor(number));
    let sysfs = Path::new("/sys/dev/block").join(&device).join("dm/uuid");
    let uuid = read_text(&sysfs, 128, "Cannot identify logical swap mapper")?;
    let uuid = uuid.strip_suffix('\n').unwrap_or(&uuid);
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&target).map_err(|_| "Cannot verify active swap capacity")?;
    let capacity = block::capacity(&file, number).map_err(|_| "Cannot verify active swap capacity")?;
    // sysconf returns the current process page size without dereferencing pointers.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    let active = active()?;
    let active_bytes = active.iter().find(|entry| entry.path == target).map_or(0, |entry| entry.size);
    if active.iter().any(|entry| owns_swap_file(&entry.path, directory))
        || !reusable_geometry(uuid, page, capacity, active_bytes)
    {
        return Ok(false);
    }

    let (status, info) = process::capture(
        Command::new("/usr/sbin/dmsetup").args([
            "info", "-c", "--noheadings", "--separator", ":", "-o", "uuid,major,minor,events", "linux_swap",
        ]),
        Duration::from_secs(5),
        512,
    ).map_err(|error| error.to_string())?;
    if !status.success() || info != format!("{uuid}:{device}:0\n").as_bytes() {
        return Ok(false);
    }

    for (field, expected) in [("TYPE", b"swap\n".as_slice()), ("LABEL", b"linux_swap\n".as_slice())] {
        let (status, value) = process::capture(
            Command::new("/usr/bin/blkid").args(["-p", "-s", field, "-o", "value"]).arg(&target),
            Duration::from_secs(5),
            128,
        ).map_err(|error| error.to_string())?;
        if !status.success() || value != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn ready() -> Result<(), String> {
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, true)?;
    boot::require_board()?;
    let selected = policy(directory)?;
    if matches!(install_profile::inspect_root(), Ok((_, install_profile::Profile::Userdata)))
        && logical_ready(&directory.join("swap"), &selected).unwrap_or(false)
    {
        return Ok(());
    }
    apply_locked(directory, &selected)
}

pub fn set(selected: &str) -> Result<(), String> {
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    size_mib(selected, memory("MemTotal:")?)?;
    invalidate_admission()?;
    replace_swap(&directory.join("swap"), selected)?;
    state::atomic_write(&directory.join("swap-policy"), format!("{selected}\n").as_bytes())
}

fn render_status(selected: &str, swaps: &[ActiveSwap], json: bool) -> String {
    if json {
        let mut result = String::from("{\"schema\":\"org.uke.control.swap.v1\",\"policy\":");
        output::quote(&mut result, selected);
        result.push_str(",\"active\":[");
        for (index, swap) in swaps.iter().enumerate() {
            if index != 0 {
                result.push(',');
            }
            result.push_str("{\"path\":");
            output::quote(&mut result, &swap.path.to_string_lossy());
            write!(result, ",\"size_bytes\":{},\"used_bytes\":{}}}", swap.size, swap.used).unwrap();
        }
        result.push_str("]}\n");
        return result;
    }

    let mut result = format!("Policy: {}\nActive:\n", output::human_error(selected));
    if swaps.is_empty() {
        result.push_str("  None\n");
    }
    for (index, swap) in swaps.iter().enumerate() {
        writeln!(
            result,
            "  Item {}:\n    Path: {}\n    Size (bytes): {}\n    Used (bytes): {}",
            index + 1,
            output::human_error(&swap.path.to_string_lossy()),
            swap.size,
            swap.used,
        ).unwrap();
    }
    result
}

pub fn status(json: bool) -> Result<String, String> {
    // A saved policy is root-private; ordinary users can inspect active swap.
    let selected = if unsafe { libc::geteuid() } == 0 {
        policy(Path::new(state::DIRECTORY))?
    } else {
        "root-private (sudo to inspect)".into()
    };
    Ok(render_status(&selected, &active()?, json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_swap_size_and_manager_path_boundaries() {
        assert_eq!(size_mib("half", 16 * GIB), Ok(8192));
        assert_eq!(size_mib("full", 16 * GIB), Ok(16384));
        assert_eq!(size_mib("64", 16 * GIB), Ok(64));
        for policy in ["63", "65537", "+64", "64\n", "none"] {
            assert!(size_mib(policy, 16 * GIB).is_err());
        }
        let directory = Path::new("/var/lib/uke-control/swap");
        assert!(owns_swap_file(&directory.join("swap-65536"), directory));
        for name in ["swap-63", "swap-65537", "swap-64.allocating", "swap", "other/swap-64"] {
            assert!(!owns_swap_file(&directory.join(name), directory));
        }
    }

    #[test]
    fn only_the_admitted_mapper_can_change_the_block_inventory() {
        let before = "uke-swap-ready-v1\nboot-id\nhalf\n 8 32 99999 sdc\n";
        let mapper = " 253 2 4096 dm-2\n";
        let after = format!("{before}{mapper}");
        assert!(owned_mapper_change(before, &after, 253, 2, "dm-2"));
        assert!(!owned_mapper_change(before, &after, 253, 3, "dm-2"));
        assert!(!owned_mapper_change(before, &after, 253, 2, "other-2"));
        assert!(!owned_mapper_change(before, &format!("{after}{mapper}"), 253, 2, "dm-2"));
        assert!(!owned_mapper_change(before, &format!("{after} 8 48 99999 sdd\n"), 253, 2, "dm-2"));
    }

    #[test]
    fn preserves_swap_status_formats() {
        let swap = ActiveSwap { path: "/dev/dm-2".into(), size: 8192, used: 4096 };
        assert_eq!(
            render_status("half", &[swap], true),
            "{\"schema\":\"org.uke.control.swap.v1\",\"policy\":\"half\",\"active\":[{\"path\":\"/dev/dm-2\",\"size_bytes\":8192,\"used_bytes\":4096}]}\n",
        );
        assert_eq!(render_status("half", &[], false), "Policy: half\nActive:\n  None\n");
    }

    #[test]
    fn separate_fedora_root_uses_only_an_unambiguous_swap_partition_on_its_disk() {
        let fixture = crate::install_profile::stored::tests::Scratch::new();
        let fedora = fixture.0.join("fedora-disk");
        let other = fixture.0.join("other-disk");
        fs::create_dir(&fedora).unwrap();
        fs::create_dir(&other).unwrap();
        let add_partition = |disk: &Path, node: &str, label: &str| {
            let partition = disk.join(node);
            fs::create_dir(&partition).unwrap();
            fs::write(partition.join("partition"), "1\n").unwrap();
            fs::write(partition.join("uevent"), format!("PARTNAME={label}\n")).unwrap();
            partition
        };
        add_partition(&fedora, "sda5", "super");
        add_partition(&other, "sdb1", "linux_swap");
        assert_eq!(physical_swap_partition(&fedora), Ok(None));
        let swap = add_partition(&fedora, "sda8", "linux_swap");
        assert_eq!(physical_swap_partition(&fedora), Ok(Some(swap)));
        add_partition(&fedora, "sda9", "linux_swap");
        assert!(physical_swap_partition(&fedora).is_err());
    }

    #[test]
    fn logical_swap_reuse_requires_the_exact_geometry_and_uuid() {
        assert!(reusable_geometry("UKE-SWAP-v1-8-32", 4096, 16384, 12288));
        assert!(!reusable_geometry("UKE-SWAP-v1-8-32", 65536, 16384, 12288));
        assert!(!reusable_geometry("UKE-SWAP-v1-8-32", 4096, 16385, 12288));
        assert!(!reusable_geometry("UKE-SWAP-v1-8-32", 4096, 16384, 16384));
        for uuid in ["UKE-SWAP-v1-8-", "UKE-SWAP-v1--32", "UKE-SWAP-v1-8-32-0", "foreign-8-32"] {
            assert!(!reusable_geometry(uuid, 4096, 16384, 12288));
        }
    }
}
