// SPDX-License-Identifier: MIT

use std::ffi::OsStr;
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

pub fn replace(path: &Path, contents: &[u8], template: &str, require_sync: bool) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temporary = parent.join(template).as_os_str().as_bytes().to_vec();
    if temporary.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    temporary.push(0);
    // mkostemp chooses a unique file in the destination directory with mode 0600.
    let fd = unsafe { libc::mkostemp(temporary.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let temporary = Path::new(OsStr::from_bytes(&temporary[..temporary.len() - 1]));
    let mut file = unsafe { File::from_raw_fd(fd) };
    let result = (|| {
        file.set_permissions(Permissions::from_mode(0o600))?;
        file.write_all(contents)?;
        let synced = file.sync_all();
        if require_sync {
            synced?;
        }
        fs::rename(temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}
