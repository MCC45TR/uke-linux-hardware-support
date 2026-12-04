// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

fn read(directory: &Path, field: &str) -> String {
    let Ok(file) = File::open(directory.join(field)) else { return String::new() };
    let mut data = Vec::new();
    if file.take(256).read_to_end(&mut data).is_err() { return String::new(); }
    String::from_utf8_lossy(&data).trim().to_owned()
}

fn measurement(root: &Path, field: &str, min: i64, max: i64) -> Option<i64> {
    let value = read(root, field).parse().ok()?;
    (min..=max).contains(&value).then_some(value)
}

#[derive(PartialEq, Eq)]
struct SourceEpoch {
    transaction: u32,
    firmware: u32,
    source: u32,
    instance: u64,
}

fn source_epoch(supply: &Path) -> Option<SourceEpoch> {
    let record = read(supply, "device/uke_battmgr_state");
    let fields: [&str; 12] = record.split_ascii_whitespace().collect::<Vec<_>>().try_into().ok()?;
    if fields[0] != "1" || fields[4..8] != ["1", "0", "0", "0"] {
        return None;
    }
    let instance = fields[11].parse().ok().filter(|value| *value != 0)?;
    Some(SourceEpoch {
        transaction: fields[1].parse().ok()?,
        firmware: fields[2].parse().ok()?,
        source: fields[3].parse().ok()?,
        instance,
    })
}

fn adsp_state(sys: &Path) -> String {
    let Ok(entries) = fs::read_dir(sys.join("class/remoteproc")) else { return String::new() };
    let mut processors = entries.filter_map(Result::ok).filter(|entry| {
        entry.file_name().to_str().is_some_and(|name| name.starts_with("remoteproc")) && entry.path().is_dir()
    }).map(|entry| entry.path()).collect::<Vec<_>>();
    processors.sort_unstable();
    processors.into_iter().find(|path| read(path, "name").eq_ignore_ascii_case("adsp"))
        .map_or_else(String::new, |path| read(&path, "state"))
}

fn protocol(report: &str) -> &str {
    report.split_once('[').and_then(|(_, selected)| selected.split_once(']'))
        .map_or(report, |(selected, _)| selected)
}

fn snapshot(sys: &Path, previous: bool) -> Value {
    let supplies = sys.join("class/power_supply");
    let usb = supplies.join("qcom-battmgr-usb");
    let wireless = supplies.join("qcom-battmgr-wls");
    let battery = supplies.join("qcom-battmgr-bat");
    let usb_online = measurement(&usb, "online", 0, 1);
    let wireless_online = measurement(&wireless, "online", 0, 1);
    let wired = usb_online == Some(1);
    let connected = wired || wireless_online == Some(1);
    let source = if wired { &usb } else { &wireless };
    let initial_epoch = connected.then(|| source_epoch(source)).flatten();
    let adsp = adsp_state(sys);
    let status = read(&battery, "status");
    let state = match (adsp.as_str(), status.as_str()) {
        ("crashed", _) => "adsp_crashed",
        ("offline", _) => "adsp_offline",
        (_, "Full") => "full",
        (_, "Charging") => "charging",
        (_, "Not charging" | "Discharging") if connected => "connected_not_charging",
        _ if connected => "connected_unknown",
        _ if usb_online == Some(0) && wireless_online == Some(0) => "disconnected",
        _ => "unreported",
    };
    let retry = usb_online.is_none() && wireless_online.is_none() && previous;
    let mut report = json!({"connected": connected, "wired": wired, "retry": retry, "state": state, "rows": []});
    if !connected || matches!(adsp.as_str(), "crashed" | "offline") { return report; }

    let Some(epoch) = initial_epoch else {
        report["state"] = json!("source_unavailable");
        return report;
    };
    let v = measurement(source, "voltage_now", 1, 60_000_000);
    let a = measurement(source, "current_now", 0, 20_000_000);
    let mut rows = Vec::new();
    if let (Some(v), Some(a)) = (v, a) {
        rows.push(json!({"id":"input_power", "value": v as f64 * a as f64 / 1e12, "unit":"W"}));
    }
    for (id, value, unit) in [("input_voltage", v, "V"), ("input_current", a, "A")] {
        if let Some(value) = value {
            rows.push(json!({"id":id,"value":value as f64 / 1e6,"unit":unit}));
        }
    }
    let technology = read(source, "usb_type");
    let technology = if wired { protocol(&technology) } else { "wireless" };
    rows.push(json!({"id":"technology","value":technology}));

    let battery_v = measurement(&battery, "voltage_now", 1, 25_000_000);
    let battery_a = measurement(&battery, "current_now", -20_000_000, 20_000_000);
    let battery_power = measurement(&battery, "power_now", -150_000_000, 150_000_000)
        .or_else(|| {
            let microwatts = battery_v? * battery_a? / 1_000_000;
            (-150_000_000..=150_000_000).contains(&microwatts).then_some(microwatts)
        });
    for (id, value, unit) in [
        ("input_current_limit", measurement(source, "input_current_limit", 1, 20_000_000), "A"),
        ("adapter_current_limit", measurement(source, "current_max", 1, 20_000_000), "A"),
        ("adapter_voltage_limit", measurement(source, "voltage_max", 1, 60_000_000), "V"),
        ("battery_power", battery_power, "W"),
        ("battery_voltage", battery_v, "V"),
        ("battery_current", battery_a, "A"),
    ] {
        if let Some(value) = value {
            rows.push(json!({"id":id,"value":value as f64 / 1e6,"unit":unit}));
        }
    }
    let stage = read(&battery, "charge_type");
    if matches!(stage.as_str(), "Fast" | "Trickle" | "Standard") {
        rows.push(json!({"id":"stage","value":stage}));
    }
    match measurement(source, "online", 0, 1) {
        Some(0) => return json!({"connected":false,"state":"disconnected_during_sample"}),
        Some(1) if source_epoch(source).as_ref() == Some(&epoch) => (),
        _ => {
            report["state"] = json!("source_changed_during_sample");
            return report;
        }
    }
    if wired {
        report["wired_source"] = json!(format!("{}:{}:{}", epoch.instance, epoch.firmware, epoch.source));
    }
    report["rows"] = json!(rows);
    report["incomplete_input"] = json!(v.is_none() || a.is_none());
    report
}

pub(crate) fn verified(reply: &Value, start: i32, end: i32) -> bool {
    reply["schema_version"].as_f64() == Some(1.0)
        && reply["kind"] == "uke_charge_control" && reply["operation"] == "threshold_apply"
        && ["applied", "configuration_readback_verified", "reported_feature_enabled"].iter()
            .all(|key| reply[*key].as_bool() == Some(true))
        && reply["start_percent"].as_f64() == Some(f64::from(start))
        && reply["end_percent"].as_f64() == Some(f64::from(end))
}

/// The caller owns the readback bytes until the call returns.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_charge_thresholds_verified(data: *const u8, len: usize, start: i32, end: i32) -> bool {
    if data.is_null() || len > 65_536 { return false; }
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    serde_json::from_slice(bytes).is_ok_and(|reply| verified(&reply, start, end))
}

fn relevant_event(bytes: &[u8]) -> bool {
    [b"\0SUBSYSTEM=power_supply\0".as_slice(), b"\0SUBSYSTEM=remoteproc\0".as_slice()].into_iter()
        .any(|subsystem| bytes.windows(subsystem.len()).any(|part| part == subsystem))
}

mod telemetry;

#[cfg(test)]
mod tests;
