// SPDX-License-Identifier: MIT
// Fedora root selected after the unified kernel starts. No Android root
// selector or fallback to userdata is valid on this path.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use super::{lines, platform::observation, stored, words, Filesystem, Profile, RootMount};
use crate::kernel_update::{device, slot, transaction::Slot};

const INVALID: &str = "Invalid unified Fedora root observation";
const MARKER: &[u8] = b"senemos.boot=unified-v1";

pub(crate) fn requested(cmdline: &[u8]) -> bool {
    words(cmdline).any(|arg| arg == MARKER)
}

fn selection(cmdline: &[u8]) -> Result<&str, &'static str> {
    let mut contracts = 0;
    let mut inits = 0;
    for word in words(cmdline) {
        if word == MARKER {
            contracts += 1;
        } else if word == b"rdinit=/init" {
            inits += 1;
        } else if matches!(word.split(|b| *b == b'=').next().unwrap_or_default(),
            b"senemos.boot" | b"rdinit" | b"root" | b"rootfstype" | b"rootflags" |
            b"resume" | b"resume_offset" | b"senemos.root" | b"senemos.super" | b"senemos.role") {
            return Err(INVALID);
        }
    }
    if contracts != 1 || inits != 1 || cmdline.contains(&0) { return Err(INVALID); }
    std::str::from_utf8(cmdline).map_err(|_| INVALID)
}

fn read_report(dir: &stored::Directory) -> Result<Vec<u8>, &'static str> {
    let file = dir.file(c"uke-fedora-root", libc::O_RDONLY).map_err(|_| INVALID)?;
    let meta = file.metadata().map_err(|_| INVALID)?;
    if meta.mode() & 0o7777 != 0o600 || (meta.uid() == 0 && meta.gid() != 0) {
        return Err(INVALID);
    }
    stored::bounded_read(&file, 512).map_err(|_| INVALID)
}

fn verify(
    mounted: (u32, u32), linux: (u32, u32), uevent: &[u8], cmdline: &[u8],
    config: &[u8], release: &str, report: &[u8],
) -> Result<Profile, &'static str> {
    let mut labels = lines(uevent).filter_map(|line| line.strip_prefix(b"PARTNAME="));
    if mounted.0 == 0 || mounted != linux || labels.next() != Some(b"linux") || labels.next().is_some() {
        return Err(INVALID);
    }
    let config = std::str::from_utf8(config).map_err(|_| INVALID)?;
    let suffix = match slot::shared_current(selection(cmdline)?, config)? {
        Slot::A => "_a",
        Slot::B => "_b",
    };
    let (major, minor) = mounted;
    let expected = format!(
        "schema_version=1\ntarget_os=linux\nlinux_root_profile=linux\nsource=default\n\
         release_id={release}\nroot_filesystem=ext4\nroot_device={major}:{minor}\nslot_suffix={suffix}\n"
    );
    if report != expected.as_bytes() { return Err(INVALID); }
    Ok(Profile::Linux)
}

pub(super) fn inspect(root: &RootMount, uevent: &[u8], cmdline: &[u8]) -> Result<Profile, &'static str> {
    if root.filesystem != Filesystem::Ext4 ||
        !super::entry::exact_board(&observation(Path::new("/sys/firmware/devicetree/base/compatible"), 4096)?) {
        return Err(INVALID);
    }
    let linux = device::partition(Path::new("/sys/class/block"), "linux").map_err(|_| INVALID)?;
    let config = Path::new("/proc/bootconfig");
    let bootconfig = if config.try_exists().map_err(|_| INVALID)? {
        observation(config, 16384)?
    } else { Vec::new() };
    let release = device::running_release().map_err(|_| INVALID)?;
    let directory = stored::Directory::open(Path::new("/run/initramfs"), false).map_err(|_| INVALID)?;
    verify(root.device, linux.device(), uevent, cmdline, &bootconfig, &release, &read_report(&directory)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};

    const CMD: &str = "rdinit=/init senemos.boot=unified-v1";
    const LABEL: &[u8] = b"DEVNAME=sda33\nPARTNAME=linux\n";
    const RELEASE: &str = "7.3.8-38-unstable";
    const REPORT: &str = "schema_version=1\ntarget_os=linux\nlinux_root_profile=linux\nsource=default\nrelease_id=7.3.8-38-unstable\nroot_filesystem=ext4\nroot_device=8:33\nslot_suffix=_b\n";

    #[test]
    fn binds_unified_report_to_mount_release_and_running_slot() {
        let dev = (8, 33);
        let check = |cmd: &str, config: &str, report: &str| {
            verify(dev, dev, LABEL, cmd.as_bytes(), config.as_bytes(), RELEASE, report.as_bytes())
        };
        let config = "androidboot.slot_suffix = \"_b\"\n";
        let cmd = format!("{CMD} androidboot.slot_suffix=_b");
        assert!(requested(CMD.as_bytes()));
        assert!(!requested(b"root=PARTLABEL=userdata senemos.boot=shared-v1"));
        assert_eq!(check(CMD, config, REPORT), Ok(Profile::Linux));
        assert_eq!(check(&cmd, "", REPORT), Ok(Profile::Linux));
        assert_eq!(check(&cmd, config, REPORT), Ok(Profile::Linux));
        assert_eq!(check(CMD, "androidboot.slot_suffix=_a", &REPORT.replace("_b\n", "_a\n")), Ok(Profile::Linux));
        assert!(check(CMD, "", REPORT).is_err());
        assert!(check(&cmd, "androidboot.slot_suffix=_a", REPORT).is_err());
        assert!(check(CMD, &config.repeat(2), REPORT).is_err());
        for extra in ["root=PARTLABEL=linux", "root=PARTLABEL=userdata", "senemos.super=seed4-v1",
                      "senemos.boot=unified-v1", "senemos.boot=shared-v1", "rdinit=/init", "resume=x",
                      "rootfstype=ext4", "senemos.role=rescue", "androidboot.slot_suffix=_b"] {
            assert!(check(&format!("{cmd} {extra}"), config, REPORT).is_err(), "{extra}");
        }
        for altered in [REPORT.replace("linux", "userdata"), REPORT.replace(RELEASE, "old"),
                        REPORT.replace("8:33", "8:32"), REPORT.replace("_b\n", "_a\n"),
                        REPORT.replace("ext4", "f2fs"), REPORT.replace("default", "other"),
                        REPORT.repeat(2), String::new()] {
            assert!(check(&cmd, config, &altered).is_err());
        }
        for label in [&b"PARTNAME=userdata\n"[..], &b"PARTNAME=linux\nPARTNAME=linux\n"[..]] {
            assert!(verify(dev, dev, label, cmd.as_bytes(), b"", RELEASE, REPORT.as_bytes()).is_err());
        }
        assert!(verify(dev, (8,32), LABEL, cmd.as_bytes(), b"", RELEASE, REPORT.as_bytes()).is_err());
    }

    #[test]
    fn private_report_requires_a_single_bounded_regular_file() {
        let scratch = stored::tests::Scratch::new();
        let dir = scratch.directory();
        let path = scratch.0.join("uke-fedora-root");
        assert!(read_report(&dir).is_err());
        fs::write(&path, REPORT).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_report(&dir).unwrap(), REPORT.as_bytes());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_report(&dir).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&path, [0;513]).unwrap();
        assert!(read_report(&dir).is_err());
        fs::write(&path, REPORT).unwrap();
        let other = scratch.0.join("alias");
        fs::hard_link(&path, &other).unwrap();
        assert!(read_report(&dir).is_err());
        fs::remove_file(&path).unwrap();
        symlink(&other, &path).unwrap();
        assert!(read_report(&dir).is_err());
    }
}
