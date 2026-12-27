// SPDX-License-Identifier: MIT

mod allocation;
mod commit;
mod devices;
mod filesystem;
mod executor;
mod gpt;
mod policy;
mod records;
mod render;
mod shutdown;
mod storage;
mod wizard;
mod worker;

use crate::{output, process, resize::maintenance, sysfs::Sysfs};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn native_tool(name: &str) -> Option<PathBuf> {
    let first = Path::new("/usr/bin").join(name);
    let second = Path::new("/usr/sbin").join(name);
    let (alias, path) = fs::canonicalize(&first).map(|path| (first, path))
        .or_else(|_| fs::canonicalize(&second).map(|path| (second, path))).ok()?;
    if !matches!(path.parent().and_then(Path::to_str), Some("/usr/bin" | "/usr/sbin")) { return None; }
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.uid() != 0 || info.mode() & 0o022 != 0 || info.mode() & 0o111 == 0 { return None; }
    let mut header = [0u8; 20];
    file.read_exact(&mut header).ok()?;
    let arch = u16::from_le_bytes([header[18], header[19]]);
    if &header[..4] != b"\x7fELF" || header[4] != 2 || header[5] != 1
        || (cfg!(target_arch = "aarch64") && arch != 183) || (cfg!(target_arch = "x86_64") && arch != 62) { return None; }
    Some(alias)
}

fn capabilities() -> Vec<Value> {
    const TOOLS: [(&str, &str, &str); 9] = [("ext4", "mkfs.ext4", "e2fsck"), ("f2fs", "mkfs.f2fs", "fsck.f2fs"),
        ("btrfs", "mkfs.btrfs", "btrfs"), ("fat32", "mkfs.vfat", "fsck.fat"), ("ntfs", "mkntfs", "ntfsfix"),
        ("exfat", "mkfs.exfat", "fsck.exfat"), ("xfs", "mkfs.xfs", "xfs_repair"), ("linux-swap", "mkswap", "blkid"),
        ("zfs", "zpool", "zpool")];
    TOOLS.into_iter().map(|(name, formatter, checker)| {
        let available = name != "zfs" && native_tool(formatter).is_some_and(|path| {
            if name != "exfat" { return true; }
            let mut help = Command::new(path);
            help.arg("--help").env("LC_ALL", "C");
            let report = process::bounded_report(&mut help, Duration::from_secs(5), 65_536);
            let text = String::from_utf8_lossy(&report.output);
            !report.truncated && text.contains("-P") && text.contains("none")
        }) && native_tool(checker).is_some();
        let reason = if available { "" } else if name == "zfs" { "No reviewed ZFS pool ownership/rollback adapter" }
            else { "reviewed native formatter/checker required" };
        let mut row = json!({"filesystem": name, "formatter": format!("/usr/bin/{formatter}"), "checker": format!("/usr/bin/{checker}"),
            "available": available, "reason": reason});
        if name == "ntfs" { row["limitation"] = "ntfsfix is a limited metadata check; Windows chkdsk remains separate".into(); }
        row
    }).collect()
}

pub(crate) fn fastboot() -> bool {
    let Ok(sys) = Sysfs::new(Path::new("/sys")) else { return false };
    let directory = sys.root().join("bus/platform/drivers/nvmem-reboot-mode");
    sys.entries(&directory).is_ok_and(|entries| entries.into_iter().any(|entry| {
        sys.resolve(&entry.join("of_node")).filter(|node| node.starts_with("/sys/firmware/devicetree/base"))
            .and_then(|node| sys.attribute_bytes(&node.join("mode-bootloader")).ok().flatten())
            .is_some_and(|mode| mode == 2u32.to_be_bytes())
    }))
}

pub fn status(as_json: bool) -> Result<String, String> {
    let storage = storage::open()?;
    let fs = storage.filesystem;
    let blockers = maintenance::inactive_watchdogs(Path::new("/sys/class/watchdog")).err().into_iter().collect::<Vec<_>>();
    let report = json!({"device": "Uke", "userdata_filesystem": fs.name, "userdata_bytes": storage.partition_bytes,
        "filesystem_bytes": fs.bytes.unwrap_or_default(), "filesystem_size_verified": fs.bytes.is_some(),
        "single_device": fs.single_device, "fastboot_available": fastboot(), "filesystems": capabilities(),
        "physical_test_record": false, "offline_blockers": blockers});
    output::result(report.to_string().as_bytes(), as_json)
}

pub fn run(single: bool, dry_run: bool) -> Result<(), String> { wizard::run(single, dry_run) }

pub fn helper(arguments: &[OsString]) -> Result<(), String> {
    match arguments {
        [action] if action == "--offline" => shutdown::offline(),
        [action, job, digest] if action == "--prepare" || action == "--worker" => {
            let digest = digest.to_str().ok_or("The exact interactive consent digest is required")?;
            let job = Path::new(job);
            if action == "--prepare" { shutdown::prepare(job, digest) } else { worker::run(job, digest, false) }
        }
        _ => Err("An approved private layout operation is required".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{filesystem, gpt};
    use std::fs::{self, File, OpenOptions};
    use std::os::unix::fs::FileExt;

    #[test]
    fn verifies_both_gpt_copies_and_refuses_damaged_backup_metadata() {
        let Some(path) = std::env::var_os("UKE_UPDATE_GPT_FIXTURE") else { return };
        let fixture = File::open(path).unwrap();
        let capacity = fixture.metadata().unwrap().len();
        let baseline = gpt::inspect(&fixture, capacity, 512).unwrap();
        assert_eq!(baseline["state"], "HEALTHY");
        assert_eq!(baseline["partitions"][0]["label"], "boot_a");
        assert_eq!(baseline["partitions"][1]["attributes"], (1u64 << 50) | (1u64 << 55));

        let path = std::env::temp_dir().join(format!("uke-layout-gpt-damage-{}", std::process::id()));
        let mut copy = OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
        fs::remove_file(path).unwrap();
        std::io::copy(&mut &fixture, &mut copy).unwrap();
        copy.write_all_at(b"BROKEN!!", capacity - 512).unwrap();
        let damaged = gpt::inspect(&copy, capacity, 512).unwrap();
        assert_eq!(damaged["state"], "INSPECTION_REQUIRED");
        assert_eq!(damaged["primary"]["valid"], true);
        assert_eq!(damaged["backup"]["valid"], false);
        assert_eq!(damaged["healthy"], false);
        println!("PASS: Rust layout refuses a damaged disposable GPT copy");
    }

    #[test]
    fn observes_the_exact_ext4_extent_and_refuses_a_partition_boundary_escape() {
        if std::env::var_os("UKE_UPDATE_GPT_FIXTURE").is_none() { return; }
        let path = std::env::temp_dir().join(format!("uke-layout-ext4-{}", std::process::id()));
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
        file.set_len(64 << 20).unwrap();
        let mut maker = std::process::Command::new("/usr/sbin/mkfs.ext4");
        maker.args(["-q", "-F"]).arg(&path);
        let status = maker.status().unwrap();
        fs::remove_file(path).unwrap();
        assert!(status.success());
        let identity = filesystem::inspect(&file, 64 << 20, 0, 64 << 20).unwrap();
        assert_eq!(identity.name, "ext4");
        assert!(!identity.external_journal && !identity.ambiguous && identity.encryption.is_none());
        assert_eq!(identity.bytes, Some(64 << 20));
        assert!(!identity.uuid.is_empty());
        assert!(filesystem::inspect(&file, 64 << 20, 512, 64 << 20).is_err());
        println!("PASS: Rust layout verified the disposable ext4 filesystem extent");
    }
}
