// SPDX-License-Identifier: MIT
// Keep the outgoing RPM's executable available through its postun scriptlet.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, Metadata};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

use super::MODULE;

const LIBEXEC: &str = "/usr/libexec";
const STAGING: &str = ".uke-control-motion-erase";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn expected_file(path: &Path, owner: u32) -> io::Result<Metadata> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o022 != 0
        || metadata.mode() & 0o100 == 0
    {
        return Err(io::Error::other("unsafe Motion policy executable"));
    }
    Ok(metadata)
}

fn same_file(first: &Metadata, second: &Metadata) -> bool {
    (first.dev(), first.ino()) == (second.dev(), second.ino())
}

fn directory(path: &Path, owner: u32, mode: u32) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o7777 != mode {
        return Err(io::Error::other("unsafe Motion policy erase directory"));
    }
    Ok(())
}

fn pending(path: &Path) -> PathBuf {
    path.join(format!("policy-{VERSION}"))
}

struct Workspace(PathBuf);

impl Workspace {
    fn new(path: &Path) -> io::Result<Self> {
        let mut template = path.join("prepare.XXXXXXXX").into_os_string().into_vec();
        template.push(0);
        if unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        template.pop();
        Ok(Self(OsString::from_vec(template).into()))
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stage_at(source: &Path, root: &Path, owner: u32) -> io::Result<()> {
    let source_file = expected_file(source, owner)?;
    match DirBuilder::new().mode(0o700).create(root) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    directory(root, owner, 0o700)?;
    let target = pending(root);
    match expected_file(&target, owner) {
        Ok(existing) if same_file(&source_file, &existing) => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let work = Workspace::new(root)?;
    let link = work.0.join("staged");
    fs::hard_link(source, &link)?;
    if !same_file(&source_file, &expected_file(&link, owner)?) {
        return Err(io::Error::other("outgoing Motion policy executable changed"));
    }
    fs::rename(link, target)
}

fn finish_at(
    root: &Path,
    owner: u32,
    running: &Metadata,
    payload: &Path,
    remove: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    directory(root, owner, 0o700)?;
    let target = pending(root);
    if !same_file(running, &expected_file(&target, owner)?) {
        return Err(io::Error::other("staged Motion policy executable changed"));
    }
    match payload.metadata() {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => remove()?,
        Err(error) => return Err(error),
    }
    if !same_file(running, &expected_file(&target, owner)?) {
        return Err(io::Error::other("staged Motion policy executable changed during cleanup"));
    }
    fs::remove_file(target)?;
    let _ = fs::remove_dir(root);
    Ok(())
}

fn privileges() -> io::Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "root required"));
    }
    let parent = Path::new(LIBEXEC).symlink_metadata()?;
    if !parent.is_dir() || parent.uid() != 0 || parent.mode() & 0o022 != 0 {
        return Err(io::Error::other("unsafe libexec directory"));
    }
    Ok(())
}

pub(super) fn stage() -> io::Result<()> {
    privileges()?;
    let libexec = Path::new(LIBEXEC);
    let source = libexec.join(format!("uke-control/motion-policy-erase-{VERSION}"));
    if !same_file(&fs::metadata("/proc/self/exe")?, &expected_file(&source, 0)?) {
        return Err(io::Error::other("Motion policy erase must use the outgoing executable"));
    }
    stage_at(&source, &libexec.join(STAGING), 0)
}

pub(super) fn finish(remove: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    privileges()?;
    let policy = Path::new("/usr/share/selinux/packages").join(format!("{MODULE}.cil"));
    finish_at(&Path::new(LIBEXEC).join(STAGING), 0, &fs::metadata("/proc/self/exe")?, &policy, remove)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn outgoing_program_survives_payload_removal_and_failed_policy_cleanup() {
        let work = Workspace::new(&std::env::temp_dir()).unwrap();
        let owner = unsafe { libc::geteuid() };
        let source = work.0.join("motion-policy");
        let state = work.0.join(STAGING);
        let payload = work.0.join("uke_control_motion.cil");
        fs::write(&source, b"executable").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&payload, b"policy").unwrap();

        stage_at(&source, &state, owner).unwrap();
        stage_at(&source, &state, owner).unwrap();
        let running = expected_file(&source, owner).unwrap();
        let removed = Cell::new(false);
        let remove = || {
            removed.set(true);
            Ok(())
        };
        finish_at(&state, owner, &running, &payload, remove).unwrap();
        assert!(!removed.get());
        assert!(!state.exists());

        stage_at(&source, &state, owner).unwrap();
        fs::remove_file(source).unwrap();
        fs::remove_file(&payload).unwrap();
        assert!(finish_at(&state, owner, &running, &payload, || Err(io::Error::other("failed"))).is_err());
        assert!(pending(&state).is_file());
        finish_at(&state, owner, &running, &payload, remove).unwrap();
        assert!(removed.get());
        assert!(!state.exists());
    }
}
