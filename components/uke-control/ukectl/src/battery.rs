// SPDX-License-Identifier: MIT

use crate::{output, process};
pub mod pen;
use serde_json::{json, Map, Value};
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Copy)]
pub enum View {
    Status,
    Health,
    Cells,
    Protocol,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Health => "health",
            Self::Cells => "cells",
            Self::Protocol => "protocol",
        }
    }
}

const USB_TYPES: &[&str] = &[
    "Unknown", "USB SDP", "USB DCP", "USB CDP", "USB ACA", "USB Type-C",
    "USB Power Delivery (revision not reported)", "USB Power Delivery DRP (revision not reported)",
    "USB Power Delivery PPS (revision not reported)",
];

fn view(operation: View, document: &[u8]) -> Result<Value, String> {
    if document.len() > 65536 || document.contains(&0) {
        return Err("Invalid battery report size".into());
    }
    let parsed: Value = serde_json::from_slice(document)
        .map_err(|_| "Battery backend returned malformed data")?;
    if !parsed.is_object() {
        return Err("Battery backend did not return an object".into());
    }

    if matches!(operation, View::Protocol) {
        if parsed["kind"] != "uke_charging_protocol_report" {
            return Err("Unexpected charging protocol backend".into());
        }
        let cache = &parsed["cached_observation"];
        let fresh = parsed["metadata_available"] == true
            && cache["fresh"] == true
            && cache["cache_matches_epochs"] == true;
        let reported = cache["normalized_standard_type"].as_u64()
            .filter(|type_id| fresh && (1..USB_TYPES.len() as u64).contains(type_id))
            .map(|type_id| USB_TYPES[type_id as usize]);
        return Ok(json!({
            "schema": "org.uke.control.battery.v1",
            "view": "protocol",
            "source": "uke-charge-control protocols",
            "fresh": fresh,
            "reported_usb_type": reported,
            "negotiated_protocol": if fresh { &parsed["negotiated_protocol"] } else { &Value::Null },
            "negotiated_pd_revision": if fresh { &parsed["negotiated_pd_revision"] } else { &Value::Null },
            "reason": parsed["reason"],
            "pd_contract": parsed["pd_contract"],
            "reported_usb_type_is_negotiated_version": false,
        }));
    }

    if parsed["schema_version"].as_u64() != Some(1)
        || parsed["kind"] != "uke_battery_snapshot"
        || !parsed["status"].is_string()
    {
        return Err("Unexpected battery observer schema".into());
    }
    let coherent = parsed["provider_verified"] == true && parsed["snapshot_coherent"] == true;
    let fields = if coherent { &parsed["fields"] } else { &Value::Null };
    let electrical = if coherent { &parsed["engineering"] } else { &Value::Null };
    let mut result = Map::new();
    result.insert("schema".into(), json!("org.uke.control.battery.v1"));
    result.insert("view".into(), json!(operation.name()));
    for key in ["status", "provider_verified", "snapshot_coherent", "receipt_boottime_ns", "sample_end_boottime_ns"] {
        result.insert(key.into(), parsed[key].clone());
    }
    if matches!(operation, View::Status) {
        let readings = [
            "battery.status", "battery.present", "battery.capacity", "battery.voltage_now",
            "battery.current_now", "battery.temp", "usb.online", "usb.usb_type",
        ].into_iter().map(|key| (key.into(), fields[key].clone())).collect();
        result.insert("readings".into(), Value::Object(readings));
    }
    if !matches!(operation, View::Cells) {
        for key in ["health", "health_provenance"] {
            result.insert(key.into(), if coherent { parsed[key].clone() } else { Value::Null });
        }
        for key in ["battery.cycle_count", "battery.charge_full", "battery.charge_full_design"] {
            result.insert(key.into(), fields[key].clone());
        }
    }
    result.insert("reported_cell_topology".into(), electrical["cell_topology"].clone());
    result.insert("individual_cell_measurement".into(), json!(false));
    result.insert("individual_cell_health".into(), Value::Null);
    result.insert("cell_health_reason".into(), json!("individual_cell_health_not_exported_by_battery_backend"));
    Ok(Value::Object(result))
}

pub fn query(operation: View, json: bool) -> Result<(String, u8), String> {
    let protocol = matches!(operation, View::Protocol);
    let helper = if protocol { "/usr/libexec/uke-charge-control" } else { "/usr/bin/uke-battery" };
    let trusted = match fs::symlink_metadata(helper) {
        Ok(attrs) => attrs.is_file() && attrs.uid() == 0 && attrs.mode() & 0o022 == 0,
        Err(error) if !protocol && error.kind() == io::ErrorKind::NotFound => {
            let missing = b"{\"available\":false,\"reason\":\"install_uke_battery_observer_for_battery_reports\"}\n";
            return Ok((output::result(missing, json)?, 69));
        }
        Err(_) if !protocol => return Err("Cannot inspect the battery observer".into()),
        Err(_) => false,
    };
    if !trusted {
        return Err(if protocol { "Install the reviewed uke-charge-control backend" } else { "The battery observer executable is not trusted" }.into());
    }
    let mut command = Command::new(helper);
    if protocol {
        command.arg("protocols");
    }
    let (status, bytes) = process::capture(&mut command, Duration::from_secs(10), 65536)
        .map_err(|error| format!("Cannot read battery report: {error}"))?;
    let formatted = if status.success() {
        view(operation, &bytes)?.to_string().into_bytes()
    } else if protocol {
        view(operation, &bytes).map_or(bytes, |value| value.to_string().into_bytes())
    } else {
        bytes
    };
    let code = status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default()) as u8;
    Ok((output::result(&formatted, json)?, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_protocol_and_incoherent_pack_values_are_unavailable() {
        let stale = br#"{"kind":"uke_charging_protocol_report","metadata_available":true,"cached_observation":{"fresh":true,"cache_matches_epochs":false,"normalized_standard_type":6},"negotiated_pd_revision":"fixture"}"#;
        let protocol = view(View::Protocol, stale).unwrap();
        assert_eq!(protocol["fresh"], false);
        assert!(protocol["reported_usb_type"].is_null());
        assert!(protocol["negotiated_pd_revision"].is_null());
        let pack = br#"{"schema_version":1,"kind":"uke_battery_snapshot","status":"ok","provider_verified":true,"snapshot_coherent":false,"health":{"reported":90},"fields":{"battery.capacity":70}}"#;
        let status = view(View::Status, pack).unwrap();
        assert!(status["readings"]["battery.capacity"].is_null());
        assert!(status["health"].is_null());
        assert!(status["individual_cell_health"].is_null());
        assert!(view(View::Status, b"{}\0").is_err());
    }
}
