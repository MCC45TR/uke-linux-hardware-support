// SPDX-License-Identifier: MIT

use std::ffi::OsStr;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{actions::wake_minutes, battery_provider::verified_provider, boot, process, state};

const UNIT: &str = "uke-charge-night.service";
const SETTINGS: &str = "charge-night.json";

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    pub(crate) wake: Option<String>,
    pub(crate) prediction: bool,
}

impl Settings {
    pub(crate) fn read() -> Result<Self, String> {
        let mut file = match state::open_private(&settings_path(), 0o7777) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err("night_settings_file_untrusted".into()),
        };
        let mut bytes = Vec::new();
        (&mut file).take(1025).read_to_end(&mut bytes).map_err(|_| "night_settings_read_failed")?;
        if bytes.len() > 1024 {
            return Err("night_settings_too_large".into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "night_settings_invalid".into())
    }
}

fn settings_path() -> PathBuf { Path::new(state::DIRECTORY).join(SETTINGS) }

#[derive(Default)]
struct Schedule {
    loaded: bool,
    masked: bool,
    enabled: Option<bool>,
    active: Option<bool>,
}

impl Schedule {
    fn observe() -> Self {
        let (status, bytes) = manager(&["show", "--property=LoadState,UnitFileState,ActiveState", UNIT], 4);
        if status != 0 {
            return Self::default();
        }
        parse_schedule(&String::from_utf8_lossy(&bytes))
    }

    fn available(&self, provider: bool) -> bool {
        provider && self.loaded && !self.masked && self.enabled.is_some()
    }

    fn report(&self, provider: bool) -> Value {
        json!({"schema_version":1, "kind":"uke_charge_night_schedule",
            "available":self.available(provider),
            "enabled":self.enabled, "active":self.active, "physical_charge_stopped":null})
    }
}

fn parse_schedule(text: &str) -> Schedule {
    let mut schedule = Schedule::default();
    for line in text.lines() {
        let Some((property, value)) = line.split_once('=') else { continue; };
        match property {
            "LoadState" => schedule.loaded = value == "loaded",
            "UnitFileState" => {
                schedule.masked = matches!(value, "masked" | "masked-runtime");
                schedule.enabled = match value {
                    "enabled" | "enabled-runtime" => Some(true),
                    "disabled" | "masked" | "masked-runtime" => Some(false),
                    _ => None,
                };
            }
            "ActiveState" => schedule.active = match value {
                "active" | "reloading" => Some(true),
                "inactive" | "failed" => Some(false),
                _ => None,
            },
            _ => {}
        }
    }
    schedule
}

fn provider() -> bool {
    if boot::require_board().is_err() {
        return false;
    }
    let root = Path::new("/sys");
    let supplies = root.join("class/power_supply");
    let Some(battery) = verified_provider(&supplies.join("qcom-battmgr-bat"), root) else {
        return false;
    };
    verified_provider(&supplies.join("qcom-battmgr-usb"), root).as_ref() == Some(&battery)
        && battery.join("uke_charge_night_mode").is_file()
}

fn manager(args: &[&str], timeout: u64) -> (u8, Vec<u8>) {
    process::report(Command::new("/usr/bin/systemctl").arg("--system").args(args),
        Duration::from_secs(timeout), 4096)
}

pub(crate) fn status() -> Value {
    let mut report = Schedule::observe().report(provider());
    if unsafe { libc::geteuid() } == 0 {
        if let Ok(settings) = Settings::read() {
            report["wake"] = json!(settings.wake.as_deref().unwrap_or("learn"));
        }
    }
    report
}

fn parameters<'a>(mode: &OsStr, wake: Option<&'a OsStr>) -> Result<(bool, Option<&'a str>), String> {
    let enabled = match mode.to_str() {
        Some("on") => true,
        Some("off") => false,
        _ => return Err("Expected night-schedule on or off".into()),
    };
    let wake = wake.map(|input| input.to_str().filter(|value| *value == "alarm" || wake_minutes(value).is_some())
        .ok_or("Use a 24-hour local wake time in HH:MM format or alarm")).transpose()?;
    Ok((enabled, wake))
}

pub(crate) fn configure(mode: &OsStr, wake: Option<&OsStr>) -> Result<(u8, Vec<u8>), String> {
    let (enabled, wake) = parameters(mode, wake)?;
    state::require_root()?;
    boot::require_board()?;
    let _policy = state::named_lock(Path::new(state::DIRECTORY), "charge-night.lock", false)?;

    let supported = provider();
    let before = Schedule::observe();
    if !before.loaded || (enabled && !before.available(supported)) {
        return Err("The qualified overnight charging service is unavailable".into());
    }

    let code = if enabled {
        let mut settings = Settings::read()?;
        let changed = settings.wake.as_deref() != wake;
        if changed {
            settings.wake = wake.map(str::to_owned);
            let new = serde_json::to_vec(&settings).map_err(|_| "night_settings_invalid")?;
            state::atomic_write(&settings_path(), &new)?;
        }
        let enable = manager(&["enable", UNIT], 6).0;
        if enable == 0 && (changed || before.active != Some(true)) {
            manager(&["restart", UNIT], 35).0
        } else {
            enable
        }
    } else {
        manager(&["disable", "--now", UNIT], 25).0
    };

    let after = Schedule::observe();
    if !enabled && before.active == Some(false) && after.active == Some(false)
        && owned_hold() == Some(true)
    {
        // The original observer already stopped. Recover only a hold
        // still attributable to this boot/provider.
        let _ = process::report(Command::new("/usr/libexec/uke-charge-control").arg("night-cancel-owned"),
            Duration::from_secs(8), 1024);
    }
    let hold_cleared = if enabled { None } else { owned_hold().map(|value| !value) };
    let verified = code == 0 && after.enabled == Some(enabled)
        && after.active == Some(enabled) && (enabled || hold_cleared == Some(true));
    let mut report = after.report(supported);
    report["wake"] = json!(wake.unwrap_or("learn"));
    report["requested_enabled"] = json!(enabled);
    report["request_converged"] = json!(verified);
    report["owned_hold_released"] = json!(hold_cleared);
    if !verified {
        report["reason"] = json!(if !enabled && hold_cleared != Some(true) {
            "night_schedule_off_hold_release_unconfirmed"
        } else { "night_schedule_service_state_unconfirmed" });
    }
    Ok((if verified { 0 } else { 74 }, report.to_string().into_bytes()))
}

fn owned_hold() -> Option<bool> {
    let (code, bytes) = process::report(Command::new("/usr/libexec/uke-charge-control").arg("night-ownership"),
        Duration::from_secs(5), 1024);
    if code != 0 { return None; }
    let report: Value = serde_json::from_slice(&bytes).ok()?;
    if report["kind"] != "uke_charge_night_ownership" { return None; }
    report["owned"].as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enrollment_reports_enabled_and_running_independently() {
        let installed = parse_schedule("ActiveState=failed\nLoadState=loaded\nUnitFileState=enabled\n");
        assert_eq!(installed.report(true)["enabled"], true);
        assert_eq!(installed.report(true)["active"], false);
        assert_eq!(installed.report(true)["available"], true);
        assert_eq!(installed.report(false)["available"], false);
        let masked = parse_schedule("LoadState=loaded\nUnitFileState=masked\nActiveState=inactive\n");
        assert_eq!(masked.report(true)["available"], false);
        let unavailable = parse_schedule("LoadState=not-found\nUnitFileState=\nActiveState=inactive\n");
        assert_eq!(unavailable.report(false)["available"], false);
        assert!(unavailable.report(false)["enabled"].is_null());
    }
}
