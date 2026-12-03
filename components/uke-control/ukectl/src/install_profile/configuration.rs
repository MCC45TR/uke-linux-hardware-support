// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs::{File, Metadata, Permissions};
use std::io::{self, Seek, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::ptr;

use super::stored::{bounded_read, ConfigurationLock, Directory};

const FSTAB: &CStr = c"fstab";
const ADJTIME: &CStr = c"adjtime";
const FSTAB_LIMIT: u64 = 1024 * 1024;
const LEGACY_PERSIST: &[u8] = b"PARTLABEL=persist /mnt/vendor/persist ext4 ro,noload,nodev,nosuid,noexec,nofail,x-systemd.device-timeout=10s 0 0";
const LABELED_PERSIST: &[u8] = b"PARTLABEL=persist /mnt/vendor/persist ext4 ro,noload,nodev,nosuid,noexec,context=system_u:object_r:var_lib_t:s0,nofail,x-systemd.device-timeout=10s 0 0";
const JOURNAL_POLICY: &CStr = c"journal-nocow.conf";
const JOURNAL_TARGET: &CStr = c"/usr/share/senemos/boot/uke/journal-nocow-disabled.conf";

fn named_file_matches(directory: &Directory, name: &CStr, original: &Metadata) -> io::Result<bool> {
    let mut named = MaybeUninit::<libc::stat>::uninit();
    if unsafe { libc::fstatat(directory.raw_fd(), name.as_ptr(), named.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let named = unsafe { named.assume_init() };
    Ok(named.st_dev == original.dev() && named.st_ino == original.ino() && named.st_nlink == 1)
}

fn file_unchanged(original: &Metadata, current: &Metadata) -> bool {
    current.dev() == original.dev()
        && current.ino() == original.ino()
        && current.nlink() == 1
        && current.len() == original.len()
        && current.mtime() == original.mtime()
        && current.mtime_nsec() == original.mtime_nsec()
        && current.ctime() == original.ctime()
        && current.ctime_nsec() == original.ctime_nsec()
}

pub(super) fn repair_default_clock_config(etc: &Directory) -> io::Result<bool> {
    const INCOMPLETE: &[u8] = b"0.0 0 0.0\n0\n";
    let Some(file) = etc.optional_file(ADJTIME, libc::O_RDWR | libc::O_APPEND)? else {
        return Ok(false);
    };
    let _lock = ConfigurationLock::acquire(&file)?;
    let original = file.metadata()?;
    if original.len() != INCOMPLETE.len() as u64 || bounded_read(&file, INCOMPLETE.len() as u64)? != INCOMPLETE {
        return Ok(false);
    }
    if !file_unchanged(&original, &file.metadata()?) || !named_file_matches(etc, ADJTIME, &original)? {
        return Err(io::Error::other("Clock configuration changed during inspection"));
    }
    (&file).write_all(b"UTC\n")?;
    file.sync_all()?;
    Ok(true)
}

fn labeled_persist_view(input: &[u8]) -> Option<Vec<u8>> {
    let mut offset = 0;
    let mut matches = 0;
    let mut legacy = None;
    for line in input.split(|byte| *byte == b'\n') {
        let mut fields = line.split(|byte| byte.is_ascii_whitespace() || *byte == b'\x0b')
            .filter(|field| !field.is_empty());
        if let (Some(device), Some(mount)) = (fields.next(), fields.next()) {
            if device[0] != b'#' && (device == b"PARTLABEL=persist" || mount == b"/mnt/vendor/persist") {
                matches += 1;
                if line == LEGACY_PERSIST {
                    legacy = Some(offset);
                }
            }
        }
        offset += line.len() + 1;
    }
    let start = legacy.filter(|_| matches == 1)?;
    let mut output = input.to_vec();
    output.splice(start..start + LEGACY_PERSIST.len(), LABELED_PERSIST.iter().copied());
    Some(output)
}

fn xattr_size(length: libc::ssize_t) -> io::Result<usize> {
    if length < 0 {
        return Err(io::Error::last_os_error());
    }
    if length > 65536 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Oversized filesystem attribute"));
    }
    Ok(length as usize)
}

fn preserve_fstab_metadata(source: &File, output: &File, original: &Metadata) -> io::Result<()> {
    let from = source.as_raw_fd();
    let to = output.as_raw_fd();
    if unsafe { libc::fchown(to, original.uid(), original.gid()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    output.set_permissions(Permissions::from_mode(original.mode() & 0o7777))?;
    let length = xattr_size(unsafe { libc::flistxattr(from, ptr::null_mut(), 0) })?;
    let mut names = vec![0u8; length];
    if unsafe { libc::flistxattr(from, names.as_mut_ptr().cast(), length) } != length as libc::ssize_t {
        return Err(io::Error::other("Filesystem attributes changed"));
    }
    for bytes in names.split_inclusive(|byte| *byte == 0) {
        let name = CStr::from_bytes_with_nul(bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Malformed filesystem attribute list"))?;
        if name == c"security.ima" || name == c"security.evm" {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Signed filesystem configuration requires administrator review"));
        }
        let length = xattr_size(unsafe { libc::fgetxattr(from, name.as_ptr(), ptr::null_mut(), 0) })?;
        let mut value = vec![0u8; length];
        if unsafe { libc::fgetxattr(from, name.as_ptr(), value.as_mut_ptr().cast(), length) } != length as libc::ssize_t
            || unsafe { libc::fsetxattr(to, name.as_ptr(), value.as_ptr().cast(), length, 0) } != 0
        {
            return Err(io::Error::other("Cannot preserve filesystem configuration attributes"));
        }
    }
    Ok(())
}

pub(super) fn repair_persist_context(etc: &Directory, before_commit: impl FnOnce()) -> io::Result<bool> {
    let Some(source) = etc.optional_file(FSTAB, libc::O_RDONLY)? else {
        return Ok(false);
    };
    let _lock = ConfigurationLock::acquire(&source)?;
    let original = source.metadata()?;
    let input = bounded_read(&source, FSTAB_LIMIT)?;
    let Some(replacement) = labeled_persist_view(&input) else {
        return Ok(false);
    };
    let pending = etc.temporary(".uke-fstab-")?;
    pending.file().write_all(&replacement)?;
    preserve_fstab_metadata(&source, pending.file(), &original)?;
    pending.commit(FSTAB, || {
        before_commit();
        (&source).rewind()?;
        if !file_unchanged(&original, &source.metadata()?)
            || bounded_read(&source, FSTAB_LIMIT)? != input
            || !file_unchanged(&original, &source.metadata()?)
            || !named_file_matches(etc, FSTAB, &original)?
        {
            return Err(io::Error::other("Filesystem configuration changed; migration refused"));
        }
        Ok(())
    })?;
    Ok(true)
}

fn link_to(dir: &Directory, target: &CStr, name: &CStr) -> io::Result<bool> {
    if unsafe { libc::symlinkat(target.as_ptr(), dir.raw_fd(), name.as_ptr()) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::AlreadyExists { Ok(false) } else { Err(error) }
}

fn linked_to(dir: &Directory, name: &CStr, expected: &CStr) -> io::Result<bool> {
    let mut target = [0u8; 256];
    let length = unsafe { libc::readlinkat(dir.raw_fd(), name.as_ptr(), target.as_mut_ptr().cast(), target.len()) };
    if length < 0 {
        let error = io::Error::last_os_error();
        return match error.raw_os_error() {
            Some(libc::ENOENT | libc::EINVAL) => Ok(false),
            _ => Err(error),
        };
    }
    Ok(&target[..length as usize] == expected.to_bytes())
}

pub(super) fn mask_unit(directory: &Directory, unit: &CStr) -> io::Result<()> {
    if !link_to(directory, c"/dev/null", unit)? && !linked_to(directory, unit, c"/dev/null")? {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "Existing administrative unit override preserved; manual review required"));
    }
    directory.sync()
}

fn journal_nocow_unavailable(filesystem: libc::c_long) -> bool {
    const EXT4: libc::c_long = 0xef53;
    const XFS: libc::c_long = 0x5846_5342;
    const F2FS: libc::c_long = 0xf2f5_2010;
    matches!(filesystem, EXT4 | XFS | F2FS)
}

fn journal_policy(etc: &Directory, disable_nocow: bool) -> io::Result<()> {
    let Some(policies) = etc.child(c"tmpfiles.d", disable_nocow.then_some(0o755))? else {
        return Ok(());
    };
    if disable_nocow {
        if link_to(&policies, JOURNAL_TARGET, JOURNAL_POLICY)? {
            policies.sync()?;
        }
    } else if linked_to(&policies, JOURNAL_POLICY, JOURNAL_TARGET)? {
        if unsafe { libc::unlinkat(policies.raw_fd(), JOURNAL_POLICY.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
        policies.sync()?;
    }
    Ok(())
}

pub(super) fn reconcile_journal_policy(etc: &Directory) -> io::Result<()> {
    let journal = match Directory::open(Path::new("/var/log/journal"), false) {
        Ok(journal) => journal,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(journal.raw_fd(), filesystem.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    journal_policy(etc, journal_nocow_unavailable(unsafe { filesystem.assume_init() }.f_type))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn completes_only_the_incomplete_default_adjtime_in_place() {
        let root = Scratch::new();
        let etc = root.directory();
        let path = root.0.join("adjtime");
        assert!(!repair_default_clock_config(&etc).unwrap());
        fs::write(&path, b"0.0 0 0.0\n0\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
        let original = fs::metadata(&path).unwrap();
        let lock = File::open(&path).unwrap();
        let guard = ConfigurationLock::acquire(&lock).unwrap();
        assert!(repair_default_clock_config(&etc).is_err());
        drop(guard);
        assert!(repair_default_clock_config(&etc).unwrap());
        assert_eq!(fs::read(&path).unwrap(), b"0.0 0 0.0\n0\nUTC\n");
        assert!(!repair_default_clock_config(&etc).unwrap());
        let updated = fs::metadata(&path).unwrap();
        assert_eq!((original.ino(), original.mode()), (updated.ino(), updated.mode()));
        fs::write(&path, b"0.0 0 0.0\n0\nLOCAL\n").unwrap();
        assert!(!repair_default_clock_config(&etc).unwrap());
        fs::remove_file(&path).unwrap();
        symlink("outside", &path).unwrap();
        assert!(repair_default_clock_config(&etc).is_err());
    }

    #[test]
    fn migrates_only_the_legacy_persist_row_and_preserves_local_metadata() {
        let root = Scratch::new();
        let etc = root.directory();
        let path = root.0.join("fstab");
        let prefix: &[u8] = b"# retained byte \xff\nUUID=fedora / ext4 defaults 0 1\n";
        let original = [prefix, LEGACY_PERSIST, b"\n"].concat();
        let fixture = c"user.uke-fixture";
        let empty = c"user.uke-empty";
        assert!(!repair_persist_context(&etc, || {}).unwrap());
        fs::write(&path, &original).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
        let source = File::open(&path).unwrap();
        let before = source.metadata().unwrap();
        assert_eq!(unsafe { libc::fsetxattr(source.as_raw_fd(), fixture.as_ptr(), b"preserved".as_ptr().cast(), 9, 0) }, 0);
        assert_eq!(unsafe { libc::fsetxattr(source.as_raw_fd(), empty.as_ptr(), ptr::null(), 0, 0) }, 0);
        let guard = ConfigurationLock::acquire(&source).unwrap();
        assert!(repair_persist_context(&etc, || {}).is_err());
        let inherited = source.try_clone().unwrap();
        drop(guard);
        drop(source);
        assert!(repair_persist_context(&etc, || {}).unwrap());
        drop(inherited);
        assert_eq!(fs::read(&path).unwrap(), [prefix, LABELED_PERSIST, b"\n"].concat());
        assert!(!repair_persist_context(&etc, || {}).unwrap());
        let output = File::open(&path).unwrap();
        let after = output.metadata().unwrap();
        assert_eq!((after.uid(), after.gid(), after.mode()), (before.uid(), before.gid(), before.mode()));
        let mut value = [0u8; 9];
        assert_eq!(unsafe { libc::fgetxattr(output.as_raw_fd(), fixture.as_ptr(), value.as_mut_ptr().cast(), value.len()) }, 9);
        assert_eq!(&value, b"preserved");
        assert_eq!(unsafe { libc::fgetxattr(output.as_raw_fd(), empty.as_ptr(), ptr::null_mut(), 0) }, 0);

        let conflicting = [original.as_slice(), b"UUID=custom /mnt/vendor/persist ext4 ro 0 0\n"].concat();
        fs::write(&path, &conflicting).unwrap();
        assert!(!repair_persist_context(&etc, || {}).unwrap());
        assert_eq!(fs::read(&path).unwrap(), conflicting);
        fs::write(&path, &original).unwrap();
        let refused = repair_persist_context(&etc, || fs::write(&path, b"administrator edit\n").unwrap())
            .expect_err("concurrent administrator edit must abort migration");
        assert_eq!(refused.to_string(), "Filesystem configuration changed; migration refused");
        assert_eq!(fs::read(&path).unwrap(), b"administrator edit\n");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
        fs::rename(&path, root.0.join("outside")).unwrap();
        fs::hard_link(root.0.join("outside"), &path).unwrap();
        assert!(repair_persist_context(&etc, || {}).is_err());
    }

    #[test]
    fn preserves_administrator_unit_and_journal_rules() {
        let root = Scratch::new();
        let etc = root.directory();
        let service = root.0.join("installer.service");
        mask_unit(&etc, c"installer.service").unwrap();
        mask_unit(&etc, c"installer.service").unwrap();
        assert_eq!(fs::read_link(&service).unwrap(), Path::new("/dev/null"));
        fs::remove_file(&service).unwrap();
        fs::write(&service, b"administrator unit").unwrap();
        assert!(mask_unit(&etc, c"installer.service").is_err());
        assert_eq!(fs::read(&service).unwrap(), b"administrator unit");

        let rules = root.0.join("tmpfiles.d");
        let journal = rules.join("journal-nocow.conf");
        journal_policy(&etc, false).unwrap();
        assert!(!rules.exists());
        journal_policy(&etc, true).unwrap();
        assert_eq!(fs::read_link(&journal).unwrap(), Path::new("/usr/share/senemos/boot/uke/journal-nocow-disabled.conf"));
        journal_policy(&etc, false).unwrap();
        fs::write(&journal, b"administrator tmpfiles rule").unwrap();
        journal_policy(&etc, true).unwrap();
        journal_policy(&etc, false).unwrap();
        assert_eq!(fs::read(&journal).unwrap(), b"administrator tmpfiles rule");
        fs::remove_dir_all(&rules).unwrap();
        symlink(".", &rules).unwrap();
        assert!(journal_policy(&etc, true).is_err());
        for kind in [0xef53, 0x5846_5342, 0xf2f5_2010] {
            assert!(journal_nocow_unavailable(kind));
        }
        assert!(!journal_nocow_unavailable(0x9123_683e));
    }
}
