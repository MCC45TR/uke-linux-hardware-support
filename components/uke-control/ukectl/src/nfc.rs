// SPDX-License-Identifier: MIT

use crate::{boot, state, sysfs::Sysfs};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const NFC_RADIO: u8 = 8;
const CHANGE_RADIO: u8 = 2;

struct Radio {
    name: String,
    device: PathBuf,
    index: Option<u32>,
    soft: Option<bool>,
    hard: Option<bool>,
}

fn index(path: &Path, prefix: &str) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    state::decimal(name.strip_prefix(prefix)?).ok()?.try_into().ok()
}

fn bit(sys: &Sysfs, path: &Path) -> Result<Option<bool>, String> {
    Ok(match sys.attribute(path)?.as_deref() {
        Some("0") => Some(false),
        Some("1") => Some(true),
        _ => None,
    })
}

fn radios(sys: &Sysfs) -> Result<Vec<Radio>, String> {
    let Some(devices) = sys.resolve(&sys.root().join("devices")) else {
        return Ok(Vec::new());
    };
    let switches = sys.entries(&sys.root().join("class/rfkill"))?;
    let mut radios = Vec::new();
    for entry in sys.entries(&sys.root().join("class/nfc"))? {
        if index(&entry, "nfc").is_none() {
            continue;
        }
        let Some(device) = sys.resolve(&entry).filter(|path| path.starts_with(&devices)) else {
            continue;
        };
        let mut radio = Radio {
            name: entry.file_name().unwrap().to_string_lossy().into_owned(),
            device,
            index: None,
            soft: None,
            hard: None,
        };
        let mut matches = 0;
        for switch in &switches {
            let Some(number) = index(switch, "rfkill") else { continue };
            let Some(path) = sys.resolve(switch).filter(|path| path.starts_with(&radio.device)) else { continue };
            if sys.attribute(&path.join("type"))?.as_deref() != Some("nfc") {
                continue;
            }
            matches += 1;
            radio.index = Some(number);
            radio.soft = bit(sys, &path.join("soft"))?;
            radio.hard = bit(sys, &path.join("hard"))?;
        }
        if matches != 1 {
            radio.index = None;
            radio.soft = None;
            radio.hard = None;
        }
        radios.push(radio);
    }
    Ok(radios)
}

fn request(radios: &[Radio], enabled: bool) -> Result<u32, String> {
    let radio = match radios {
        [] => return Err("No active Linux NFC controller is available; a tap-to-share feature does not establish a controllable reader".into()),
        [radio] => radio,
        _ => return Err("Multiple NFC controllers are present; refusing an ambiguous radio change".into()),
    };
    let (Some(index), Some(_), Some(hard)) = (radio.index, radio.soft, radio.hard) else {
        return Err("The NFC controller has no unique readable rfkill control".into());
    };
    if enabled && hard {
        return Err("NFC is hardware-blocked".into());
    }
    Ok(index)
}

pub fn status(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let radios = radios(&sys)?;
    let available = !radios.is_empty();
    let adapters: Vec<_> = radios.iter().map(|radio| {
        json!({
            "name": radio.name,
            "control_available": radios.len() == 1 && radio.index.is_some() && radio.soft.is_some() && radio.hard.is_some(),
            "soft_blocked": radio.soft,
            "hard_blocked": radio.hard,
            "radio_permitted": radio.soft.zip(radio.hard).map(|(soft, hard)| !soft && !hard),
        })
    }).collect();
    let mut tags = Vec::new();
    if let Some(devices) = sys.resolve(&sys.root().join("devices")) {
        for entry in sys.entries(&sys.root().join("bus/i2c/devices"))? {
            let Some(target) = sys.resolve(&entry).filter(|path| path.starts_with(&devices)) else { continue };
            if sys.attribute(&target.join("of_node/compatible"))?.as_deref() != Some("fm,fm19511") {
                continue;
            }
            tags.push(json!({
                "name": entry.file_name().unwrap().to_string_lossy(),
                "compatible": "fm,fm19511",
                "driver": sys.driver(&target),
                "tag_memory_writer_available": false,
            }));
        }
    }
    Ok(json!({
        "schema": "org.uke.control.nfc.v1",
        "scope": "rfkill_radio_permission",
        "available": available,
        "powered": null,
        "polling_started": false,
        "reason": (!available).then_some("no_active_linux_nfc_controller"),
        "adapters": adapters,
        "configured_tag_interfaces": tags,
    }))
}

pub fn set(enabled: bool) -> Result<(), String> {
    state::require_root()?;
    boot::require_board()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    let sys = Sysfs::new(Path::new("/sys"))?;
    let before = radios(&sys)?;
    let index = request(&before, enabled)?;
    let mut rfkill = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW)
        .open("/dev/rfkill").map_err(|_| "The native rfkill device is unavailable")?;
    let info = rfkill.metadata().map_err(|_| "The native rfkill device is unavailable")?;
    if !info.file_type().is_char_device() {
        return Err("The native rfkill device is unavailable".into());
    }
    let number = info.rdev();
    let number = format!("{}:{}", libc::major(number), libc::minor(number));
    let rfkill_sys = fs::canonicalize("/sys/class/misc/rfkill").map_err(|_| "Unexpected rfkill character device")?;
    if sys.resolve(&Path::new("/sys/dev/char").join(number)).as_ref() != Some(&rfkill_sys) {
        return Err("Unexpected rfkill character device".into());
    }
    let fresh = radios(&sys)?;
    if fresh.len() != 1 || fresh[0].device != before[0].device || request(&fresh, enabled)? != index {
        return Err("The NFC controller changed before the request".into());
    }
    // The kernel v1 rfkill event begins with a native-endian u32 index and
    // carries one change operation for this exact controller.
    let mut event = [0; 8];
    event[..4].copy_from_slice(&index.to_ne_bytes());
    event[4..].copy_from_slice(&[NFC_RADIO, CHANGE_RADIO, u8::from(!enabled), 0]);
    loop {
        match rfkill.write(&event) {
            Ok(8) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            _ => return Err("NFC rfkill request failed; no automatic retry".into()),
        }
    }
    let after = radios(&sys)?;
    if after.len() != 1 || after[0].device != before[0].device || after[0].index != Some(index) || after[0].soft != Some(!enabled) {
        return Err("NFC radio permission was not confirmed; inspect nfc status".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn admits_one_readable_nfc_switch_and_refuses_ambiguous_controllers() {
        let root = std::env::temp_dir().join(format!("ukectl-nfc-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let nfc = root.join("class/nfc");
        let rfkill = root.join("class/rfkill");
        let device = root.join("devices/nfc0");
        let switch = device.join("rfkill4");
        fs::create_dir_all(&nfc).unwrap();
        fs::create_dir_all(&rfkill).unwrap();
        fs::create_dir_all(&switch).unwrap();
        fs::write(switch.join("type"), b"nfc\n").unwrap();
        fs::write(switch.join("soft"), b"1\n").unwrap();
        fs::write(switch.join("hard"), b"0\n").unwrap();
        symlink(device, nfc.join("nfc0")).unwrap();
        symlink(&switch, rfkill.join("rfkill4")).unwrap();
        let sys = Sysfs::new(&root).unwrap();
        assert_eq!(request(&radios(&sys).unwrap(), true), Ok(4));
        assert_eq!(status(&root).unwrap()["adapters"][0]["radio_permitted"], false);
        fs::write(switch.join("hard"), b"1\n").unwrap();
        assert!(request(&radios(&sys).unwrap(), true).is_err());
        assert_eq!(request(&radios(&sys).unwrap(), false), Ok(4));
        symlink(&switch, rfkill.join("rfkill5")).unwrap();
        assert!(request(&radios(&sys).unwrap(), false).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
