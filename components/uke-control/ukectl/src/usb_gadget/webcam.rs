// SPDX-License-Identifier: MIT

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::Path;

use crate::uvc_webcam::{FRAME, FRAME_FIELDS};

use super::gadget::control;

const DIRECTORIES: &[&str] = &[
    "control/header/h",
    "streaming/uncompressed/yuyv",
    FRAME,
    "streaming/header/h",
];
const LINKS: &[(&str, &str)] = &[
    ("control/class/fs/h", "control/header/h"),
    ("control/class/ss/h", "control/header/h"),
    ("streaming/header/h/yuyv", "streaming/uncompressed/yuyv"),
    ("streaming/class/fs/h", "streaming/header/h"),
    ("streaming/class/hs/h", "streaming/header/h"),
    ("streaming/class/ss/h", "streaming/header/h"),
];

pub(super) fn configure(function: &Path) -> Result<(), String> {
    control(&function.join("streaming_interval"), "1")?;
    control(&function.join("streaming_maxpacket"), "1024")?;
    for directory in DIRECTORIES {
        fs::create_dir(function.join(directory)).map_err(|error| error.to_string())?;
    }
    let frame = function.join(FRAME);
    for &(field, value) in FRAME_FIELDS {
        control(&frame.join(field), value)?;
    }
    for field in ["dwMinBitRate", "dwMaxBitRate"] {
        control(&frame.join(field), "6144000")?;
    }
    for &(link, target) in LINKS {
        symlink(function.join(target), function.join(link)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(super) fn validate_links(function: &Path) -> Result<(), String> {
    for &(link, target) in LINKS {
        let path = function.join(link);
        match fs::read_link(&path) {
            Ok(_) if fs::canonicalize(&path).ok().as_deref() == Some(function.join(target).as_path()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            _ => return Err("Unexpected USB webcam descriptor link".into()),
        }
    }
    Ok(())
}

pub(super) fn remove(function: &Path) -> Result<(), String> {
    for &(link, _) in LINKS.iter().rev() {
        match fs::remove_file(function.join(link)) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    for directory in DIRECTORIES.iter().rev().map(|name| function.join(name))
        .chain(std::iter::once(function.to_owned()))
    {
        match fs::remove_dir(directory) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_partial_configfs_and_refuses_a_replaced_link() {
        let function = std::env::temp_dir().join(format!("uke-webcam-links-{}", std::process::id()));
        let (link, target) = LINKS[0];
        let path = function.join(link);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::create_dir_all(function.join(target)).unwrap();
        let report = (|| {
            validate_links(&function)?;
            symlink(function.join(target), &path).map_err(|error| error.to_string())?;
            validate_links(&function)?;
            fs::remove_file(&path).map_err(|error| error.to_string())?;
            symlink(path.parent().unwrap(), &path).map_err(|error| error.to_string())?;
            assert_eq!(validate_links(&function).unwrap_err(), "Unexpected USB webcam descriptor link");
            Ok::<(), String>(())
        })();
        fs::remove_dir_all(&function).unwrap();
        report.unwrap();
    }
}
