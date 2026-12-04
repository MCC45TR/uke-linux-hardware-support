// SPDX-License-Identifier: MIT

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

pub const DIRECTORY: &str = "/var/lib/uke-control";

struct StrictJson { depth: u8, maximum: u8 }

impl<'de> DeserializeSeed<'de> for StrictJson {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, parser: D) -> Result<Value, D::Error> {
        if self.depth >= self.maximum { return Err(de::Error::custom("JSON nesting exceeds bounds")); }
        parser.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for StrictJson {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result { formatter.write_str("a JSON value") }
    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> { Ok(value.into()) }
    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> { Ok(value.into()) }
    fn visit_unit<E: de::Error>(self) -> Result<Value, E> { Ok(Value::Null) }

    fn visit_seq<A: SeqAccess<'de>>(self, mut values: A) -> Result<Value, A::Error> {
        let mut result = Vec::new();
        while let Some(value) = values.next_element_seed(Self { depth: self.depth + 1, maximum: self.maximum })? {
            result.push(value);
        }
        Ok(result.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut values: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        while let Some(key) = values.next_key::<String>()? {
            let value = values.next_value_seed(Self { depth: self.depth + 1, maximum: self.maximum })?;
            if object.insert(key, value).is_some() { return Err(de::Error::custom("duplicate JSON key")); }
        }
        Ok(object.into())
    }
}

pub(crate) fn strict_json(text: &[u8], maximum: u8) -> Result<Value, serde_json::Error> {
    let mut parser = serde_json::Deserializer::from_slice(text);
    let value = StrictJson { depth: 0, maximum }.deserialize(&mut parser)?;
    parser.end()?;
    Ok(value)
}

pub fn require_root() -> Result<(), String> {
    // geteuid has no pointer arguments and cannot fail on Linux.
    if unsafe { libc::geteuid() } != 0 {
        return Err("This setting requires root; use sudo uke-control".into());
    }
    Ok(())
}

pub fn private_directory(path: &Path) -> Result<File, String> {
    if let Err(error) = DirBuilder::new().mode(0o700).create(path) {
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(format!("Cannot create state directory: {}: {error}", path.display()));
        }
    }
    let open = || -> io::Result<File> {
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)?;
        let attrs = directory.metadata()?;
        if attrs.uid() != 0 || attrs.mode() & 0o022 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(directory)
    };
    let directory = open().map_err(|_| format!("Untrusted state directory: {}", path.display()))?;
    directory
        .set_permissions(Permissions::from_mode(0o700))
        .map_err(|_| "Cannot protect state directory")?;
    Ok(directory)
}

pub fn lock(state: &Path, wait: bool) -> Result<File, String> {
    named_lock(state, "lock", wait)
}

pub fn named_lock(state: &Path, name: &str, wait: bool) -> Result<File, String> {
    require_root()?;
    private_directory(state)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(state.join(name))
        .map_err(|_| "Untrusted manager lock")?;
    let attrs = lock.metadata().map_err(|_| "Untrusted manager lock")?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.nlink() != 1 || attrs.mode() & 0o777 != 0o600 {
        return Err("Untrusted manager lock".into());
    }
    let operation = libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB };
    loop {
        // The lock descriptor stays open for the returned File's lifetime.
        if unsafe { libc::flock(lock.as_raw_fd(), operation) } == 0 {
            break;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err("Another uke-control operation is running".into());
        }
    }
    // A direct helper inherits the open file description and keeps exclusion
    // if the calling service exits while that helper is still writing.
    if unsafe { libc::fcntl(lock.as_raw_fd(), libc::F_SETFD, 0) } < 0 {
        return Err("Cannot share manager lock with startup helpers".into());
    }
    Ok(lock)
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut name = OsString::from(path.as_os_str());
    name.push(".new");
    let temporary = Path::new(&name);
    let create = || {
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(temporary)
    };
    let mut file = match create() {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            fs::remove_file(temporary).map_err(|_| "Cannot remove interrupted temporary file")?;
            create()
        }
        result => result,
    }
    .map_err(|_| "Cannot create private file")?;
    file.write_all(bytes).map_err(|_| "Write failed")?;
    file.sync_all().map_err(|_| "Cannot sync private file")?;
    fs::rename(temporary, path).map_err(|_| "Cannot commit private file")?;
    let parent = path.parent().expect("a managed state file has a parent directory");
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY)
        .open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|_| "Cannot sync state directory".into())
}

pub fn open_private(path: &Path, mask: u32) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let attrs = file.metadata()?;
    if !attrs.is_file() || attrs.uid() != 0 || attrs.nlink() != 1 || attrs.mode() & mask != 0o600 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(file)
}

pub fn partition_snapshot_matches(path: &Path, bytes: &[u8]) -> bool {
    let Ok(mut file) = open_private(path, 0o7777) else {
        return false;
    };
    if !matches!(file.metadata(), Ok(attrs) if attrs.len() == bytes.len() as u64) {
        return false;
    }
    let mut buffer = [0; 4096];
    for part in bytes.chunks(buffer.len()) {
        let read = &mut buffer[..part.len()];
        if file.read_exact(read).is_err() || &*read != part {
            return false;
        }
    }
    loop {
        match file.read(&mut buffer[..1]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return matches!(result, Ok(0)),
        }
    }
}

pub fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut value = Vec::new();
    File::open(path)?.take(limit).read_to_end(&mut value)?;
    Ok(value)
}

pub fn decimal(input: &str) -> Result<u64, String> {
    if input.is_empty() || !input.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("Expected an unsigned integer".into());
    }
    input.parse().map_err(|_| "Expected an unsigned integer".into())
}
