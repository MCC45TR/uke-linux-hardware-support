// SPDX-License-Identifier: MIT

use crate::{overview, process};
use serde_json::{json, Value};
use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::process::Command;
use std::time::Duration;

pub fn list() -> Result<Value, String> {
    let mut command = Command::new("/usr/bin/lsblk");
    command.args(["--json", "--bytes", "--output", "NAME,TYPE,PATH,MAJ:MIN,PARTUUID,UUID,FSTYPE,SIZE,MOUNTPOINTS"]);
    let (status, bytes) = process::capture(&mut command, Duration::from_secs(5), 1024 * 1024)
        .map_err(|_| "Root inventory unavailable")?;
    if !status.success() { return Err("Root inventory unavailable".into()); }
    let mut result = overview::parse(&bytes)?;
    if !result["blockdevices"].is_array() { return Err("Malformed root inventory".into()); }
    result["schema"] = json!("org.uke.control.roots.v1");
    result["mounted_by_command"] = json!(false);
    result["target_code_executed"] = json!(false);
    Ok(result)
}

fn select<'a>(rows: &'a Value, id: &str, output: &mut Option<&'a Value>, depth: usize) -> Result<(), String> {
    let rows = rows.as_array().filter(|rows| rows.len() <= 256 && depth <= 16)
        .ok_or("Root inventory exceeds its bound")?;
    for row in rows {
        if row["type"] == "part" && row["partuuid"] == id && output.replace(row).is_some() {
            return Err("Root identity is missing or ambiguous".into());
        }
        if let Some(children) = row.get("children") { select(children, id, output, depth + 1)?; }
    }
    Ok(())
}

#[repr(C)]
struct OpenHow {
    flags: u64,
    mode: u64,
    resolve: u64,
}

// linux/openat2.h, confine absolute and relative links to this directory fd.
const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
const RESOLVE_IN_ROOT: u64 = 0x10;

fn inside(root: &File, path: &CStr, limit: usize, prefix: bool) -> Result<Vec<u8>, String> {
    let how = OpenHow {
        flags: (libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NONBLOCK) as u64,
        mode: 0,
        resolve: RESOLVE_IN_ROOT | RESOLVE_NO_MAGICLINKS,
    };
    // The kernel confines traversal to the pinned directory. The fd transfers ownership on success.
    let fd = unsafe { libc::syscall(libc::SYS_openat2, root.as_raw_fd(), path.as_ptr(), &how, std::mem::size_of::<OpenHow>()) };
    if fd < 0 { return Ok(Vec::new()); }
    let file = unsafe { File::from_raw_fd(fd as libc::c_int) };
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("Inspected root metadata must be a regular file".into());
    }
    overview::read_bounded(file, limit, prefix)
}

fn shell_architecture(shell: &[u8]) -> &'static str {
    if shell.len() <= 20 || !shell.starts_with(b"\x7fELF\x02\x01") { return "unknown"; }
    match [shell[18], shell[19]] {
        [183, 0] => "aarch64",
        [62, 0] => "x86_64",
        _ => "other_elf",
    }
}

pub fn inspect(id: &str) -> Result<Value, String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') {
        return Err("Use an exact partition UUID from roots list".into());
    }
    let listing = list()?;
    let mut selected = None;
    select(&listing["blockdevices"], id, &mut selected, 0)?;
    let target = selected.ok_or("Root identity is missing or ambiguous")?;
    let mut result = target.clone();
    result["schema"] = json!("org.uke.control.root-inspection.v1");
    result["mounted_by_command"] = json!(false);
    result["target_code_executed"] = json!(false);
    let mounts: Vec<_> = target["mountpoints"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).filter(|mount| !mount.is_empty()).collect();
    let selected = match mounts.as_slice() {
        [] => {
            result["inspection"] = json!("not_mounted");
            return Ok(result);
        }
        [mount] => mount,
        _ => return Err("Select a root with exactly one current mount".into()),
    };
    const VERIFY: &str = "Cannot verify the mounted root";
    let root = OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(selected).map_err(|_| VERIFY)?;
    let device = root.metadata().map_err(|_| VERIFY)?.dev();
    let current = fs::metadata("/").map_err(|_| VERIFY)?.dev();
    let identity = format!("{}:{}", libc::major(device), libc::minor(device));
    if target["maj:min"] != identity { return Err("Mounted root identity changed".into()); }

    let mut release = inside(&root, c"etc/os-release", 8192, false)?;
    if release.is_empty() { release = inside(&root, c"usr/lib/os-release", 8192, false)?; }
    let shell = inside(&root, c"bin/sh", 64, true)?;
    result["same_as_current_root"] = json!(device == current);
    result["os_release"] = json!(String::from_utf8_lossy(&release));
    result["inspection"] = json!("mounted_read_only_observation");
    result["shell_architecture"] = json!(shell_architecture(&shell));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn allows_in_root_release_links_without_following_outside_metadata() {
        let dir = std::env::temp_dir().join(format!("ukectl-root-inside-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir_all(dir.join("etc")).unwrap();
        fs::create_dir_all(dir.join("usr/lib")).unwrap();
        fs::write(dir.join("usr/lib/os-release"), b"NAME=fixture\n").unwrap();
        symlink("/usr/lib/os-release", dir.join("etc/os-release")).unwrap();
        symlink("/proc/self/exe", dir.join("outside")).unwrap();
        let root = File::open(&dir).unwrap();
        assert_eq!(inside(&root, c"etc/os-release", 20, false).unwrap(), b"NAME=fixture\n");
        assert!(inside(&root, c"outside", 64, true).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_duplicate_partition_identifiers_and_decodes_elf_headers() {
        let entries = json!([{ "type":"part", "partuuid":"abc" },
            { "type":"disk", "children":[{ "type":"part", "partuuid":"abc" }] }]);
        assert!(select(&entries, "abc", &mut None, 0).is_err());
        let mut elf = [0; 64];
        elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
        elf[18] = 183;
        assert_eq!(shell_architecture(&elf), "aarch64");
        elf[18] = 62;
        assert_eq!(shell_architecture(&elf), "x86_64");
        assert_eq!(shell_architecture(&elf[..20]), "unknown");
    }
}
