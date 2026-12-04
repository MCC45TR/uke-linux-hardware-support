// SPDX-License-Identifier: MIT

use crate::{state, sysfs::{DriverControl, Sysfs}};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const RUNTIME: &str = "/run/uke-control-usb-host-policy";

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Action {
    Status,
    BlockNew,
    Restore,
}

impl Action {
    pub fn parse(operation: &str) -> Option<Self> {
        match operation {
            "status" => Some(Self::Status),
            "block-new" => Some(Self::BlockNew),
            "restore" => Some(Self::Restore),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum DefaultAuthorization {
    Blocked,
    Allowed,
    InternalOnly,
}

impl DefaultAuthorization {
    fn read(value: &str) -> Result<Self, String> {
        match value {
            "0" => Ok(Self::Blocked),
            "1" => Ok(Self::Allowed),
            "2" => Ok(Self::InternalOnly),
            _ => Err("Invalid USB root hub authorization default".into()),
        }
    }

    fn sysfs(self) -> &'static str {
        match self {
            Self::Blocked => "0",
            Self::Allowed => "1",
            Self::InternalOnly => "2",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedDefault {
    attribute: (u64, u64),
    previous: DefaultAuthorization,
    applied: bool,
}

impl SavedDefault {
    fn load(path: &Path) -> Result<Option<Self>, String> {
        let file = match state::open_private(path, 0o7777) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Cannot open private USB authorization record".into()),
        };
        let invalid = "Invalid USB authorization record";
        let mut bytes = Vec::new();
        file.take(257).read_to_end(&mut bytes).map_err(|_| invalid)?;
        if bytes.len() > 256 {
            return Err(invalid.into());
        }
        let record: Self = serde_json::from_slice(&bytes).map_err(|_| invalid)?;
        if record.previous == DefaultAuthorization::Blocked {
            return Err(invalid.into());
        }
        Ok(Some(record))
    }
}

fn hub_number(hub: &str) -> Option<u16> {
    let digits = hub.strip_prefix("usb")?;
    if digits.starts_with('0') || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

fn root_hub_attribute(sys: &Sysfs, hub: &str) -> Result<PathBuf, String> {
    let bus_number = hub_number(hub).ok_or("Expected a USB root hub name such as usb1")?;
    let missing = "USB root hub unavailable";
    let directory = sys.resolve(&sys.root().join("bus/usb/devices").join(hub))
        .filter(|directory| directory.starts_with(sys.root().join("devices"))
            && directory.file_name().is_some_and(|name| name == hub))
        .ok_or(missing)?;
    let uevent = sys.attribute(&directory.join("uevent"))?.ok_or(missing)?;
    let bus = sys.attribute(&directory.join("busnum"))?;
    if !uevent.lines().any(|line| line == "DEVTYPE=usb_device")
        || sys.attribute(&directory.join("devpath"))?.as_deref() != Some("0")
        || bus.and_then(|number| number.trim().parse().ok()) != Some(bus_number)
    {
        return Err(missing.into());
    }
    Ok(directory.join("authorized_default"))
}

fn inspect(sys: &Sysfs, path: &Path) -> Result<DefaultAuthorization, String> {
    let value = sys.attribute(path)?.ok_or("Cannot read USB root hub authorization default")?;
    DefaultAuthorization::read(&value)
}

fn set_default(
    sys: &Sysfs,
    hub: &str,
    control: &mut DriverControl,
    expected: DefaultAuthorization,
    requested: DefaultAuthorization,
) -> Result<(), String> {
    if !control.matches(&root_hub_attribute(sys, hub)?) {
        return Err("USB root hub changed during the operation".into());
    }
    if DefaultAuthorization::read(&control.read()?)? != expected {
        return Err("USB authorization default changed outside Uke Control".into());
    }
    control.write(requested.sysfs())
}

pub fn run(action: Action, hub: &str) -> Result<Value, String> {
    let sys = Sysfs::new(Path::new("/sys"))?;
    let path = root_hub_attribute(&sys, hub)?;
    let (mode, outcome) = if action == Action::Status {
        (inspect(&sys, &path)?, "read")
    } else {
        change(action, &sys, hub, &path)?
    };
    Ok(json!({
        "schema": "org.uke.control.usb-host-policy.v1",
        "root_hub": hub,
        "authorization_default": mode,
        "outcome": outcome,
    }))
}

fn change(
    action: Action, sys: &Sysfs, hub: &str, path: &Path,
) -> Result<(DefaultAuthorization, &'static str), String> {
    use DefaultAuthorization::Blocked;

    let runtime = Path::new(RUNTIME);
    let _lock = state::lock(runtime, false)?;
    let record = runtime.join(hub);
    let mut control = DriverControl::open(path)?;
    let identity = control.identity().map_err(|_| "Cannot identify USB authorization attribute")?;
    let live = DefaultAuthorization::read(&control.read()?)?;
    let saved = SavedDefault::load(&record)?;
    let remove = || fs::remove_file(&record).map_err(|_| "Cannot remove USB authorization record");

    if action == Action::Restore {
        let Some(saved) = saved else { return Ok((live, "unowned")); };
        if saved.attribute != identity {
            remove()?;
            return Ok((live, "previous-hub-gone"));
        }
        // A process killed during a write cannot confirm that it owns a denial.
        if !saved.applied {
            remove()?;
            return Ok((live, "unfinished-operation-policy-kept"));
        }
        if live == Blocked {
            set_default(sys, hub, &mut control, Blocked, saved.previous)?;
            remove()?;
            return Ok((saved.previous, "restored"));
        }
        remove()?;
        return Ok((live, "existing-policy-kept"));
    }

    if let Some(saved) = saved {
        if saved.applied && saved.attribute == identity && live == Blocked {
            return Ok((live, "already-blocked"));
        }
        return Err("USB authorization record differs from the live hub policy. Run restore to reconcile it.".into());
    }
    if live == Blocked {
        return Ok((live, "already-blocked"));
    }
    // Publish the original policy before touching sysfs so restore can recover an interrupted write.
    let mut saved = SavedDefault { attribute: identity, previous: live, applied: false };
    let bytes = serde_json::to_vec(&saved).map_err(|_| "Cannot encode USB authorization record")?;
    state::atomic_write(&record, &bytes)?;
    set_default(sys, hub, &mut control, live, Blocked)?;
    saved.applied = true;
    let bytes = serde_json::to_vec(&saved).map_err(|_| "Cannot encode USB authorization record")?;
    state::atomic_write(&record, &bytes)?;
    Ok((Blocked, "blocked"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_canonical_root_hub_names_only() {
        assert_eq!(hub_number("usb12"), Some(12));
        for invalid in ["", "usb", "usb+1", "usb01", "usb0", "usb65536", "usb1/..", "1-2"] {
            assert_eq!(hub_number(invalid), None);
        }
    }

    #[test]
    fn round_trips_all_kernel_authorization_defaults() {
        for (value, mode) in [("0", DefaultAuthorization::Blocked), ("1", DefaultAuthorization::Allowed),
            ("2", DefaultAuthorization::InternalOnly)] {
            assert_eq!(DefaultAuthorization::read(value).unwrap(), mode);
            assert_eq!(mode.sysfs(), value);
        }
        assert!(DefaultAuthorization::read("3").is_err());
    }
}
