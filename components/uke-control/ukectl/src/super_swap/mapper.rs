// SPDX-License-Identifier: MIT
// Logical swap mapping through a pinned physical Super descriptor.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, FileExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::Duration;

use serde_json::{json, Value};

use crate::{block, process, signals};
use crate::install_profile::inspect_root;

use super::fedora;
use super::inspect::open_block;
use super::physical::{notation, physical, Physical};
use super::topology::{SwapExtent, check_prefix, read_prefix, verify_prefix};
use super::{BootRole, Layout, Phase, SlotSelection, early_role};

const MAPPER: &str = "/dev/mapper/linux_swap";
const NAME: &str = "linux_swap";
const BLKROGET: libc::c_ulong = 0x125e;
const PAGE: u64 = 4096;

fn require(condition: bool, message: &'static str) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| io::Error::other(message))
}

fn lock() -> io::Result<File> {
    let path = Path::new("/run/uke-swap-mapper");
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let directory = OpenOptions::new().read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
    let metadata = directory.metadata()?;
    require(metadata.uid() == 0 && metadata.mode() & 0o7777 == 0o700, "runtime directory must be root-owned mode 0700")?;
    let fd = unsafe {
        libc::openat(directory.as_raw_fd(), c"lock".as_ptr(), libc::O_WRONLY | libc::O_CREAT
            | libc::O_APPEND | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK, 0o600)
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    let metadata = file.metadata()?;
    require(metadata.is_file() && metadata.uid() == 0 && metadata.nlink() == 1, "invalid swap mapper lock")?;
    require(unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0, "another swap mapper is active")?;
    Ok(file)
}

fn command(name: &str) -> Command {
    let mut command = Command::new(name);
    command.env_clear().env("LC_ALL", "C").env("PATH", "/usr/sbin:/usr/bin");
    command
}

fn dm(args: &[&str]) -> io::Result<(ExitStatus, Vec<u8>)> {
    process::capture(&mut command("/usr/bin/dmsetup").args(args), Duration::from_secs(5), 4096)
}

fn dm_ok(args: &[&str], message: &'static str) -> io::Result<Vec<u8>> {
    let (status, output) = dm(args)?;
    require(status.success(), message)?;
    Ok(output)
}

fn registered_device(uuid: &str, output: &[u8]) -> Option<libc::dev_t> {
    let output = std::str::from_utf8(output).ok()?.strip_suffix('\n')?.trim_ascii();
    let output = output.strip_prefix(uuid)?.strip_prefix(':')?;
    let (major, minor) = output.split_once(':')?;
    if [major, minor].iter().any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit())) {
        return None;
    }
    let major = major.parse().ok()?;
    let minor = minor.parse().ok()?;
    let device = libc::makedev(major, minor);
    ((libc::major(device), libc::minor(device)) == (major, minor)).then_some(device)
}

fn mapper_record() -> io::Result<(ExitStatus, Vec<u8>)> {
    dm(&["info", "-c", "--noheadings", "--separator", ":", "-o", "uuid,major,minor", NAME])
}

struct Owned<'a> {
    uuid: &'a str,
    armed: bool,
}

impl Drop for Owned<'_> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        match mapper_record() {
            Ok((status, _)) if !status.success() => {}
            Ok((_, output)) if registered_device(self.uuid, &output).is_some() => {
                if let Err(error) = dm_ok(&["--noudevsync", "remove", "--retry", NAME], "cannot clean the owned swap mapping") {
                    eprintln!("UKE_SWAP_REJECTED: {error}");
                }
            }
            _ => eprintln!("UKE_SWAP_REJECTED: mapping ownership changed; refusing cleanup of an unknown mapping"),
        }
    }
}

fn table(extent: SwapExtent, device: libc::dev_t) -> String {
    format!("0 {} linear {} {}", extent.sectors, notation(device), extent.start_sector)
}

fn signature_ok(output: &[u8], device: &str) -> bool {
    let output = output.strip_suffix(b"\n").unwrap_or(output);
    let name = format!("DEVNAME={device}\n");
    let stripped = output.strip_prefix(name.as_bytes()).unwrap_or(output);
    matches!(stripped, b"LABEL=linux_swap\nTYPE=swap" | b"TYPE=swap\nLABEL=linux_swap")
}

fn capacity_ok(header: &[u8; 12], capacity: u64) -> bool {
    let field = |start| u32::from_le_bytes(header[start..start + 4].try_into().unwrap());
    field(0) == 1 && field(4) != 0 && field(8) == 0 && (u64::from(field(4)) + 1) * PAGE == capacity
}

fn verify_swap(file: &File, offset: u64, capacity: u64) -> io::Result<()> {
    let descriptor = format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd());
    let mut signature = command("/usr/bin/blkid");
    signature.args(["-p", "-s", "TYPE", "-s", "LABEL", "-o", "export"]);
    if offset != 0 {
        signature.args(["-O", &offset.to_string(), "-S", &capacity.to_string()]);
    }
    signature.args(["--", &descriptor]);
    let (status, output) = process::capture(&mut signature, Duration::from_secs(5), 512)?;
    require(status.success() && signature_ok(&output, &descriptor), "swap payload lacks the provisioned Linux swap signature and label")?;
    let mut header = [0; 12];
    file.read_exact_at(&mut header, offset + 1024)?;
    require(capacity_ok(&header, capacity), "swap signature does not cover its logical allocation")
}

fn not_stopped() -> io::Result<()> {
    require(!signals::stopped(), "swap mapping interrupted")
}

#[derive(Clone, Copy)]
enum Intent {
    Create,
    Verify,
    Automatic,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum SourceLayout {
    Seed4,
    Fedora,
}

fn mapping(source: Physical, layout: SourceLayout, intent: Intent, candidate: Option<&Path>) -> io::Result<Option<Value>> {
    let _signals = signals::RestoreSignals::install("cannot protect swap mapping from interrupts").map_err(io::Error::other)?;
    let _lock = lock()?;
    let prefix = read_prefix(&source.file)?;
    let (extent, uuid_prefix) = match layout {
        SourceLayout::Seed4 => {
            let legacy = Layout::new(source.capacity, Phase::Ready)?;
            check_prefix(&prefix, legacy, SlotSelection::All)?;
            (SwapExtent { start_sector: legacy.swap_start(), sectors: legacy.swap / 512 }, "UKE-SWAP-v1")
        }
        SourceLayout::Fedora => {
            let Some(extent) = fedora::swap_extent(&prefix, source.capacity)? else {
                require(!dm(&["info", NAME])?.0.success(), "swap mapping name is occupied without an admitted Fedora layout")?;
                return Ok(None);
            };
            (extent, "UKE-SWAP-FEDORA-v1")
        }
    };
    let table = table(extent, source.device);
    let uuid = format!("{uuid_prefix}-{}", notation(source.device).replace(':', "-"));
    let unchanged = || -> io::Result<()> {
        require(block::capacity(&source.file, source.device)? == source.capacity, "super topology changed while mapping")?;
        verify_prefix(&source.file, &prefix)
    };
    let exists = dm(&["info", NAME])?.0.success();
    let verify = match (intent, exists) {
        (Intent::Automatic, exists) => exists,
        (Intent::Verify, true) => true,
        (Intent::Create, false) => false,
        (Intent::Verify, false) => return Err(io::Error::other("swap mapping is unavailable for verification")),
        (Intent::Create, true) => return Err(io::Error::other("swap mapping name is already occupied")),
    };
    require(unsafe { libc::sysconf(libc::_SC_PAGESIZE) } == PAGE as i64, "this swap contract requires 4096-byte pages")?;
    if layout == SourceLayout::Fedora && !verify {
        verify_swap(&source.file, extent.start_sector * 512, extent.bytes())?;
    }
    unchanged()?;
    not_stopped()?;

    let mut owned = Owned { uuid: &uuid, armed: !verify };
    if !verify {
        dm_ok(&["--noudevsync", "create", "--uuid", &uuid, NAME, "--table", &table], "cannot create writable swap mapping")?;
        not_stopped()?;
        dm_ok(&["mknodes", NAME], "cannot create the writable swap device node")?;
    }
    let (status, identity) = mapper_record()?;
    let expected = registered_device(&uuid, &identity).filter(|_| status.success())
        .ok_or_else(|| io::Error::other("swap mapping ownership differs"))?;
    let (mapped, device, capacity) = open_block(Path::new(MAPPER))?;
    require(device == expected && capacity == extent.bytes(), "mapped identity or capacity differs")?;
    let mut readonly = 1;
    let writable = unsafe { libc::ioctl(mapped.as_raw_fd(), BLKROGET, &mut readonly) } == 0 && readonly == 0;
    require(writable, "swap mapping is not writable")?;
    let actual = dm_ok(&["table", NAME], "cannot read active mapper table")?;
    require(actual == format!("{table}\n").as_bytes(), "active mapper table differs")?;
    not_stopped()?;

    verify_swap(&mapped, 0, capacity)?;
    if let Some(candidate) = candidate {
        let canonical = candidate.canonicalize()?;
        let metadata = canonical.metadata()?;
        require(metadata.file_type().is_block_device() && metadata.rdev() == expected
            && canonical == Path::new(MAPPER).canonicalize()?,
            "candidate differs from the verified logical swap device")?;
    }
    unchanged()?;
    let (status, identity) = mapper_record()?;
    require(status.success() && registered_device(&uuid, &identity) == Some(expected), "swap mapping changed during verification")?;
    not_stopped()?;
    owned.armed = false;
    Ok(Some(json!({
        "schema_version": 1, "swap_device": MAPPER, "dm_uuid": uuid, "swap_bytes": capacity,
        "existing_mapping_verified": verify, "writable_linear_mapping": true,
        "three_slot_topology_verified": true, "swap_label_and_full_capacity_verified": true,
        "partition_write_executed": false, "physical_ufs_selection_verified": layout == SourceLayout::Fedora,
        "metadata_authenticity_verified": false, "swap_activated": false,
        "encrypted_swap_verified": false, "hibernate_verified": false
    })))
}

pub fn map(path: &Path, verify: bool) -> io::Result<Value> {
    require(unsafe { libc::geteuid() } == 0, "run as root with [--verify] and one super block device")?;
    let (file, device, capacity) = open_block(path)?;
    let name = notation(device);
    let sys = Path::new("/sys/dev/block").join(&name).join("dev");
    require(fs::read_to_string(sys).is_ok_and(|actual| actual.trim_end_matches('\n') == name), "opened device has no matching sysfs identity")?;
    let source = Physical { file, device, capacity };
    mapping(source, SourceLayout::Seed4, if verify { Intent::Verify } else { Intent::Create }, None)?
        .ok_or_else(|| io::Error::other("seed4 topology is unavailable"))
}

pub fn prepare(verify: Option<&Path>) -> io::Result<Option<Value>> {
    require(unsafe { libc::geteuid() } == 0, "root required")?;
    let mut command_line = String::new();
    File::open("/proc/cmdline")?.take(8194).read_to_string(&mut command_line)?;
    let line = command_line.trim_end_matches('\n');
    let role = early_role(line).map_err(|_| io::Error::other("invalid running boot profile"))?;
    let intent = if verify.is_some() { Intent::Verify } else { Intent::Automatic };
    match role {
        BootRole::Userdata => mapping(physical()?, SourceLayout::Seed4, intent, verify),
        BootRole::Ordinary if ordinary_fedora_root(line) => {
            let result = mapping(physical()?, SourceLayout::Fedora, intent, verify)?;
            require(result.is_some() || verify.is_none(), "Fedora Super did not establish a logical swap owner")?;
            Ok(result)
        }
        BootRole::Ordinary if verify.is_none() => Ok(None),
        _ => Err(io::Error::other("logical swap requires an admitted normal Fedora root")),
    }
}

fn ordinary_fedora_root(line: &str) -> bool {
    !line.split_ascii_whitespace().any(|token| token == "resume" || token.starts_with("resume=") || token.starts_with("resume_offset="))
        && inspect_root().is_ok_and(|(mount, _)| mount.writable)
        && fs::read_to_string("/sys/power/resume").is_ok_and(|value| value == "0:0\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_exact_mapper_and_signature_can_claim_an_existing_swap() {
        let uuid = "UKE-SWAP-v1-8-44";
        assert_eq!(registered_device(uuid, b" UKE-SWAP-v1-8-44:252:3\n"), Some(libc::makedev(252, 3)));
        assert!(registered_device(uuid, b"UKE-SWAP-v1-8-440:252:3\n").is_none());
        assert!(registered_device(uuid, b"UKE-SWAP-v1-8-44:252:3\nsecond\n").is_none());
        assert!(signature_ok(b"DEVNAME=/proc/1/fd/3\nLABEL=linux_swap\nTYPE=swap\n", "/proc/1/fd/3"));
        assert!(signature_ok(b"TYPE=swap\nLABEL=linux_swap\n", "/proc/1/fd/3"));
        assert!(!signature_ok(b"DEVNAME=/dev/foreign\nLABEL=linux_swap\nTYPE=swap\n", "/proc/1/fd/3"));
        assert!(!signature_ok(b"LABEL=linux_swap\nTYPE=swap\nTYPE=ext4\n", "/proc/1/fd/3"));
    }

    #[test]
    fn swap_header_requires_a_full_bad_page_free_v1_allocation() {
        let mut valid = [0; 12];
        valid[..4].copy_from_slice(&1u32.to_le_bytes());
        valid[4..8].copy_from_slice(&511u32.to_le_bytes());
        assert!(capacity_ok(&valid, 512 * PAGE));
        assert!(!capacity_ok(&valid, 513 * PAGE));
        valid[8] = 1;
        assert!(!capacity_ok(&valid, 512 * PAGE));
    }

    #[test]
    fn fedora_mapper_table_excludes_boot_esp_and_rescue() {
        let extent = SwapExtent { start_sector: 2048, sectors: 16_777_216 };
        assert_eq!(table(extent, libc::makedev(8, 31)), "0 16777216 linear 8:31 2048");
        let mut header = [0; 12];
        header[..4].copy_from_slice(&1u32.to_le_bytes());
        header[4..8].copy_from_slice(&2_097_151u32.to_le_bytes());
        assert!(capacity_ok(&header, extent.bytes()));
        assert!(!capacity_ok(&header, extent.bytes() + PAGE));
    }
}
