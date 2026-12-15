// SPDX-License-Identifier: MIT
// Match Uke kernel payloads to their installed RPM owners and file digests.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::managed_firmware::source_versioned_normal;
use crate::process::capture_stdout;

use super::record::digest;
use super::transaction::release_token;

type Result<T> = std::result::Result<T, String>;
pub(crate) type Groups = BTreeMap<String, BTreeMap<PathBuf, String>>;

const BASE: &str = "senemos-uke-linux-kernel-mainline";
const UNSTABLE: &str = "senemos-uke-linux-kernel-mainline-unstable";
const DEV: &str = "senemos-uke-linux-kernel-mainline-dev";
const DEV_CORE: &str = "senemos-uke-linux-kernel-mainline-dev-core";
const KVM: &str = "senemos-uke-linux-kernel-mainline-kvm";
const MERGED_CORE: &str = "senemos-uke-linux-kernel-mainline-unstable-core";
const NORMAL_CORE: &str = "senemos-uke-linux-kernel-mainline-core";
const LAYOUT: &[u8] = b"uke-kernel(merged-layout-v1)";
const HEADER: &str = "%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\t%{ARCH}\t%{FILEDIGESTALGO}\n";
const FILES: &str = concat!(
    "%{NAME}\t%{EPOCHNUM}\t%{VERSION}\t%{RELEASE}\t%{ARCH}\t%{FILEDIGESTALGO}\n",
    "[%{FILENAMES}\t%{FILEDIGESTS}\n]"
);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Package {
    pub(crate) name: String,
    epoch: String,
    version: String,
    release: String,
    arch: String,
    pub(crate) merged_layout: bool,
}

impl Package {
    fn parse(row: &[u8], expected: &str) -> Result<Self> {
        const INVALID: &str = "Unexpected owning RPM, architecture or file-digest algorithm";
        let row = std::str::from_utf8(row).map_err(|_| INVALID)?;
        let mut fields = row.split_ascii_whitespace();
        let [Some(name), Some(epoch), Some(version), Some(release), Some("aarch64"), Some("8"), None] =
            std::array::from_fn(|_| fields.next()) else {
            return Err(INVALID.into());
        };
        if name != expected || ![epoch, version, release].into_iter().all(release_token) {
            return Err(INVALID.into());
        }
        Ok(Self { name: name.into(), epoch: epoch.into(), version: version.into(), release: release.into(), arch: "aarch64".into(), merged_layout: false })
    }

    fn same_tuple(&self, other: &Self) -> bool {
        self.epoch == other.epoch && self.version == other.version && self.release == other.release && self.arch == other.arch
    }

    fn nevra(&self, name: &str) -> String {
        format!("{name}-{}:{}-{}.{}", self.epoch, self.version, self.release, self.arch)
    }
}

pub(crate) fn rpm(args: &[OsString]) -> Result<Vec<u8>> {
    const FAILED: &str = "Installed RPM package verification failed";
    let mut command = Command::new("/usr/bin/rpm");
    command.env_clear().env("LC_ALL", "C").env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").args(args);
    let (status, bytes) = capture_stdout(&mut command, Duration::from_secs(120), 16 * 1024 * 1024)
        .map_err(|_| FAILED)?;
    if !status.success() {
        return Err(FAILED.into());
    }
    Ok(bytes)
}

fn family(release: &str) -> &'static str {
    if release.ends_with("-unstable") { UNSTABLE }
    else if release.ends_with("-kvm") { KVM }
    else { BASE }
}

pub(crate) fn normal_publication(release: &str) -> bool {
    matches!(release, "7.4.5-senemos" | "7.4.6-senemos" | "7.4.7-senemos" | "7.4.8-senemos"
        | "7.4.9-senemos" | "7.4.10-senemos" | "7.4.11-senemos") || source_versioned_normal(release)
}

fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split_inclusive(|&byte| byte == b'\n').map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

pub(crate) fn installed_files(
    groups: &Groups,
    release: &str,
    mut query: impl FnMut(&[OsString]) -> Result<Vec<u8>>,
) -> Result<Package> {
    let fallback = family(release);
    let mut family_seen = None;
    let normal = normal_publication(release);
    let exact_normal = source_versioned_normal(release);
    let abi = format!("kernel-uname-r({release})");
    let mut previous: Option<Package> = None;

    for (suffix, files) in groups {
        let first = files.keys().next().ok_or("Missing package file set")?;
        let record = query(&["-qf".into(), "--qf".into(), FILES.into(), "--".into(), first.as_os_str().into()])?;
        let end = record.iter().position(|&byte| byte == b'\n').ok_or("Missing owning RPM header")?;
        let header = &record[..end];
        let base = if fallback == UNSTABLE && header.starts_with(b"senemos-uke-linux-kernel-mainline-dev-") { DEV } else { fallback };
        if family_seen.replace(base).is_some_and(|prev| prev != base) { return Err("Mixed kernel families".into()); }
        let core = format!("{base}-core");
        let merged_header = format!("{core}\t");
        let like_merged = core == MERGED_CORE || core == DEV_CORE || (core == NORMAL_CORE && normal);
        let expected = format!("{base}{suffix}");
        let merged = like_merged && header.starts_with(merged_header.as_bytes());
        let mut owner = Package::parse(header, if merged { &core } else { &expected })?;
        if previous.as_ref().is_some_and(|earlier| !earlier.same_tuple(&owner)) {
            return Err("Boot, core and modules RPM versions differ".into());
        }
        if let Some(earlier) = previous.as_ref().filter(|earlier| merged && earlier.name == owner.name) {
            owner.merged_layout = earlier.merged_layout;
        } else if merged || (suffix == "-core" && base != BASE) {
            let nevra = owner.nevra(&owner.name);
            let caps = query(&["-q".into(), "--qf".into(), "[%{PROVIDENAME}\n]".into(), "--".into(), nevra.into()])?;
            let abi_matches = lines(&caps).filter(|&line| line == abi.as_bytes()).count();
            let layout_matches = lines(&caps).filter(|&line| line == LAYOUT).count();
            if abi_matches != 1 {
                return Err("Kernel variant RPM does not provide the exact Image ABI".into());
            }
            if layout_matches > 1 || (!merged && layout_matches != 0) {
                return Err("Unexpected merged kernel layout capability".into());
            }
            owner.merged_layout = layout_matches == 1;
        }

        if owner.name != expected && !owner.merged_layout {
            return Err("Alternate owner lacks merged kernel layout capability".into());
        }
        if normal && !owner.merged_layout {
            return Err("Normal publication requires exact merged ownership".into());
        }
        if exact_normal {
            let revision = owner.release.split('.').next().unwrap_or_default();
            if format!("{}-{revision}", owner.version) != release {
                return Err("Normal kernel release differs from the owning RPM version".into());
            }
        }
        if previous.as_ref().is_some_and(|earlier| earlier.merged_layout != owner.merged_layout) {
            return Err("Mixed kernel package layouts".into());
        }

        verify_inventory(&record[end + 1..], files)?;
        previous = Some(owner);
    }
    previous.ok_or_else(|| "No installed package files selected".into())
}

fn verify_inventory(inventory: &[u8], files: &BTreeMap<PathBuf, String>) -> Result<()> {
    let mut owned = BTreeMap::new();
    for line in lines(inventory) {
        let tab = line.iter().position(|&byte| byte == b'\t')
            .filter(|_| line.starts_with(b"/")).ok_or("Malformed or multiple-owner installed RPM inventory")?;
        let value = &line[tab + 1..];
        if value.contains(&b'\t') {
            return Err("Malformed or multiple-owner installed RPM inventory".into());
        }
        if owned.insert(&line[..tab], value).is_some() {
            return Err("Ambiguous installed RPM file inventory".into());
        }
    }
    for (path, expected) in files {
        let verified = owned.get(path.as_os_str().as_bytes()).and_then(|raw| std::str::from_utf8(raw).ok());
        if !verified.is_some_and(|value| digest(value) && value == expected.as_str()) {
            return Err(format!("Installed payload differs from the RPM file digest: {}", path.display()));
        }
    }
    Ok(())
}

pub(crate) fn rollback_modules(core: &Package, mut query: impl FnMut(&[OsString]) -> Result<Vec<u8>>) -> Result<()> {
    let name = if core.merged_layout {
        if !matches!(core.name.as_str(), MERGED_CORE | DEV_CORE | NORMAL_CORE) {
            return Err("Unreviewed merged rollback kernel family".into());
        }
        core.name.to_owned()
    } else {
        let base = core.name.strip_suffix("-core").filter(|base| matches!(*base, BASE | KVM | DEV | UNSTABLE))
            .ok_or("Unreviewed rollback kernel family")?;
        format!("{base}-modules")
    };
    let nevra = core.nevra(&name);
    let args = |values: &[&str]| {
        values.iter().map(OsStr::new).chain([OsStr::new(&nevra)]).map(OsStr::to_owned).collect::<Vec<_>>()
    };
    let modules = Package::parse(&query(&args(&["-q", "--qf", HEADER, "--"]))?, &name)?;
    if !core.same_tuple(&modules) {
        return Err("Rollback core/modules RPM versions differ".into());
    }
    if !query(&args(&["-V", "--noscripts", "--nomtime", "--nomode", "--nouser", "--nogroup", "--"]))?.is_empty() {
        return Err("Rollback modules RPM verification failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const PATHS: [(&str, &str); 4] = [
        ("-boot", "/boot-image"),
        ("-core", "/kernel-image"),
        ("-modules", "/kernel-module"),
        ("-dtbs", "/udevice-tree"),
    ];

    fn groups() -> Groups {
        PATHS.into_iter().map(|(suffix, file)| {
            (suffix.into(), [(PathBuf::from(file), HASH.into())].into_iter().collect())
        }).collect()
    }

    fn header(name: &str, revision: u32) -> String {
        format!("{name}\t0\t7.3.6\t{revision}.fc46\taarch64\t8\n")
    }

    #[test]
    fn normal_merged_owner_must_match_release_and_provide_both_exact_capabilities() {
        let files = groups();
        let query = |layout, revision, duplicate| {
            move |arguments: &[OsString]| -> Result<Vec<u8>> {
                if arguments[0] == "-qf" {
                    let file = arguments.last().unwrap().to_str().unwrap();
                    let mut result = format!("{}{file}\t{HASH}\n", header(NORMAL_CORE, revision));
                    if duplicate {
                        result.push_str(&format!("{file}\t{HASH}\n"));
                    }
                    return Ok(result.into_bytes());
                }
                let mut caps = b"kernel-uname-r(7.3.6-48)\n".to_vec();
                if layout {
                    caps.extend_from_slice(LAYOUT);
                    caps.push(b'\n');
                }
                Ok(caps)
            }
        };
        assert!(installed_files(&files, "7.3.6-48", query(true, 48, false)).unwrap().merged_layout);
        assert!(installed_files(&files, "7.3.6-48", query(false, 48, false)).is_err());
        assert!(installed_files(&files, "7.3.6-48", query(true, 47, false)).is_err());
        assert!(installed_files(&files, "7.3.6-48", query(true, 48, true)).is_err());
    }

    #[test]
    fn split_unstable_owners_keep_rollback_tuple_and_require_clean_verify() {
        let files = groups();
        let owner = installed_files(&files, "7.3.6-48-unstable", |arguments| {
            if arguments[0] == "-qf" {
                let file = arguments.last().unwrap().to_str().unwrap();
                let suffix = PATHS.iter().find(|(_, path)| path == &file).unwrap().0;
                return Ok(format!("{}{file}\t{HASH}\n", header(&format!("{UNSTABLE}{suffix}"), 48)).into_bytes());
            }
            Ok(b"kernel-uname-r(7.3.6-48-unstable)\n".to_vec())
        }).unwrap();
        assert_eq!(owner.name, format!("{UNSTABLE}-modules"));
        assert!(!owner.merged_layout);
        let core = Package::parse(header(MERGED_CORE, 48).as_bytes(), MERGED_CORE).unwrap();
        let verify = |bad| move |arguments: &[OsString]| -> Result<Vec<u8>> {
            assert_eq!(arguments.last().unwrap(), &OsString::from(format!("{UNSTABLE}-modules-0:7.3.6-48.fc46.aarch64")));
            if arguments[0] == "-q" {
                Ok(header(&format!("{UNSTABLE}-modules"), 48).into_bytes())
            } else if bad {
                Ok(b"different file\n".to_vec())
            } else {
                Ok(Vec::new())
            }
        };
        assert!(rollback_modules(&core, verify(false)).is_ok());
        assert!(rollback_modules(&core, verify(true)).is_err());
    }
}
