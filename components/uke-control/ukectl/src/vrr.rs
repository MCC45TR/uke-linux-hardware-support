// SPDX-License-Identifier: MIT

use crate::{boot, drm, state, wake};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

const POLICY: &str = "vrr-min";

fn frequency(input: &str) -> Result<u32, String> {
    state::decimal(input).ok().and_then(|number| number.try_into().ok())
        .ok_or_else(|| "Expected an integer VRR minimum".into())
}

fn minimum(input: &str) -> Result<u32, String> {
    let hz = frequency(input)?;
    if !(30..144).contains(&hz) {
        return Err("VRR minimum must be 30..143 Hz; the selected display mode supplies the upper limit".into());
    }
    Ok(hz)
}

fn bounded(file: File) -> Result<String, String> {
    let mut data = String::new();
    file.take(97).read_to_string(&mut data).map_err(|_| "Cannot read VRR policy")?;
    if data.len() >= 97 {
        return Err("VRR policy exceeds its bound".into());
    }
    Ok(data)
}

fn saved(directory: &Path) -> Result<Option<u32>, String> {
    let message = "Untrusted VRR policy directory";
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(directory).map_err(|_| message)?;
    let metadata = directory.metadata().map_err(|_| message)?;
    if metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(message.into());
    }

    // The policy name is fixed and the validated directory descriptor anchors the open.
    let file = unsafe { libc::openat(directory.as_raw_fd(), c"vrr-min".as_ptr(),
        libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    let message = "Untrusted VRR policy file";
    if file < 0 {
        return if io::Error::last_os_error().kind() == io::ErrorKind::NotFound { Ok(None) } else { Err(message.into()) };
    }
    // This descriptor was opened above and ownership transfers to File.
    let file = unsafe { File::from_raw_fd(file) };
    let metadata = file.metadata().map_err(|_| message)?;
    if !metadata.is_file() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0
        || metadata.nlink() != 1 || !(1..=4).contains(&metadata.len())
    {
        return Err(message.into());
    }
    let contents = bounded(file)?;
    minimum(contents.strip_suffix('\n').ok_or("Malformed managed VRR policy")?).map(Some)
}

pub fn configured() -> Result<Value, String> {
    Ok(json!({"configured_minimum_hz": configured_minimum()?}))
}

pub fn configured_minimum() -> Result<Option<u32>, String> {
    if wake::applicable() { saved(Path::new(state::DIRECTORY)) } else { Ok(None) }
}

#[derive(Default)]
struct Driver {
    loaded: Option<u32>,
    upper: Option<u32>,
    reason: Option<&'static str>,
}

impl Driver {
    fn refusal(mut self, reason: &'static str) -> Self {
        self.reason = Some(reason);
        self
    }

    fn validate(&self, hz: u32) -> Result<(), String> {
        if self.reason.is_some() || self.loaded.is_none() {
            return Err("A supported active Uke VRR display is required; inspect display vrr-min status".into());
        }
        if self.upper.is_none_or(|upper| hz >= upper) {
            return Err("VRR minimum must be below the selected display mode's refresh rate".into());
        }
        Ok(())
    }
}

fn cards(directory: &Path) -> Result<Option<u32>, String> {
    let mut upper = None;
    for (count, entry) in fs::read_dir(directory).map_err(|_| "DRM directory unreadable")?.enumerate() {
        if count >= 256 {
            return Err("DRM inventory exceeds its bound".into());
        }
        let entry = entry.map_err(|_| "DRM entry unreadable")?;
        let name = entry.file_name();
        let card = name.to_str().and_then(|name| name.strip_prefix("card"));
        if !card.is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())) {
            continue;
        }
        let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(entry.path()) else {
            continue;
        };
        if !file.metadata().is_ok_and(|meta| meta.file_type().is_char_device() && meta.uid() == 0 && meta.mode() & 0o002 == 0) {
            continue;
        }
        if let Some(available) = drm::internal_vrr_upper(file.as_raw_fd())? {
            if upper.replace(available).is_some() {
                return Err("Ambiguous Uke VRR display".into());
            }
        }
    }
    Ok(upper)
}

fn driver() -> Driver {
    let mut result = Driver::default();
    if !wake::applicable() {
        return result.refusal("not_uke_sm7675");
    }
    let parameter = |name: &str| OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(Path::new("/sys/module/msm/parameters").join(name));
    let Ok(floor) = parameter("o82_vrr_test_min_hz") else {
        return result.refusal("driver_floor_unreadable_use_sudo");
    };
    let Ok(floor) = bounded(floor).and_then(|value| frequency(value.strip_suffix('\n').unwrap_or(&value))) else {
        return result.refusal("display_state_unavailable");
    };
    result.loaded = Some(floor);
    match parameter("o82_vrr_floor_api") {
        Ok(api) => match bounded(api) {
            Ok(value) if value == "1\n" => {}
            Ok(_) => return result.refusal("kernel_vrr_floor_api_unavailable"),
            Err(_) => return result.refusal("display_state_unavailable"),
        },
        Err(_) => return result.refusal("kernel_vrr_floor_api_unavailable"),
    }
    let directory = Path::new("/dev/dri");
    if !directory.exists() {
        return result.refusal("display_unavailable");
    }
    match cards(directory) {
        Ok(Some(upper)) => {
            result.upper = Some(upper);
            if upper <= 30 { result.reason = Some("select_a_mode_above_30_hz"); }
            result
        }
        Ok(None) => result.refusal("driver_vrr_range_unavailable"),
        Err(_) => result.refusal("display_state_unavailable"),
    }
}

pub fn status() -> Result<Value, String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("Use sudo uke-control display vrr-min status to read the current driver floor".into());
    }
    let current = driver();
    let saved = saved(Path::new(state::DIRECTORY))?;
    Ok(json!({"schema": "org.uke.control.vrr-min.v1", "available": current.reason.is_none(),
        "loaded_minimum_hz": current.loaded, "configured_minimum_hz": saved, "minimum_supported_hz": 30,
        "maximum_minimum_hz": current.upper.filter(|&upper| upper > 30).map(|upper| upper - 1),
        "reboot_required": saved.zip(current.loaded).is_some_and(|(saved, loaded)| saved != loaded),
        "reason": current.reason}))
}

pub fn set(value: &str) -> Result<(), String> {
    let hz = minimum(value)?;
    state::require_root()?;
    boot::require_board()?;
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    driver().validate(hz)?;
    saved(directory)?;
    state::atomic_write(&directory.join(POLICY), format!("{hz}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_policy_range_below_the_active_refresh() {
        for input in ["", "+30", "-30", "0", "29", "144", "60.0", "4294967296"] {
            assert!(minimum(input).is_err());
        }
        assert_eq!(minimum("30"), Ok(30));
        assert_eq!(minimum("143"), Ok(143));
        let current = Driver { loaded: Some(30), upper: Some(120), reason: None };
        assert!(current.validate(119).is_ok());
        assert!(current.validate(120).is_err());
        assert!(Driver::default().validate(30).is_err());
    }
}
