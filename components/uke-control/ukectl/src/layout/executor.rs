// SPDX-License-Identifier: MIT

use super::{devices::{Node, View}, filesystem, native_tool, storage};
use crate::{block, state};
use serde_json::Value;
use std::ffi::{CString, OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::{ffi::OsStrExt, fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt}};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

const LOG_BOUND: usize = 1 << 20;

pub(super) fn utility(program: &str, args: &[&OsStr], inherit: Option<i32>) -> Result<Vec<u8>, String> {
    let executable = native_tool(program).ok_or_else(|| format!("Required native tool is unavailable: {program}"))?;
    let mut fds = [-1; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 { return Err("Cannot open tool output pipe".into()); }
    let mut reader = unsafe { File::from_raw_fd(fds[0]) };
    let writer = unsafe { File::from_raw_fd(fds[1]) };
    let stderr = writer.try_clone().map_err(|_| "Cannot retain tool output pipe")?;
    let mut child = Command::new(executable);
    child.env_clear().env("PATH", "/usr/sbin:/usr/bin").env("HOME", "/").env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null()).stdout(Stdio::from(writer)).stderr(Stdio::from(stderr)).args(args);
    unsafe {
        child.pre_exec(move || {
            if inherit.is_some_and(|fd| libc::fcntl(fd, libc::F_SETFD, 0) < 0)
                || libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut running = child.spawn().map_err(|error| format!("Cannot launch {program}: {error}"))?;
    drop(child);
    let mut output = Vec::new();
    // Drain the pipe even if the diagnostic buffer fills. A write utility may
    // need to complete after our output limit or a slow previous operation.
    let drain = loop {
        let mut buffer = [0u8; 8192];
        match reader.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(count) => output.extend_from_slice(&buffer[..count.min(LOG_BOUND.saturating_sub(output.len()))]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break Err(error),
        }
    };
    drop(reader);
    let status = running.wait().map_err(|error| format!("Cannot wait for {program}: {error}"))?;
    drain.map_err(|error| format!("Cannot read {program} output: {error}"))?;
    if !status.success() {
        return Err(format!("Native tool failed ({status}): {program}\n{}", String::from_utf8_lossy(&output)));
    }
    Ok(output)
}

fn checked(program: &str, args: &[&str], path: &Path) -> Result<(), String> {
    let args = args.iter().map(OsStr::new).chain([path.as_os_str()]).collect::<Vec<_>>();
    utility(program, &args, None).map(|_| ())
}

fn checker(kind: &str) -> Result<Option<(&'static str, &'static [&'static str])>, String> {
    match kind {
        "ext4" => Ok(Some(("e2fsck", &["-f", "-n"]))),
        "f2fs" => Ok(Some(("fsck.f2fs", &["-f", "--dry-run"]))),
        "btrfs" => Ok(Some(("btrfs", &["check", "--readonly"]))),
        "xfs" => Ok(Some(("xfs_repair", &["-n"]))),
        "fat32" => Ok(Some(("fsck.fat", &["-n"]))),
        "ntfs" => Ok(Some(("ntfsfix", &["-n"]))),
        "exfat" => Ok(Some(("fsck.exfat", &["-n"]))),
        "linux-swap" => Ok(None),
        _ => Err("No independent filesystem checker".into()),
    }
}

pub(super) fn check(kind: &str, path: &Path) -> Result<(), String> {
    if let Some((program, args)) = checker(kind)? { checked(program, args, path)?; }
    Ok(())
}

fn formatter<'a>(kind: &str, role: &str, label: &'a str) -> Result<(&'static str, Vec<&'a str>, &'static str), String> {
    if label.is_empty() || label.len() > 36 || label.starts_with('-') || !label.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte)) {
        return Err("Invalid GPT label for native formatter".into());
    }
    let bounded = |count| &label[..label.len().min(count)];
    Ok(match kind {
        "ext4" => ("mkfs.ext4", vec!["-F", "-E", "nodiscard", "-L", label], "ext4"),
        "f2fs" => ("mkfs.f2fs", vec!["-f", "-t", "0", "-l", if role == "userdata" { "UKE_LINUX" } else { label }], "f2fs"),
        "btrfs" => ("mkfs.btrfs", vec!["-f", "-K", "-L", label], "btrfs"),
        "xfs" => ("mkfs.xfs", vec!["-f", "-K", "-L", bounded(12)], "xfs"),
        "fat32" => ("mkfs.vfat", vec!["-F", "32", "-n", bounded(11)], "vfat"),
        "ntfs" => ("mkntfs", vec!["-F", "-Q", "-L", label], "ntfs"),
        "exfat" => ("mkfs.exfat", vec!["-K", "-P", "none", "-L", bounded(15)], "exfat"),
        "linux-swap" => ("mkswap", vec!["-L", bounded(15)], "swap"),
        _ => return Err("No admitted formatter".into()),
    })
}

pub(super) fn format(row: &Value, path: &Path, expected_device: u64, expected_bytes: u64) -> Result<(), String> {
    let kind = row["filesystem"].as_str().ok_or("Missing reviewed filesystem")?;
    let role = row["role"].as_str().ok_or("Missing reviewed volume role")?;
    let label = row["label"].as_str().ok_or("Missing reviewed volume label")?;
    let (tool, args, signature) = formatter(kind, role, label)?;
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
        .map_err(|_| "Cannot retain the bounded volume")?;
    let identity = file.metadata().map_err(|_| "Cannot inspect the bounded volume")?;
    if !identity.file_type().is_block_device() || identity.rdev() != expected_device ||
        block::capacity(&file, expected_device).map_err(|_| "Cannot measure the bounded volume")? != expected_bytes {
        return Err("Bounded volume differs from the reviewed capacity or device number".into());
    }
    checked("wipefs", &["--all", "--force"], path)?;
    checked(tool, &args, path)?;
    check(kind, path)?;
    let observed = filesystem::inspect(&file, expected_bytes, 0, expected_bytes)?;
    if observed.name != signature || observed.ambiguous || observed.external_journal {
        return Err("Created filesystem signature differs from the reviewed allocation".into());
    }
    file.sync_all().map_err(|_| "Cannot synchronize created filesystem".into())
}

pub(super) fn extent_arguments(kind: &str, size: u64, shrink: bool) -> Result<(&'static str, Vec<OsString>), String> {
    match kind {
        "ext4" if size > 0 && size % 1024 == 0 => Ok(("resize2fs", vec![format!("{}K", size / 1024).into()])),
        // The existing layout consent is explicit. -F answers only f2fs-tools' confirmation;
        // it retains the safe ordinary resize path instead of requesting the alternate -f mode.
        "f2fs" if !shrink => Ok(("resize.f2fs", vec!["-F".into()])),
        "f2fs" => Err("F2FS preservation shrink is outside the reviewed layout route".into()),
        _ => Err("No direct native filesystem resize adapter".into()),
    }
}

pub(super) fn mounted_ext4(mount: &File, partition: &File, bytes: u64) -> Result<(), String> {
    let volume = partition.metadata().map_err(|_| "Cannot inspect ext4 backing partition")?;
    let directory = mount.metadata().map_err(|_| "Cannot inspect ext4 mount")?;
    if !directory.is_dir() || !volume.file_type().is_block_device() || directory.dev() != volume.rdev() {
        return Err("Ext4 resize mount no longer belongs to the admitted partition".into());
    }
    let mut block_shift = [0u8; 4];
    partition.read_exact_at(&mut block_shift, 1048).map_err(|_| "Cannot read ext4 geometry")?;
    let shift = u32::from_le_bytes(block_shift);
    if shift > 6 || bytes <= (1024 << shift) { return Err("Invalid ext4 resize geometry".into()); }
    let block_size = 1024u64 << shift;
    if bytes % block_size != 0 { return Err("Ext4 resize target is not block-aligned".into()); }
    let mut blocks = bytes / block_size;
    let fd = mount.as_raw_fd();
    const EXT4_RESIZE_FS: libc::c_ulong = 0x4008_6610;
    if unsafe { libc::syncfs(fd) } != 0 || unsafe { libc::ioctl(fd, EXT4_RESIZE_FS, &mut blocks) } != 0 || unsafe { libc::syncfs(fd) } != 0 {
        return Err("Live ext4 growth or synchronization failed".into());
    }
    Ok(())
}

fn mounted_resize(kind: &str, mount: &Path, node: &Node, goal: u64, shrink: bool) -> Result<(), String> {
    let mount = storage::open_mount(mount)?;
    let part = node.file(false)?;
    if kind == "ext4" {
        if shrink { return Err("Mounted ext4 shrinking is not admitted".into()); }
        return mounted_ext4(&mount, &part, goal);
    }
    let fd = mount.as_raw_fd();
    if unsafe { libc::syncfs(fd) } != 0 { return Err("Cannot synchronize the admitted mounted filesystem".into()); }
    match kind {
        "btrfs" => {
            let mut signature = [0u8; 4096];
            part.read_exact_at(&mut signature, 65_536).map_err(|_| "Cannot inspect Btrfs backing superblock")?;
            let devid = storage::word(&signature, 201);
            let (expected, _) = storage::btrfs(&mount, Some((devid, &signature[32..48])))?.ok_or("Cannot prove single-device Btrfs ownership")?;
            if expected != node.number { return Err("Btrfs backing device differs from the admitted volume".into()); }
            let text = format!("{devid}:{goal}");
            let mut args = [0u8; 4096];
            args[8..8 + text.len()].copy_from_slice(text.as_bytes());
            const BTRFS_RESIZE: libc::c_ulong = 0x5000_9403;
            if unsafe { libc::ioctl(fd, BTRFS_RESIZE, args.as_ptr()) } != 0 { return Err("Live Btrfs resize failed".into()); }
        }
        "xfs" if !shrink => {
            if mount.metadata().map_err(|_| "Cannot inspect admitted XFS mount")?.dev() != node.number {
                return Err("XFS backing device differs from the admitted volume".into());
            }
            let retained = format!("/proc/self/fd/{fd}");
            utility("xfs_growfs", &[OsStr::new("-d"), OsStr::new(&retained)], Some(fd))?;
        }
        _ => return Err("No admitted live resize adapter for this filesystem".into()),
    }
    if unsafe { libc::syncfs(fd) } != 0 { return Err("Cannot synchronize resized filesystem".into()); }
    Ok(())
}

pub(super) fn resize(kind: &str, mount: Option<&Path>, source: &Node, goal: u64, shrink: bool) -> Result<(), String> {
    if kind == "f2fs" && shrink { return Err("F2FS preservation shrink is outside the reviewed layout route".into()); }
    if let Some(mount) = mount { return mounted_resize(kind, mount, source, goal, shrink); }
    let mut view = View::open(source)?;
    check(kind, &view.path)?;
    match kind {
        "ext4" | "f2fs" => {
            let (program, args) = extent_arguments(kind, goal, shrink)?;
            let mut command = Vec::with_capacity(args.len() + 1);
            if kind == "ext4" { command.push(view.path.as_os_str()); }
            command.extend(args.iter().map(OsString::as_os_str));
            if kind == "f2fs" { command.push(view.path.as_os_str()); }
            utility(program, &command, None)?;
        }
        "btrfs" | "xfs" => {
            let mountpoint = Path::new("/run/uke-control-layout-mount");
            state::private_directory(mountpoint)?;
            let mount_c = CString::new(mountpoint.as_os_str().as_bytes()).map_err(|_| "Invalid private mount path")?;
            let view_c = CString::new(view.path.as_os_str().as_bytes()).map_err(|_| "Invalid bounded view path")?;
            let fs_c = CString::new(kind).map_err(|_| "Invalid approved filesystem name")?;
            let flags = libc::MS_NODEV | libc::MS_NOSUID | libc::MS_NOEXEC;
            if unsafe { libc::mount(view_c.as_ptr(), mount_c.as_ptr(), fs_c.as_ptr(), flags, c"nodiscard".as_ptr().cast()) } != 0 {
                return Err("Cannot mount isolated filesystem for native resize".into());
            }
            let resize = mounted_resize(kind, mountpoint, &view.volume(), goal, shrink);
            if unsafe { libc::umount(mount_c.as_ptr()) } != 0 { return Err("Cannot unmount isolated resized filesystem".into()); }
            resize?;
        }
        _ => return Err("No independent filesystem resize adapter".into()),
    }
    check(kind, &view.path)?;
    view.close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_nondiscard_formats_and_refuses_f2fs_preservation_shrink() {
        for (kind, flag) in [("ext4", "nodiscard"), ("f2fs", "0"), ("btrfs", "-K"), ("xfs", "-K"), ("exfat", "none")] {
            assert!(formatter(kind, "userdata", "userdata").unwrap().1.contains(&flag));
            assert!(formatter(kind, "userdata", "--help").is_err());
        }
        assert_eq!(formatter("xfs", "linux", "a123456789012345").unwrap().1.last(), Some(&"a12345678901"));
        assert!(checker("zfs").is_err());
        assert!(extent_arguments("f2fs", 64 << 30, true).is_err());
        assert_eq!(extent_arguments("f2fs", 64 << 30, false).unwrap().1, [OsString::from("-F")]);
    }
}
