// SPDX-License-Identifier: MIT

use crate::{overview, process};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus};
use std::time::Duration;

#[derive(Default)]
struct Panel {
    output: Option<String>,
    policy: Option<&'static str>,
    rotation: Option<bool>,
    brightness: Option<bool>,
}

fn dsi(name: &str) -> bool {
    name.strip_prefix("DSI-").is_some_and(|digits| (1..=3).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

fn plain(bytes: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(bytes.len());
    let mut remaining = bytes;
    while let Some((&byte, rest)) = remaining.split_first() {
        if let Some(sequence) = remaining.strip_prefix(b"\x1b[") {
            let end = sequence.iter().position(|byte| !(byte.is_ascii_digit() || *byte == b';'));
            if let Some(end) = end.filter(|&index| sequence[index] == b'm') {
                remaining = &sequence[end + 1..];
                continue;
            }
        }
        result.push(byte);
        remaining = rest;
    }
    result
}

fn rotation(policy: &str) -> (Option<&'static str>, Option<bool>) {
    match policy {
        "never" => (Some("never"), Some(false)),
        "inTabletMode" => (Some("inTabletMode"), Some(false)),
        "always" => (Some("always"), Some(true)),
        _ => (None, None),
    }
}

fn text(bytes: &[u8]) -> Panel {
    let plain = plain(bytes);
    let text = String::from_utf8_lossy(&plain);
    let mut result = Panel::default();
    let mut panel = false;
    let (mut panels, mut rotations, mut brightnesses) = (0, 0, 0);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Output:") {
            let mut fields = rest.split(' ').filter(|name| !name.is_empty());
            let id = fields.next();
            let name = fields.next().filter(|name| dsi(name));
            panel = rest.starts_with(' ') && id.is_some_and(|id| id.bytes().all(|byte| byte.is_ascii_digit())) && name.is_some();
            if panel {
                panels += 1;
                result.output = name.map(str::to_owned);
            }
        }
        if !panel { continue; }
        let line = line.trim_matches(&[' ', '\t', '\r'][..]);
        if let Some(policy) = line.strip_prefix("Auto Rotate Policy: ") {
            rotations += 1;
            let (policy, enabled) = rotation(policy);
            if policy.is_some() { (result.policy, result.rotation) = (policy, enabled); }
        }
        if let Some(value) = line.strip_prefix("Automatic brightness: ") {
            brightnesses += 1;
            result.brightness = match value {
                "supported, enabled" => Some(true), "supported, disabled" => Some(false), _ => result.brightness,
            };
        }
    }
    if panels != 1 { return Panel::default(); }
    if rotations != 1 { (result.policy, result.rotation) = (None, None); }
    if brightnesses != 1 { result.brightness = None; }
    result
}

fn structured(bytes: &[u8]) -> (Panel, bool) {
    let mut panel = Panel::default();
    let Ok(value) = overview::parse(bytes) else { return (panel, false) };
    let Some(outputs) = value["outputs"].as_array().filter(|outputs| outputs.len() <= 64) else { return (panel, false) };
    let mut ready = false;
    for output in outputs {
        let Some(name) = output["name"].as_str().filter(|name| dsi(name)) else { continue };
        if panel.output.is_some() { return (Panel::default(), false); }
        panel.output = Some(name.into());
        if output["connected"].as_bool() != Some(true) || output["enabled"].as_bool() == Some(false) { continue; }
        ready = true;
        let keyword = match output["autoRotatePolicy"].as_i64() {
            Some(0) => "never", Some(1) => "inTabletMode", Some(2) => "always", _ => "",
        };
        (panel.policy, panel.rotation) = rotation(keyword);
    }
    (panel, ready)
}

pub(crate) const KSCREEN_DOCTOR: &str = "/usr/bin/kscreen-doctor";
pub(crate) const KSCREEN_LOCALE: &str = "C.UTF-8";

pub(crate) fn kscreen_command() -> Command {
    let mut command = Command::new(KSCREEN_DOCTOR);
    command.env("LC_ALL", KSCREEN_LOCALE);
    command
}

fn command(argument: &OsStr) -> std::io::Result<(ExitStatus, Vec<u8>)> {
    let mut command = kscreen_command();
    command.arg(argument);
    process::capture(&mut command, Duration::from_secs(5), 65_536)
}

fn inspect_text() -> Panel {
    match command(OsStr::new("-o")) {
        Ok((status, bytes)) if status.success() => text(&bytes),
        _ => Panel::default(),
    }
}

fn inspect() -> Panel {
    match command(OsStr::new("--json")) {
        Ok((status, bytes)) if status.success() => {
            let (mut panel, ready) = structured(&bytes);
            if ready {
                let old = inspect_text();
                if old.output == panel.output { panel.brightness = old.brightness; }
            }
            panel
        }
        _ => inspect_text(),
    }
}

pub fn status() -> Value {
    let panel = inspect();
    json!({"schema": "org.uke.control.plasma.v1", "output": panel.output, "rotation": panel.rotation,
        "automatic_brightness": panel.brightness, "rotation_policy": panel.policy,
        "tablet_rotation_supported": panel.policy.is_some()})
}

fn setting(feature: &str, value: &str) -> Option<&'static str> {
    match (feature, value) {
        ("rotation", "on") => Some("autoRotatePolicy.always"),
        ("rotation", "off") => Some("autoRotatePolicy.never"),
        ("rotation", "tablet") => Some("autoRotatePolicy.inTabletMode"),
        ("brightness", "on") => Some("autoBrightness.enable"),
        ("brightness", "off") => Some("autoBrightness.disable"),
        _ => None,
    }
}

pub fn set(feature: &str, value: &str) -> Result<(u8, Vec<u8>), String> {
    let unavailable = "The current KDE session does not expose this panel control";
    let switch = setting(feature, value).ok_or(
        "Usage: uke-control desktop rotation on|off|tablet or desktop brightness on|off",
    )?;
    let panel = inspect();
    let available = (if feature == "rotation" { panel.rotation } else { panel.brightness }).is_some();
    let name = panel.output.filter(|_| available).ok_or(unavailable)?;
    let target = format!("output.{name}.{switch}");
    let (status, bytes) = command(OsStr::new(&target)).map_err(|error| error.to_string())?;
    Ok((status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default()) as u8, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_supported_rotation_and_brightness_on_the_single_dsi_panel() {
        let panel = text(b"Output: 1 DSI-1 enabled\n  \x1b[31mAuto Rotate Policy: always\x1b[0m\n Automatic brightness: supported, disabled\nOutput: 2 DP-1 enabled\n Automatic brightness: supported, enabled\n");
        assert_eq!(panel.policy, Some("always"));
        assert_eq!(panel.brightness, Some(false));
        let (panel, ready) = structured(br#"{"outputs":[{"name":"DSI-1","connected":true,"enabled":true,"autoRotatePolicy":1}]}"#);
        assert!(ready);
        assert_eq!(panel.policy, Some("inTabletMode"));
        assert_eq!(panel.brightness, None);
        let (panel, ready) = structured(br#"{"outputs":[{"name":"DSI-1"},{"name":"DSI-2"}]}"#);
        assert!(!ready);
        assert_eq!(panel.output, None);
        assert!(!structured(b"{broken").1);
    }

    #[test]
    fn tablet_rotation_is_a_distinct_original_kscreen_setting() {
        assert_eq!(setting("rotation", "tablet"), Some("autoRotatePolicy.inTabletMode"));
        assert_eq!(setting("rotation", "on"), Some("autoRotatePolicy.always"));
        assert_eq!(setting("rotation", "off"), Some("autoRotatePolicy.never"));
        assert_eq!(setting("brightness", "tablet"), None);
        let panel = text(b"Output: 1 DSI-1 enabled\n  Auto Rotate Policy: inTabletMode\n  Auto Rotate Policy: never\n");
        assert_eq!((panel.policy, panel.rotation), (None, None));
    }
}
