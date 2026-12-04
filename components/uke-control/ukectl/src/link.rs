// SPDX-License-Identifier: MIT

use crate::{boot, display, process, state, sysfs::{self, Sysfs}};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

mod runtime_pm;
pub use runtime_pm::ethernet_autosuspend;

const PROFILES: &[&str] = &["auto", "1000-full", "100-full", "10-full"];
const MODES: &[&str] = &["10baseT/Half", "10baseT/Full", "100baseT/Half", "100baseT/Full",
    "1000baseT/Half", "1000baseT/Full"];

fn name_allowed(name: &str) -> bool {
    !name.is_empty() && name.len() < 64 && !matches!(name, "." | "..")
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.:".contains(&byte))
}

fn controller(sysfs: &Sysfs, path: &Path) -> bool {
    path.ancestors().any(|parent| parent.file_name().is_some_and(|name| name == "a600000.ssusb")
        && sysfs.driver(parent).as_deref() == Some("dwc3-qcom"))
}

fn external_usb(sysfs: &Sysfs, name: &str) -> Result<PathBuf, String> {
    if !name_allowed(name) || name.contains(':') {
        return Err("INVALID_USB_DEVICE".into());
    }
    let path = sysfs.resolve(&sysfs.root().join("sys/bus/usb/devices").join(name))
        .ok_or("UKE_EXTERNAL_USB_DEVICE_REQUIRED")?;
    if !controller(sysfs, &path) || sysfs.resolve(&path.join("idVendor")).is_none()
        || sysfs.attribute(&path.join("devpath"))?.as_deref() == Some("0")
    {
        return Err("UKE_EXTERNAL_USB_DEVICE_REQUIRED".into());
    }
    Ok(path)
}

fn rtl8153(sysfs: &Sysfs, name: &str) -> Result<PathBuf, String> {
    if name.len() >= 16 || !name_allowed(name) {
        return Err("INVALID_NETWORK_INTERFACE".into());
    }
    let path = sysfs.resolve(&sysfs.root().join("sys/class/net").join(name)).ok_or("UKE_R8152_INTERFACE_REQUIRED")?;
    if !controller(sysfs, &path) || sysfs.driver(&path).as_deref() != Some("r8152") {
        return Err("UKE_R8152_INTERFACE_REQUIRED".into());
    }
    let interface = sysfs.resolve(&path.join("device")).ok_or("USB_NETWORK_DEVICE_MISSING")?;
    let device = interface.parent().ok_or("USB_NETWORK_DEVICE_MISSING")?;
    if sysfs.attribute(&device.join("idVendor"))?.as_deref() != Some("0bda")
        || sysfs.attribute(&device.join("idProduct"))?.as_deref() != Some("8153")
    {
        return Err("RTL8153_REQUIRED".into());
    }
    Ok(path)
}

pub fn usb_power(name: &str, policy: &str) -> Result<Value, String> {
    state::require_root()?;
    boot::require_board()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    let requested = match policy {
        "performance" => "on",
        "auto" => "auto",
        _ => return Err("USB_POWER_MUST_BE_PERFORMANCE_OR_AUTO".into()),
    };
    let sysfs = Sysfs::new(Path::new("/"))?;
    let device = external_usb(&sysfs, name)?;
    let _port_lock = runtime_pm::port_lock(&device)?;
    if external_usb(&sysfs, name)? != device {
        return Err("USB_DEVICE_CHANGED".into());
    }
    sysfs::write_control(&device.join("power/control"), requested)?;
    Ok(display::request_receipt("usb_runtime_power", policy))
}

fn ethtool() -> Result<&'static str, String> {
    ["/usr/sbin/ethtool", "/usr/bin/ethtool"].into_iter().find(|path| {
        fs::metadata(path).is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    }).ok_or_else(|| "ETHTOOL_UNAVAILABLE".into())
}

fn execute(program: &str, args: &[&str]) -> (u8, String) {
    let (code, output) = process::report(Command::new(program).args(args), Duration::from_secs(5), 256 * 1024);
    (code, String::from_utf8_lossy(&output).into_owned())
}

fn query(program: &str, operation: &str, name: &str) -> (u8, String) {
    if operation == "link" { execute(program, &["--json", name]) } else { execute(program, &["--json", operation, name]) }
}

fn mode_mask(modes: &Value) -> Result<u32, &'static str> {
    let mut mask = 0;
    for mode in modes.as_array().ok_or("LINK_CAPABILITIES_UNAVAILABLE")? {
        let name = mode.as_str().ok_or("INVALID_LINK_MODE")?;
        let bit = MODES.iter().position(|&mode| mode == name).ok_or("LINK_MODE_OUTSIDE_RTL8153_PROFILES")?;
        mask |= 1 << bit;
    }
    Ok(mask)
}

fn advertisement(name: &str, profile: &str, data: &Value) -> Result<u32, &'static str> {
    let entries = data.as_array().ok_or("INVALID_ETHTOOL_JSON")?;
    let [interface] = entries.as_slice() else { return Err("AMBIGUOUS_ETHTOOL_INTERFACE"); };
    if interface["ifname"].as_str() != Some(name) {
        return Err("ETHTOOL_INTERFACE_MISMATCH");
    }
    if interface["supports-auto-negotiation"] != true {
        return Err("AUTONEGOTIATION_UNSUPPORTED");
    }
    let available = mode_mask(&interface["supported-link-modes"])?;
    let mask = match profile {
        "auto" => available,
        "1000-full" => 32,
        "100-full" => 8,
        "10-full" => 2,
        _ => return Err("INVALID_ETHERNET_PROFILE"),
    };
    if mask == 0 || available & mask != mask {
        return Err("LINK_MODE_UNSUPPORTED");
    }
    Ok(mask)
}

fn matches(name: &str, profile: &str, data: &Value) -> bool {
    let Ok(wanted) = advertisement(name, profile, data) else { return false };
    let interface = &data[0];
    interface["auto-negotiation"] == true && mode_mask(&interface["advertised-link-modes"]) == Ok(wanted)
}

fn administratively_down(sysfs: &Sysfs, device: &Path) -> Result<(), String> {
    let value = sysfs.attribute(&device.join("flags"))?.unwrap_or_default();
    let flags = value.strip_prefix("0x").unwrap_or(&value);
    if flags.is_empty() || !flags.bytes().all(|byte| byte.is_ascii_hexdigit())
        || !u32::from_str_radix(flags, 16).is_ok_and(|value| value & 1 == 0)
    {
        return Err("ETHERNET_MUST_BE_ADMINISTRATIVELY_DOWN".into());
    }
    Ok(())
}

pub fn ethernet_status(name: &str) -> Result<Value, String> {
    let sysfs = Sysfs::new(Path::new("/"))?;
    let device = rtl8153(&sysfs, name)?;
    let program = ethtool()?;
    let cached = sysfs.object(&device, &["operstate", "carrier", "speed", "duplex",
        "statistics/rx_errors", "statistics/tx_errors", "statistics/rx_dropped", "statistics/tx_dropped"])?;
    let mut result = json!({"schema": "org.uke.control.ethernet.v1", "interface": name, "cached": cached});
    for (key, operation) in [("link", "link"), ("features", "--show-features"), ("eee", "--show-eee"),
        ("pause", "--show-pause"), ("rings", "--show-ring"), ("coalesce", "--show-coalesce"),
        ("channels", "--show-channels")]
    {
        let (status, text) = query(program, operation, name);
        let data = (status == 0).then(|| serde_json::from_str::<Vec<Value>>(&text).ok()).flatten();
        result[key] = match data {
            Some(data) => json!({"available": true, "status": status, "data": data}),
            None => json!({"available": false, "status": status, "detail": text}),
        };
    }
    result["profiles"] = json!(PROFILES);
    result["physical_validation"] = json!("NOT_ESTABLISHED");
    Ok(result)
}

pub fn ethernet_profile(name: &str, profile: &str) -> Result<(u8, String), String> {
    state::require_root()?;
    boot::require_board()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let device = rtl8153(&sysfs, name)?;
    administratively_down(&sysfs, &device)?;
    let program = ethtool()?;
    let (code, output) = query(program, "link", name);
    if code != 0 { return Err("ETHERNET_CAPABILITIES_UNAVAILABLE".into()); }
    let data: Value = serde_json::from_str(&output).map_err(|_| "INVALID_ETHTOOL_JSON")?;
    let mask = advertisement(name, profile, &data)?;
    if rtl8153(&sysfs, name)? != device { return Err("ETHERNET_DEVICE_CHANGED".into()); }
    administratively_down(&sysfs, &device)?;

    // Change only the six RTL8153 speed bits. Other link advertisement bits remain unchanged.
    let speed = format!("{mask:x}/3f");
    let (code, output) = execute(program, &["--change", name, "autoneg", "on", "advertise", &speed]);
    if code != 0 { return Ok((code, output)); }
    let (code, output) = query(program, "link", name);
    if code != 0 { return Err("ETHERNET_READBACK_FAILED".into()); }
    let data: Value = serde_json::from_str(&output).map_err(|_| "INVALID_ETHTOOL_JSON")?;
    if rtl8153(&sysfs, name)? != device || !matches(name, profile, &data) {
        return Err("ETHERNET_ADVERTISEMENT_MISMATCH".into());
    }
    Ok((0, display::request_receipt("ethernet_advertisement", profile).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_profiles_to_the_admitted_rtl8153_modes_and_verifies_negotiation() {
        let mut data = json!([{"ifname": "eth0", "supports-auto-negotiation": true, "auto-negotiation": true,
            "supported-link-modes": ["10baseT/Half", "10baseT/Full", "100baseT/Full", "1000baseT/Full"],
            "advertised-link-modes": ["1000baseT/Full"]}]);
        assert_eq!(advertisement("eth0", "auto", &data), Ok(43));
        assert_eq!(advertisement("eth0", "1000-full", &data), Ok(32));
        assert_eq!(advertisement("eth1", "1000-full", &data), Err("ETHTOOL_INTERFACE_MISMATCH"));
        assert!(matches("eth0", "1000-full", &data));
        assert!(!matches("eth0", "100-full", &data));
        data[0]["auto-negotiation"] = json!(false);
        assert!(!matches("eth0", "1000-full", &data));
        data[0]["supported-link-modes"] = json!(["2500baseT/Full"]);
        assert_eq!(advertisement("eth0", "auto", &data), Err("LINK_MODE_OUTSIDE_RTL8153_PROFILES"));
        assert!(!name_allowed("../eth0"));
    }
}
