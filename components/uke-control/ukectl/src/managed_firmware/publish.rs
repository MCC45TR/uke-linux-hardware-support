// SPDX-License-Identifier: MIT
// Additive firmware publication ported from Uke's publish.hpp.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fs::Permissions;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::images::verify_retained_family;
use super::profiles::{qualified_idle_source, Profile};
use super::storage::{component, present, require, Directory, MAXIMUM};

pub(super) type Family = BTreeMap<String, Vec<u8>>;
pub(super) type Families = [(&'static CStr, Family); 3];

const MAX_STAGE_FILE: usize = 24 * 1024 * 1024;

fn verified_name(name: &str) -> io::Result<CString> {
    require(component(name), "Invalid fixed firmware filename")?;
    Ok(CString::new(name).unwrap())
}

fn verify_family(dir: &Directory, family: &Family) -> io::Result<()> {
    for (name, bytes) in family {
        let name = verified_name(name)?;
        require(dir.read(&name, MAXIMUM)? == *bytes, "Existing versioned firmware differs; it was not replaced")?;
    }
    Ok(())
}

struct Stage<'a> {
    parent: &'a Directory,
    name: CString,
    directory: Directory,
    files: Vec<CString>,
    published: bool,
}

impl<'a> Stage<'a> {
    fn make(parent: &'a Directory) -> io::Result<Self> {
        let mut random = [0u8; 8];
        let count = unsafe { libc::getrandom(random.as_mut_ptr().cast(), random.len(), 0) };
        require(count == random.len() as isize, "Cannot create firmware stage name")?;
        let name = CString::new(format!(".uke-local-{}", u64::from_ne_bytes(random))).unwrap();
        parent.mkdir(&name).map_err(|_| io::Error::other("Cannot create protected firmware stage"))?;
        match parent.child(&name) {
            Ok(directory) => Ok(Self { parent, name, directory, files: Vec::new(), published: false }),
            Err(error) => {
                unsafe { libc::unlinkat(parent.raw(), name.as_ptr(), libc::AT_REMOVEDIR); }
                Err(error)
            }
        }
    }

    fn append(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        require(component(name) && (1..=MAX_STAGE_FILE).contains(&bytes.len()), "Invalid staged firmware file")?;
        let name = CString::new(name).unwrap();
        let mut out = self.directory.file(&name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
        self.files.push(name);
        let name = self.files.last().unwrap();
        out.write_all(bytes).map_err(|_| io::Error::other("Cannot stage local firmware"))?;
        out.set_permissions(Permissions::from_mode(0o644)).and_then(|()| out.sync_all())
            .map_err(|_| io::Error::other("Cannot sync local firmware"))?;
        require(self.directory.read(name, bytes.len())? == bytes, "Firmware stage readback differs")
    }

    fn publish(&mut self, kind: &CStr, family: &Family) -> io::Result<()> {
        self.directory.sync().map_err(|_| io::Error::other("Cannot sync firmware stage directory"))?;
        let raw = self.parent.raw();
        let result = unsafe {
            libc::syscall(libc::SYS_renameat2, raw, self.name.as_ptr(), raw, kind.as_ptr(), libc::RENAME_NOREPLACE)
        };
        if result < 0 {
            require(io::Error::last_os_error().kind() == io::ErrorKind::AlreadyExists, "Cannot publish versioned firmware")?;
            verify_family(&self.parent.child(kind)?, family)?;
        } else {
            self.published = true;
        }
        self.parent.sync().map_err(|_| io::Error::other("Cannot sync firmware parent"))?;
        verify_family(&self.parent.child(kind)?, family)
    }
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !self.published {
            for name in &self.files {
                unsafe { libc::unlinkat(self.directory.raw(), name.as_ptr(), 0); }
            }
            unsafe { libc::unlinkat(self.parent.raw(), self.name.as_ptr(), libc::AT_REMOVEDIR); }
        }
    }
}

fn publish_under(dir: &Directory, kind: &CStr, family: &Family) -> io::Result<()> {
    require(matches!(kind.to_bytes(), b"cdsp" | b"nanosic" | b"pogo-auth") && !family.is_empty(), "Invalid firmware family")?;
    match dir.child(kind) {
        Ok(existing) => return verify_family(&existing, family),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    let mut stage = Stage::make(dir)?;
    for (name, bytes) in family {
        stage.append(name, bytes)?;
    }
    stage.publish(kind, family)
}

pub(super) fn publish_family(parent: &Path, kind: &CStr, family: &Family) -> io::Result<()> {
    require(matches!(kind.to_bytes(), b"cdsp" | b"nanosic" | b"pogo-auth") && !family.is_empty(), "Invalid firmware family")?;
    publish_under(&Directory::open(parent, true)?, kind, family)
}

pub(super) fn prepare_managed(
    profile: &Profile, current: &str, root: &Path, families: &Families, idle: impl Fn() -> io::Result<()>, verify_only: bool,
) -> io::Result<bool> {
    let parent = root.join(&profile.release).join("qcom/uke");
    let mut missing = Vec::new();
    for (kind, files) in families {
        let name = kind.to_str().map_err(|_| io::Error::other("Invalid firmware family"))?;
        if present(&parent.join(name))? {
            let directory = Directory::open(&parent.join(name), false)?;
            if verify_family(&directory, files).is_err() {
                verify_retained_family(&directory, kind)?;
            }
        } else {
            missing.push((kind, files));
        }
    }
    if missing.is_empty() { return Ok(false); }
    require(!verify_only, "Managed kernel firmware is incomplete")?;
    let running = profile.release == current;
    if running {
        require(qualified_idle_source(profile), "Current-kernel additions require an exact qualified source")?;
        idle()?;
    }
    for (kind, files) in missing {
        if running { idle()?; }
        publish_family(&parent, kind, files)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let mut template = *b"/tmp/uke-firmware-fixture.XXXXXX\0";
            assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
            Self(CStr::from_bytes_with_nul(&template).unwrap().to_str().unwrap().into())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn publishes_once_and_refuses_conflicts_and_symlinks() {
        let scratch = Scratch::new();
        let root = Directory::fixture(&scratch.0).unwrap();
        let family = Family::from([("firmware.bin".into(), vec![1, 2, 3])]);
        publish_under(&root, c"cdsp", &family).unwrap();
        publish_under(&root, c"cdsp", &family).unwrap();
        let conflict = Family::from([("firmware.bin".into(), vec![4, 5])]);
        assert!(publish_under(&root, c"cdsp", &conflict).is_err());
        assert_eq!(fs::read(scratch.0.join("cdsp/firmware.bin")).unwrap(), [1, 2, 3]);
        symlink(scratch.0.join("cdsp"), scratch.0.join("nanosic")).unwrap();
        assert!(publish_under(&root, c"nanosic", &family).is_err());
    }

    #[test]
    fn removes_only_its_own_unpublished_staging_directory() {
        let scratch = Scratch::new();
        let root = Directory::fixture(&scratch.0).unwrap();
        let family = Family::from([("allowed.bin".into(), vec![1]), ("z/unsafe".into(), vec![2])]);
        assert!(publish_under(&root, c"cdsp", &family).is_err());
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
    }
}
