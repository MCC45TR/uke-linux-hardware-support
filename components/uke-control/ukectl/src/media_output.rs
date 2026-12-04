// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsStr};
use std::fs::{self, File};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub(crate) struct Recording { temporary: PathBuf, destination: PathBuf, pub file: File }

impl Recording {
    pub(crate) fn open(destination: &Path, temporary_name: &str) -> Result<Self, String> {
        Self::open_with_extension(destination, temporary_name, "mkv")
    }

    pub(crate) fn open_with_extension(destination: &Path, temporary_name: &str, extension: &str) -> Result<Self, String> {
        let output_error = || format!("Choose a new .{extension} output file");
        if destination.extension() != Some(OsStr::new(extension)) { return Err(output_error()); }
        let directory = destination.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let directory = directory.canonicalize().map_err(|_| "Could not open the selected recording directory")?;
        let filename = destination.file_name().ok_or_else(output_error)?;
        let destination = directory.join(filename);
        match fs::symlink_metadata(&destination) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            _ => return Err(output_error()),
        }
        let mut temporary = directory.join(temporary_name).into_os_string().into_encoded_bytes();
        if temporary.contains(&0) { return Err("Invalid recording directory".into()); }
        temporary.push(0);
        let fd = unsafe { libc::mkostemp(temporary.as_mut_ptr().cast(), libc::O_CLOEXEC) };
        if fd < 0 { return Err("Could not create the recording in the selected directory".into()); }
        let path = unsafe { CStr::from_ptr(temporary.as_ptr().cast()) }.to_bytes();
        let file = unsafe { File::from_raw_fd(fd) };
        Ok(Self { temporary: PathBuf::from(OsStr::from_bytes(path)), destination, file })
    }

    pub(crate) fn publish(&self, minimum_bytes: u64) -> Result<(), String> {
        if self.file.metadata().map_err(|_| "Cannot verify the recording")?.len() < minimum_bytes {
            return Err("The recording contains no verified video payload".into());
        }
        self.file.sync_all().map_err(|_| "Cannot synchronize the recording")?;
        fs::hard_link(&self.temporary, &self.destination).map_err(|_| "Cannot publish the recording without replacing an existing file")?;
        let directory = self.destination.parent().ok_or("Recording destination lost its directory")?;
        File::open(directory).and_then(|dir| dir.sync_all()).map_err(|_| "Cannot synchronize the recording directory")?;
        println!("{}", self.destination.display());
        Ok(())
    }
}

impl Drop for Recording {
    fn drop(&mut self) { let _ = fs::remove_file(&self.temporary); }
}
