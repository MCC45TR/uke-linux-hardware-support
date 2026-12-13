// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::collections::HashSet;
use std::ffi::c_char;
use std::ptr;

const MAX_CONTEXT: usize = 4 * 1024 * 1024;

fn row(title: &str, value: &Value) -> Value {
    json!({"title":title,"value":value})
}

fn message(title: &str, key: &str) -> Value {
    json!({"title":title,"format":"message","value":key})
}

fn measured(title: &str, result: &Value, unit: &str, scale: f64, suffix: &str, coherent: bool, level: bool) -> Value {
    let number = result["value"].as_f64().map(|value| value / scale).filter(|value| {
        coherent && result["errno"].as_f64() == Some(0.0) && result["unit"] == unit && value.is_finite()
            && !matches!(result["validity"].as_str(), Some("stale" | "invalid" | "unavailable"))
            && (!level || (0.0..=100.0).contains(value))
    });
    let mut display = json!({
        "title":title,"format":"fixed","value":number,"suffix":suffix,"precision":if scale == 1.0 { 0 } else { 1 },
    });
    if level {
        if let Some(percent) = number {
            display["progress"] = (percent / 100.0).into();
        }
    }
    display
}

fn battery(id: &str, data: &Value) -> Vec<Value> {
    let coherent = data["provider_verified"] == true && data["snapshot_coherent"] == true;
    if id == "battery.cells" {
        if !coherent {
            return vec![message("cell_readings", "telemetry_unavailable")];
        }
        let mut rows = vec![message("cell_readings", "pack_voltage_only")];
        let topology = &data["reported_cell_topology"];
        let positive = |field: &str| topology[field].as_i64()
            .filter(|&count| count > 0 && i32::try_from(count).is_ok());
        if topology["qualified"] == true {
            if let (Some(series), Some(parallel)) = (positive("series_cells"), positive("parallel_cells")) {
                rows.push(json!({"title":"cell_configuration","format":"topology","value":[series,parallel]}));
            }
        }
        return rows;
    }
    if id == "battery.status" {
        let readings = &data["readings"];
        let mut rows = vec![
            measured("battery_level", &readings["battery.capacity"], "percent", 1.0, " %", coherent, true),
            json!({"title":"battery_state","key":"battery-state",
                "value":if coherent { &readings["battery.status"]["value"] } else { &Value::Null }}),
            measured("temperature", &readings["battery.temp"], "deciC", 10.0, " °C", coherent, false),
            measured("battery_current", &readings["battery.current_now"], "uA_positive_into_battery", 1000.0, " mA", coherent, false),
            measured("battery_pack_voltage", &readings["battery.voltage_now"], "uV", 1000000.0, " V", coherent, false),
            message("measurement_basis", "provider_sample_age"),
        ];
        for entry in &mut rows[3..] {
            entry["detail"] = true.into();
        }
        return rows;
    }
    let mut rows = Vec::new();
    if id == "battery.health" {
        rows.push(row("hardware_cycles", &data["battery.cycle_count"]["value"]));
        let health = &data["health"];
        rows.push(json!({"title":"capacity_retention","suffix":" %",
            "value":health["capacity_retention_percent"].as_f64().filter(|_| health["learned_capacity_qualified"] == true)}));
        for (key, title) in [
            ("battery.charge_full", "full_capacity"), ("battery.charge_full_design", "design_capacity"),
        ] {
            let capacity = &data[key];
            let value = capacity["value"].as_f64()
                .filter(|_| coherent && capacity["unit"] == "uAh" && capacity["errno"].as_f64() == Some(0.0))
                .map(|value| value / 1000.0);
            rows.push(json!({"title":title,"format":"fixed","value":value,"precision":0,"suffix":" mAh"}));
        }
    }
    rows.push(message("cell_health", "not_measured"));
    rows
}

fn component(data: &Value) -> &Value {
    data["components"].as_array().and_then(|entries| entries.first()).map_or(data, |entry| &entry["data"])
}

fn capacity(title: &str, available_title: &str, total: Option<f64>, available: Option<f64>) -> Vec<Value> {
    let (Some(total), Some(available)) = (total, available) else { return Vec::new() };
    if !total.is_finite() || total <= 0.0 || !available.is_finite() || !(0.0..=total).contains(&available) {
        return Vec::new();
    }
    let used = total - available;
    vec![
        json!({"title":title,"format":"used","value":[used,total],"progress":used/total}),
        json!({"title":available_title,"format":"bytes","value":available}),
    ]
}

fn memory_and_storage(id: &str, data: &Value) -> Vec<Value> {
    let data = component(data);
    if id == "overview.storage" {
        return capacity("used_storage", "available_storage", data["root_capacity_bytes"].as_f64(), data["root_available_bytes"].as_f64());
    }
    let mut units = 0;
    let meminfo: String = data["meminfo"].as_str().unwrap_or_default().chars().take_while(|ch| {
        units += ch.len_utf16();
        units <= 16000
    }).collect();
    let amount = |key: &str| meminfo.split('\n').find_map(|line| {
        let (name, text) = line.split_once(':')?;
        if name != key || !text.chars().next().is_some_and(char::is_whitespace) {
            return None;
        }
        let number = text.trim_start().strip_suffix(" kB")?;
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
        number.parse::<f64>().ok().map(|value| value * 1024.0)
    });
    let mut rows = capacity("memory_used", "memory_available", amount("MemTotal"), amount("MemAvailable"));
    if !rows.is_empty() {
        rows.push(message("memory_accounting", "reclaimable_cache"));
    }
    rows
}

fn generic(data: &Value, allowed: &HashSet<&str>, depth: usize, rows: &mut Vec<Value>) {
    if depth > 6 { return; }
    match data {
        Value::Object(object) => {
            let mut fields: Vec<_> = object.iter().collect();
            fields.sort_unstable_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
            for (key, value) in fields {
                if value.is_array() || value.is_object() {
                    generic(value, allowed, depth + 1, rows);
                } else if allowed.contains(key.as_str()) {
                    rows.push(row(key, value));
                }
            }
        }
        Value::Array(array) => {
            for item in array.iter().take(16) {
                generic(item, allowed, depth + 1, rows);
            }
        }
        _ => {}
    }
}

fn information(input: &Value) -> Value {
    let data = &input["data"];
    let id = input["id"].as_str().unwrap_or_default();
    let rows = match id {
        "battery.protocol" => vec![
            row("usb_type", &data["reported_usb_type"]),
            row("negotiated_protocol", &data["negotiated_protocol"]),
            row("negotiated_pd_revision", &data["negotiated_pd_revision"]),
        ],
        id if id.starts_with("battery.") => battery(id, data),
        "flashlight.status" => {
            let torch = &data["flashlight"];
            let state = torch["on"].as_bool().map(|on| if on { "on" } else { "off" });
            vec![
                json!({"title":"current_state","value":state,"primary":state.is_some()}),
                json!({"title":"applied_brightness","value":torch["brightness_percent"].as_f64(),"suffix":" %"}),
                row("available", &torch["available"]),
            ]
        }
        "sensors.list" => data["readings"].as_array().into_iter().flatten().filter_map(|reading| {
            let label = reading["label"].as_str().filter(|label| !label.is_empty())?;
            if reading["value"].is_null() {
                Some(json!({"label":label,"value":reading["status"]}))
            } else {
                Some(json!({"label":label,"value":reading["value"],"unit":reading["unit"].as_str().unwrap_or_default()}))
            }
        }).take(24).collect(),
        "overview.storage" | "overview.workload" => memory_and_storage(id, data),
        _ => {
            let allowed = input["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let mut rows = Vec::new();
            generic(component(data), &allowed, 0, &mut rows);
            return json!({"unique":true,"rows":rows});
        }
    };
    json!({"rows":rows})
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_rows(document: *const u8, length: usize) -> *mut c_char {
    if document.is_null() || length > MAX_CONTEXT {
        return ptr::null_mut();
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(document, length) })
        .map_or(ptr::null_mut(), |input| crate::client::text(information(&input).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_coherent_battery_samples_and_preserves_pack_voltage_semantics() {
        let mut input = json!({"id":"battery.status","data":{
            "provider_verified":true,"snapshot_coherent":true,
            "readings":{"battery.capacity":{"value":73,"unit":"percent","errno":0},
                "battery.temp":{"value":312,"unit":"deciC","errno":0,"validity":"stale"}}
        }});
        let result = information(&input);
        assert_eq!(result["rows"][0]["progress"], 0.73);
        assert!(result["rows"][2]["value"].is_null());
        assert_eq!(result["rows"][3]["detail"], true);
        input["data"]["snapshot_coherent"] = false.into();
        assert!(information(&input)["rows"][0]["value"].is_null());
        input["id"] = "battery.cells".into();
        assert_eq!(information(&input)["rows"][0]["value"], "telemetry_unavailable");
        input["data"]["snapshot_coherent"] = true.into();
        assert_eq!(information(&input)["rows"][0]["value"], "pack_voltage_only");
    }

    #[test]
    fn bounds_selected_facts_and_requires_consistent_capacity_pairs() {
        let generic = information(&json!({"id":"other","keys":["ready"],
            "data":{"path":"/run/private","nested":[{"ready":true,"name":"not reviewed"}]}}));
        assert_eq!(generic["rows"], json!([{"title":"ready","value":true}]));
        let valid = information(&json!({"id":"overview.workload",
            "data":{"meminfo":"MemTotal: 2048 kB\nMemAvailable: 1024 kB\n"}}));
        assert_eq!(valid["rows"][0]["progress"], 0.5);
        let invalid = information(&json!({"id":"overview.storage",
            "data":{"root_capacity_bytes":100,"root_available_bytes":200}}));
        assert_eq!(invalid["rows"], json!([]));
    }
}
