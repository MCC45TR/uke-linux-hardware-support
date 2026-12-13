// SPDX-License-Identifier: GPL-2.0-only
// Preserve the read-only input contract in Uke's uke-speaker-persist.hpp.

use std::ffi::CStr;
use std::fs::{File, Metadata, OpenOptions};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::calibration::{require, Calibration, PrivateBytes, Result};

const UNAVAILABLE: &str = "speaker calibration source unavailable";
const INVALID: &str = "invalid or inconsistent speaker calibration";

fn require_read_only(file: &File) -> Result<()> {
    let mut mount = MaybeUninit::<libc::statvfs>::uninit();
    let status = unsafe { libc::fstatvfs(file.as_raw_fd(), mount.as_mut_ptr()) };
    require(status == 0 && unsafe { mount.assume_init() }.f_flag & libc::ST_RDONLY != 0)
}

fn unchanged(before: &Metadata, after: &Metadata) -> bool {
    before.dev() == after.dev() && before.ino() == after.ino() && before.len() == after.len()
        && before.mtime() == after.mtime() && before.mtime_nsec() == after.mtime_nsec()
        && before.ctime() == after.ctime() && before.ctime_nsec() == after.ctime_nsec()
}

fn read_file<const N: usize>(directory: &File, name: &CStr, bytes: &mut PrivateBytes<N>) -> Result<usize> {
    let raw = unsafe {
        libc::openat(directory.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW)
    };
    require(raw >= 0).map_err(|_| UNAVAILABLE)?;
    let file = unsafe { File::from_raw_fd(raw) };
    let before = file.metadata().map_err(|_| INVALID)?;
    require(before.is_file() && (1..=N as u64).contains(&before.len()))?;
    require_read_only(&file)?;
    let length = before.len() as usize;
    file.read_exact_at(&mut bytes.0[..length], 0).map_err(|_| INVALID)?;
    let after = file.metadata().map_err(|_| INVALID)?;
    require(unchanged(&before, &after))?;
    require_read_only(&file)?;
    Ok(length)
}

pub(crate) fn read_calibration(path: &Path) -> Result<Calibration> {
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path).map_err(|_| UNAVAILABLE)?;
    require_read_only(&directory)?;
    let mut binary = PrivateBytes::<16>::default();
    let mut text = PrivateBytes::<2048>::default();
    let binary_length = read_file(&directory, c"fsalgo_rdc.bin", &mut binary)?;
    let text_length = read_file(&directory, c"fsalgo_rdc.txt", &mut text)?;
    Calibration::parse(&binary[..binary_length], &text[..text_length])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    #[test]
    fn refuses_writable_or_symlinked_calibration_sources() {
        let mut template = b"/tmp/uke-speaker-fixture-XXXXXX\0".to_vec();
        assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
        template.pop();
        let root = PathBuf::from(String::from_utf8(template).unwrap());
        let directory = root.join("audio");
        fs::create_dir(&directory).unwrap();
        let binary: Vec<_> = [4096u32, 8192, 12288, 16384].into_iter().flat_map(u32::to_le_bytes).collect();
        let text = b"CH[0] TL 4096 (1.000)\nCH[1] TR 8192 (2.000)\nCH[2] BL 12288 (3.000)\nCH[3] BR 16384 (4.000)\n";
        assert!(Calibration::parse(&binary, text).is_ok());
        fs::write(directory.join("fsalgo_rdc.bin"), binary).unwrap();
        fs::write(directory.join("fsalgo_rdc.txt"), text).unwrap();
        let alias = root.join("alias");
        symlink(&directory, &alias).unwrap();
        assert_eq!(read_calibration(&directory).err(), Some(INVALID));
        assert_eq!(read_calibration(&alias).err(), Some(UNAVAILABLE));
        fs::remove_dir_all(root).unwrap();
    }
}
