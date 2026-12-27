// SPDX-License-Identifier: MIT
// Preserve the accepted slot through verified inactive and in-place writes.

use std::ffi::CStr;
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt};
use std::ptr;

use crate::install_profile::stored::Directory;

use super::boot_image::{BOOT_CAPACITY, HEADER_PAGE};
use super::transaction::require;

type Result<T> = std::result::Result<T, &'static str>;

pub(super) struct CriticalSignals(libc::sigset_t, std::marker::PhantomData<std::rc::Rc<()>>);

impl CriticalSignals {
    pub(super) fn block() -> Result<Self> {
        let mut mask = unsafe { std::mem::zeroed() };
        let mut previous = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut mask);
            for signal in [
                libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT, libc::SIGALRM,
                libc::SIGUSR1, libc::SIGUSR2, libc::SIGPIPE, libc::SIGTSTP, libc::SIGTTIN, libc::SIGTTOU,
            ] {
                libc::sigaddset(&mut mask, signal);
            }
            require(libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous) == 0,
                "Cannot protect the boot write from asynchronous termination")?;
        }
        Ok(Self(previous, std::marker::PhantomData))
    }
}

impl Drop for CriticalSignals {
    fn drop(&mut self) {
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.0, ptr::null_mut()); }
    }
}

pub(super) fn matches(file: &File, expected: &[u8]) -> io::Result<bool> {
    matches_at(file, expected, 0)
}

fn matches_at(file: &File, expected: &[u8], mut offset: u64) -> io::Result<bool> {
    let mut block = [0u8; 65_536];
    for wanted in expected.chunks(block.len()) {
        let observation = &mut block[..wanted.len()];
        file.read_exact_at(observation, offset)?;
        if observation != wanted {
            return Ok(false);
        }
        offset += wanted.len() as u64;
    }
    Ok(true)
}

fn write_synced(file: &File, value: &[u8]) -> io::Result<()> {
    file.write_all_at(value, 0)?;
    file.sync_all()
}

fn inactive_with(
    target: &File, accepted: &File, next: &[u8], baseline: &[u8], aligned_header: bool,
    write: impl FnOnce(&File, &[u8]) -> io::Result<()>,
) -> Result<bool> {
    require(matches(accepted, baseline).unwrap_or(false), "Accepted boot slot changed before inactive write")?;
    if matches(target, next).map_err(|_| "Incomplete file or block read")? {
        return Ok(false);
    }
    // A trial and its ordinary wrapper can share the exact signed payload.
    // Read back the whole destination after either write.
    let changed = if aligned_header && next.len() > HEADER_PAGE
        && matches_at(target, &next[HEADER_PAGE..], HEADER_PAGE as u64).unwrap_or(false)
    {
        &next[..HEADER_PAGE]
    } else {
        next
    };
    crate::plymouth::events::writing();
    let written = write(target, changed).is_ok() && {
        crate::plymouth::events::kernel("verify");
        matches(target, next).unwrap_or(false)
    };
    if !written {
        require(matches(accepted, baseline).unwrap_or(false), "Accepted slot changed during a failed inactive write; use recovery")?;
        return Err("Inactive boot write failed; verified accepted slot retained without selecting the candidate");
    }
    require(matches(accepted, baseline).unwrap_or(false), "Accepted slot changed during inactive write; candidate was not selected")?;
    Ok(true)
}

pub(crate) fn replace_inactive(target: &File, accepted: &File, next: &[u8], baseline: &[u8]) -> Result<bool> {
    require(next.len() == BOOT_CAPACITY && baseline.len() == BOOT_CAPACITY, "A/B boot image size differs")?;
    let target_id = target.metadata().map_err(|_| "Cannot verify A/B device identities")?;
    let accepted_id = accepted.metadata().map_err(|_| "Cannot verify A/B device identities")?;
    require(target_id.file_type().is_block_device() && accepted_id.file_type().is_block_device()
        && target_id.rdev() != accepted_id.rdev(), "Inactive and accepted boot devices must differ")?;
    let _signals = CriticalSignals::block()?;
    inactive_with(target, accepted, next, baseline, crate::block::write_aligned(target, HEADER_PAGE), write_synced)
}

pub(super) fn retain_backup(directory: &Directory, name: &CStr, original: &[u8]) -> io::Result<()> {
    let backup = match directory.optional_file(name, libc::O_RDONLY)? {
        Some(backup) => backup,
        None => {
            let pending = directory.temporary(".boot-backup-")?;
            pending.file().write_all(original)?;
            match pending.commit_once(name) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
            directory.file(name, libc::O_RDONLY)?
        }
    };
    if backup.metadata()?.len() != original.len() as u64 || !matches(&backup, original)? {
        return Err(io::Error::other("Backup readback failed"));
    }
    Ok(())
}

fn replace_with(
    target: &File, next: &[u8], backup: &Directory, name: &CStr,
    mut write: impl FnMut(&File, &[u8]) -> io::Result<()>,
) -> Result<bool> {
    let mut original = vec![0; next.len()];
    target.read_exact_at(&mut original, 0).map_err(|_| "Incomplete file or block read")?;
    if original == next {
        return Ok(false);
    }
    retain_backup(backup, name, &original).map_err(|_| "Backup readback failed")?;
    if write(target, next).is_ok() && matches(target, next).unwrap_or(false) {
        return Ok(true);
    }
    if write(target, &original).is_err() || !matches(target, &original).unwrap_or(false) {
        return Err("Boot write AND rollback failed; retain backup and use recovery before rebooting");
    }
    Err("Boot update failed; original boot bytes restored and synced")
}

pub(crate) fn replace_in_place(target: &File, next: &[u8], backup: &Directory, name: &CStr) -> Result<bool> {
    require(next.len() == BOOT_CAPACITY, "A/B boot image size differs")?;
    let identity = target.metadata().map_err(|_| "Cannot verify A/B device identities")?;
    require(identity.file_type().is_block_device(), "Boot partition identity/capacity differs")?;
    let _signals = CriticalSignals::block()?;
    replace_with(target, next, backup, name, write_synced)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::fs::OpenOptions;

    fn fixture(root: &Scratch, name: &str, data: &[u8]) -> File {
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(root.0.join(name)).unwrap();
        write_synced(&file, data).unwrap();
        file
    }

    #[test]
    fn leaves_the_accepted_slot_intact_after_partial_inactive_write() {
        let root = Scratch::new();
        let accepted = fixture(&root, "accepted", b"aaaa");
        let target = fixture(&root, "target", b"bbbb");
        assert!(inactive_with(&target, &accepted, b"cccc", b"xxxx", false, write_synced).is_err());
        assert!(matches(&target, b"bbbb").unwrap());
        let partial = |file: &File, _: &[u8]| {
            write_synced(file, b"cc")?;
            Err(io::Error::other("synthetic media failure"))
        };
        assert!(inactive_with(&target, &accepted, b"cccc", b"aaaa", false, partial).is_err());
        assert!(matches(&accepted, b"aaaa").unwrap());
        assert!(inactive_with(&target, &accepted, b"cccc", b"aaaa", false, write_synced).unwrap());
        assert!(!inactive_with(&target, &accepted, b"cccc", b"aaaa", false, write_synced).unwrap());
        assert!(replace_inactive(&target, &accepted, b"cccc", b"aaaa").is_err());
    }

    #[test]
    fn writes_only_the_header_for_identical_payloads_and_reads_back_the_whole_image() {
        let root = Scratch::new();
        let baseline = vec![b'a'; HEADER_PAGE + 65_537];
        let accepted = fixture(&root, "accepted", &baseline);
        let target = fixture(&root, "candidate", &baseline);
        let mut ordinary = baseline.clone();
        ordinary[44..59].fill(b'b');

        assert!(inactive_with(&target, &accepted, &ordinary, &baseline, true, |file, bytes| {
            assert_eq!(bytes.len(), HEADER_PAGE);
            write_synced(file, &bytes[..50])?;
            Err(io::Error::other("synthetic torn header write"))
        }).is_err());
        assert!(matches(&accepted, &baseline).unwrap());
        assert!(!matches(&target, &ordinary).unwrap());
        assert!(inactive_with(&target, &accepted, &ordinary, &baseline, true, |file, bytes| {
            assert_eq!(bytes.len(), HEADER_PAGE);
            write_synced(file, bytes)
        }).unwrap());
        assert!(!inactive_with(&target, &accepted, &ordinary, &baseline, true, |_, _| {
            panic!("verified image should be left in place")
        }).unwrap());

        let last = ordinary.len() - 1;
        ordinary[44] = b'c';
        assert!(inactive_with(&target, &accepted, &ordinary, &baseline, true, |file, bytes| {
            assert_eq!(bytes.len(), HEADER_PAGE);
            write_synced(file, bytes)?;
            file.write_all_at(b"!", last as u64)?;
            file.sync_all()
        }).is_err());
        assert!(matches(&accepted, &baseline).unwrap());
        assert!(inactive_with(&target, &accepted, &ordinary, &baseline, false, |file, bytes| {
            assert_eq!(bytes.len(), ordinary.len());
            write_synced(file, bytes)
        }).unwrap());
        ordinary[last] = b'c';
        assert!(inactive_with(&target, &accepted, &ordinary, &baseline, true, |file, bytes| {
            assert_eq!(bytes.len(), ordinary.len());
            write_synced(file, bytes)
        }).unwrap());
        assert!(matches(&accepted, &baseline).unwrap());
        assert!(matches(&target, &ordinary).unwrap());
    }

    #[test]
    fn restores_synced_in_place_bytes_and_preserves_preexisting_backup() {
        let root = Scratch::new();
        let target = fixture(&root, "active", b"good");
        let backup = root.directory();
        let mut first = true;
        let interrupted = |file: &File, bytes: &[u8]| {
            if std::mem::take(&mut first) {
                write_synced(file, &bytes[..2])?;
                return Err(io::Error::other("synthetic partial write"));
            }
            write_synced(file, bytes)
        };
        let name = c"baseline.img";
        assert!(replace_with(&target, b"new!", &backup, name, interrupted).is_err());
        assert!(matches(&target, b"good").unwrap());
        assert!(replace_with(&target, b"new!", &backup, name, write_synced).unwrap());
        assert!(replace_with(&target, b"bad!", &backup, name, write_synced).is_err());
        assert!(matches(&target, b"new!").unwrap());
        assert!(matches(&backup.file(name, libc::O_RDONLY).unwrap(), b"good").unwrap());
    }
}
