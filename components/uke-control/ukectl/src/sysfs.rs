// SPDX-License-Identifier: MIT

use serde_json::{Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub struct Sysfs {
    root: PathBuf,
}

pub(crate) struct DriverControl {
    file: File,
}

impl DriverControl {
    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        const UNTRUSTED: &str = "UNTRUSTED_DRIVER_CONTROL";
        let file = OpenOptions::new().read(true).write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).map_err(|_| UNTRUSTED)?;
        let metadata = file.metadata().map_err(|_| UNTRUSTED)?;
        let mut format = std::mem::MaybeUninit::<libc::statfs>::uninit();
        // fstatfs initializes the structure on success.
        if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0
            || unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
            || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
        {
            return Err(UNTRUSTED.into());
        }
        Ok(Self { file })
    }

    pub(crate) fn identity(&self) -> io::Result<(u64, u64)> {
        let held = self.file.metadata()?;
        Ok((held.dev(), held.ino()))
    }

    pub(crate) fn matches(&self, path: &Path) -> bool {
        matches!((self.identity(), fs::symlink_metadata(path)),
            (Ok(held), Ok(fresh)) if fresh.is_file() && held == (fresh.dev(), fresh.ino()))
    }

    pub(crate) fn read(&mut self) -> Result<String, String> {
        const READBACK: &str = "DRIVER_READBACK_FAILED";
        self.file.seek(SeekFrom::Start(0)).map_err(|_| READBACK)?;
        let mut observed = String::new();
        (&mut self.file).take(64).read_to_string(&mut observed).map_err(|_| READBACK)?;
        if observed.is_empty() || observed.len() == 64 {
            return Err(READBACK.into());
        }
        Ok(observed.trim_end_matches('\n').to_owned())
    }

    pub(crate) fn write(&mut self, requested: &str) -> Result<(), String> {
        self.file.seek(SeekFrom::Start(0)).map_err(|_| "DRIVER_WRITE_FAILED: cannot rewind control")?;
        let input = format!("{requested}\n");
        loop {
            match self.file.write(input.as_bytes()) {
                Ok(count) if count == input.len() => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("DRIVER_WRITE_FAILED: {error}")),
                Ok(_) => return Err("DRIVER_WRITE_FAILED: incomplete sysfs write".into()),
            }
        }
        if self.read()? != requested {
            return Err("DRIVER_POLICY_MISMATCH".into());
        }
        Ok(())
    }
}

pub fn write_control(path: &Path, requested: &str) -> Result<(), String> {
    DriverControl::open(path)?.write(requested)
}

impl Sysfs {
    pub fn new(root: &Path) -> Result<Self, String> {
        let root = fs::canonicalize(root).map_err(|error| error.to_string())?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve(&self, path: &Path) -> Option<PathBuf> {
        fs::canonicalize(path).ok().filter(|target| target.starts_with(&self.root))
    }

    pub fn entries(&self, directory: &Path) -> Result<Vec<PathBuf>, String> {
        let Some(directory) = self.resolve(directory) else {
            return Ok(Vec::new());
        };
        const UNREADABLE: &str = "Sysfs inventory directory could not be read";
        let mut entries = Vec::new();
        for entry in fs::read_dir(directory).map_err(|_| UNREADABLE)? {
            if entries.len() == 256 {
                return Err("Sysfs inventory exceeds 256 class objects".into());
            }
            entries.push(entry.map_err(|_| UNREADABLE)?.path());
        }
        entries.sort_unstable();
        Ok(entries)
    }

    pub fn attribute(&self, path: &Path) -> Result<Option<String>, String> {
        let Some(mut bytes) = self.attribute_bytes(path)? else {
            return Ok(None);
        };
        while matches!(bytes.last(), Some(b'\n' | b'\0')) {
            bytes.pop();
        }
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn attribute_bytes(&self, path: &Path) -> Result<Option<Vec<u8>>, String> {
        match self.attribute_bytes_with_error(path) {
            Ok(value) => Ok(value),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(error.to_string()),
            Err(_) => Ok(None),
        }
    }

    pub(crate) fn attribute_bytes_with_error(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        let Some(path) = self.resolve(path) else {
            return Ok(None);
        };
        if !path.is_file() {
            return Ok(None);
        }
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
        if !matches!(file.metadata(), Ok(info) if info.is_file()) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Sysfs attribute exceeds 4096 bytes"));
        }
        Ok(Some(bytes))
    }

    pub fn driver(&self, path: &Path) -> Option<String> {
        let driver = self.resolve(&path.join("driver"))
            .or_else(|| self.resolve(&path.join("device/driver")))?;
        Some(driver.file_name()?.to_string_lossy().into_owned())
    }

    pub fn object(&self, path: &Path, fields: &[&str]) -> Result<Value, String> {
        let mut result = Map::new();
        let name = path.file_name().ok_or("Sysfs object has no name")?;
        result.insert("name".into(), Value::String(name.to_string_lossy().into_owned()));
        result.insert("driver".into(), self.driver(path).map_or(Value::Null, Value::String));
        for &field in fields {
            let value = self.attribute(&path.join(field))?.map_or(Value::Null, Value::String);
            let key = if field == "name" { "device_name" } else { field };
            result.insert(key.into(), value);
        }
        Ok(Value::Object(result))
    }

    pub fn objects(
        &self,
        directory: &str,
        fields: &[&str],
        include: impl Fn(&Path) -> bool,
    ) -> Result<Vec<Value>, String> {
        self.entries(&self.root.join(directory))?
            .into_iter()
            .filter(|path| self.resolve(path).is_some() && include(path))
            .map(|path| self.object(&path, fields))
            .collect()
    }
}
