// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const ATTRIBUTE: &str = "uke_focus_pen_dock_raw";
const MISSING: &str = "Focus Pen dock telemetry is unavailable on this kernel";
const MAX_SNAPSHOT: usize = 96;

fn provider(sys: &Path) -> Result<PathBuf, String> {
    let entries = fs::read_dir(sys.join("bus/auxiliary/devices")).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            MISSING.to_owned()
        } else {
            format!("Cannot discover the Focus Pen dock provider: {error}")
        }
    })?;
    let mut provider = None;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Cannot read the auxiliary device list: {error}"))?;
        let name = entry.file_name();
        let Some(instance) = name.to_str().and_then(|name| name.strip_prefix("pmic_glink.power-supply.")) else {
            continue;
        };
        if instance.is_empty() || !instance.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let attribute = entry.path().join(ATTRIBUTE);
        match fs::symlink_metadata(&attribute) {
            Ok(metadata) if metadata.is_file() && provider.is_none() => provider = Some(attribute),
            Ok(metadata) if metadata.is_file() => return Err("Multiple Focus Pen dock providers are available".into()),
            Ok(_) => return Err("Invalid Focus Pen dock attribute".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Cannot inspect the Focus Pen dock attribute: {error}")),
        }
    }
    provider.ok_or_else(|| MISSING.to_owned())
}

fn parse(bytes: &[u8]) -> Result<Value, String> {
    let invalid = || "Invalid Focus Pen dock snapshot".to_owned();
    if bytes.len() > MAX_SNAPSHOT {
        return Err(invalid());
    }
    let line = std::str::from_utf8(bytes).map_err(|_| invalid())?;
    let line = line.strip_suffix('\n').ok_or_else(invalid)?;
    let mut fields = line.split(' ');
    let mut values = [0u32; 7];
    for value in &mut values {
        let field = fields.next().ok_or_else(invalid)?;
        if field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid());
        }
        *value = field.parse().map_err(|_| invalid())?;
    }
    let [version, transaction, firmware, source, soc, tx_signal, placement_code] = values;
    if fields.next().is_some() {
        return Err(invalid());
    }
    if version != 1 {
        return Err("Unsupported Focus Pen dock snapshot version".into());
    }
    Ok(json!({
        "schema": "org.uke.control.battery.focus-pen-dock.v1",
        "source": "qcom_battmgr",
        "generations": { "transaction": transaction, "firmware": firmware, "power_source": source },
        "raw": { "soc": soc, "transmitter_signal": tx_signal, "placement_code": placement_code },
    }))
}

pub fn read(sys: &Path) -> Result<Value, String> {
    let attribute = provider(sys)?;
    let mut buffer = Vec::new();
    OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(attribute)
        .and_then(|file| file.take((MAX_SNAPSHOT + 1) as u64).read_to_end(&mut buffer))
        .map_err(|error| format!("Cannot read the Focus Pen dock snapshot: {error}"))?;
    parse(&buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn reports_the_kernel_values_without_assuming_charging_or_placement() {
        let status = parse(b"1 2 3 4 77 0 4294967295\n").unwrap();
        assert_eq!(status["generations"], json!({ "transaction": 2, "firmware": 3, "power_source": 4 }));
        assert_eq!(status["raw"], json!({ "soc": 77, "transmitter_signal": 0, "placement_code": u32::MAX }));
        assert!(status.get("charging").is_none());
        for invalid in [
            "2 2 3 4 77 0 0\n", "1 2 3 4 77 0\n", "1 2 3 4 77 0 0 1\n",
            "1 2 3 4 77 0 0", "1 2 3 4 -1 0 0\n", "1 2 3 4 +77 0 0\n",
            "1 2 3 4 77 0 4294967296\n", "1 2 3 4 77 0 0\n\n",
        ] {
            assert!(parse(invalid.as_bytes()).is_err(), "{invalid:?}");
        }
        assert!(parse(&[b'1'; MAX_SNAPSHOT + 1]).is_err());
    }

    #[test]
    fn reads_one_provider_and_refuses_ambiguous_auxiliary_devices() {
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("uke-pen-dock-{}-{timestamp}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let root = Fixture(path);
        let devices = root.0.join("bus/auxiliary/devices");
        fs::create_dir_all(&devices).unwrap();
        assert_eq!(read(&root.0).unwrap_err(), MISSING);
        let first = devices.join("pmic_glink.power-supply.2");
        let unrelated = devices.join("pmic_glink.power-supply.other");
        for path in [&first, &unrelated] {
            fs::create_dir(path).unwrap();
            fs::write(path.join(ATTRIBUTE), b"1 2 3 4 77 0 0\n").unwrap();
        }
        assert_eq!(read(&root.0).unwrap()["raw"]["soc"], 77);
        let second = devices.join("pmic_glink.power-supply.17");
        fs::create_dir(&second).unwrap();
        fs::write(second.join(ATTRIBUTE), b"1 2 3 4 77 0 0\n").unwrap();
        assert!(read(&root.0).unwrap_err().contains("Multiple"));
    }
}
