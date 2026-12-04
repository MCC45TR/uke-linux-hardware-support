// SPDX-License-Identifier: MIT

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

pub fn device() -> io::Result<PathBuf> {
    find_filter(Path::new("/sys"))
}

fn find_filter(sys: &Path) -> io::Result<PathBuf> {
    let driver = sys.join("bus/spi/drivers/nt36532-uke-touch");
    let mut selected = None;
    for entry in fs::read_dir(&driver)? {
        let entry = entry?;
        if !entry.file_name().as_encoded_bytes().starts_with(b"spi") {
            continue;
        }
        let Ok(device) = entry.path().canonicalize() else { continue };
        if !device.starts_with(sys.join("devices"))
            || device.join("driver").canonicalize().ok().as_ref() != Some(&driver)
        {
            continue;
        }
        let attribute = device.join("wet_touch_filter");
        if attribute.is_file() && selected.replace(attribute).is_some() {
            return Err(io::Error::new(ErrorKind::InvalidData, "multiple wet touch filters"));
        }
    }
    selected.ok_or_else(|| io::Error::new(ErrorKind::NotFound, "wet touch filter unavailable"))
}

pub fn read(path: &Path) -> io::Result<bool> {
    let mut value = String::new();
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?
        .take(8)
        .read_to_string(&mut value)?;
    match value.trim() {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(io::Error::new(ErrorKind::InvalidData, "invalid wet touch filter value")),
    }
}

pub fn apply(path: &Path, enabled: bool) -> io::Result<()> {
    if read(path).ok() == Some(enabled) {
        return Ok(());
    }
    OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?
        .write_all(if enabled { b"1\n" } else { b"0\n" })?;
    if read(path)? != enabled {
        return Err(io::Error::other("wet touch filter readback differs"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, DirBuilderExt};

    #[test]
    fn selects_only_one_owned_filter() -> io::Result<()> {
        let sys = std::env::temp_dir().join(format!("uke-qt-wet-touch-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&sys)?;
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _fixture = Fixture(sys.clone());
        let driver = sys.join("bus/spi/drivers/nt36532-uke-touch");
        let other = sys.join("bus/spi/drivers/another-driver");
        fs::create_dir_all(&driver)?;
        fs::create_dir_all(&other)?;
        let add = |name: &str, owner: &Path| -> io::Result<PathBuf> {
            let device = sys.join("devices").join(name);
            fs::create_dir_all(&device)?;
            symlink(owner, device.join("driver"))?;
            symlink(&device, driver.join(name))?;
            let filter = device.join("wet_touch_filter");
            fs::write(&filter, b"0\n")?;
            Ok(filter)
        };
        let filter = add("spi1.0", &driver)?;
        let _unowned = add("spi1.1", &other)?;
        assert_eq!(find_filter(&sys)?, filter);
        assert!(!read(&filter)?);
        apply(&filter, true)?;
        assert!(read(&filter)?);
        let _also_owned = add("spi1.2", &driver)?;
        assert_eq!(find_filter(&sys).unwrap_err().kind(), ErrorKind::InvalidData);
        Ok(())
    }
}
