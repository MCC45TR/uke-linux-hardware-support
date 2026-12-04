// SPDX-License-Identifier: MIT

use crate::process;
use serde_json::{json, Value};
use std::process::Command;
use std::time::Duration;

const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";

fn property<'a>(properties: &'a Value, name: &str, signature: &str) -> Option<&'a Value> {
    let value = properties.get(name)?;
    (value["type"] == signature).then(|| &value["data"])
}

fn focus_pen(name: &str) -> bool {
    ["Focus Pen", "POCO Focus Pen", "Xiaomi Focus Pen"].iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn result(connected: Option<bool>, percentage: Option<u8>, reason: &str) -> Value {
    json!({"schema":"org.uke.control.battery.focus-pen.v1","source":"bluez_battery1",
        "connected":connected,"percentage":percentage,"charging":null,"placement_error":null,
        "dock_telemetry":"native_provider_unavailable","reason":reason})
}

fn parse(objects: &Value) -> Result<Value, String> {
    if objects["type"] != "a{oa{sa{sv}}}" || objects["data"].as_array().is_none_or(|args| args.len() != 1) {
        return Err("Unexpected BlueZ response".into());
    }
    let Some(objects) = objects["data"][0].as_object() else {
        return Err("Unexpected BlueZ device list".into());
    };
    let mut paired = false;
    let mut connected = Vec::new();
    for interfaces in objects.values() {
        let device = &interfaces[DEVICE];
        if !property(device, "Name", "s").and_then(Value::as_str).is_some_and(focus_pen)
            || property(device, "Paired", "b").and_then(Value::as_bool) != Some(true)
        {
            continue;
        }
        paired = true;
        if property(device, "Connected", "b").and_then(Value::as_bool) == Some(true) {
            connected.push(property(&interfaces[BATTERY], "Percentage", "y")
                .and_then(Value::as_u64).filter(|level| *level <= 100).map(|level| level as u8));
        }
    }
    Ok(match connected.as_slice() {
        [Some(level)] => result(Some(true), Some(*level), "available"),
        [None] => result(Some(true), None, "battery_service_unavailable"),
        [] if paired => result(Some(false), None, "paired_pen_disconnected"),
        [] => result(Some(false), None, "no_paired_focus_pen"),
        _ => result(Some(true), None, "multiple_connected_focus_pens"),
    })
}

pub fn snapshot() -> Result<Value, String> {
    let mut query = Command::new("/usr/bin/busctl");
    query.env_remove("DBUS_SYSTEM_BUS_ADDRESS").args([
        "--system", "--no-pager", "--auto-start=no", "--json=short", "call",
        "org.bluez", "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects",
    ]);
    let Ok((status, bytes)) = process::capture_stdout(&mut query, Duration::from_secs(3), 256 * 1024) else {
        return Ok(result(None, None, "bluez_unavailable"));
    };
    if !status.success() {
        return Ok(result(None, None, "bluez_unavailable"));
    }
    let objects = serde_json::from_slice(&bytes).map_err(|_| "Malformed BlueZ response")?;
    parse(&objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(connected: bool, level: u8) -> Value {
        json!({"type":"a{oa{sa{sv}}}","data":[{"/org/bluez/hci0/dev_AA_BB_CC_DD_EE_FF":{
            "org.bluez.Device1":{"Name":{"type":"s","data":"POCO Focus Pen"},
                "Paired":{"type":"b","data":true},"Connected":{"type":"b","data":connected}},
            "org.bluez.Battery1":{"Percentage":{"type":"y","data":level}}
        }}]})
    }

    #[test]
    fn exposes_live_battery_level_without_releasing_device_identity() {
        let report = parse(&fixture(true, 83)).unwrap();
        assert_eq!(report["percentage"], 83);
        assert!(report["charging"].is_null());
        assert!(!report.to_string().contains("AA_BB_CC"));
        assert!(parse(&fixture(false, 83)).unwrap()["percentage"].is_null());
        assert!(parse(&fixture(true, 255)).unwrap()["percentage"].is_null());
    }
}
