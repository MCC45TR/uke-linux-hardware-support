// SPDX-License-Identifier: MIT

use crate::sysfs::Sysfs;
use serde_json::{json, Map, Value};
use std::path::Path;

const COUNTERS: &[(&str, &str)] = &[
    ("PHY Adapter Layer errors (except LINERESET)", "phy_adapter"),
    ("Data Link Layer errors", "data_link"),
    ("Network Layer errors", "network"),
    ("Transport Layer errors", "transport"),
    ("Generic DME errors", "dme"),
    ("Auto-hibernate errors", "auto_hibernate"),
    ("IS Fatal errors (CEFES, SBFES, HCFES, DFES)", "fatal"),
    ("DME Link Startup errors", "link_startup"),
    ("PM Resume errors", "resume"),
    ("PM Suspend errors", "suspend"),
    ("Logical Unit Resets", "logical_unit_resets"),
    ("Host Resets", "host_resets"),
    ("SCSI command aborts", "scsi_command_aborts"),
];

fn number(text: &str) -> Option<u64> {
    let text = text.trim_ascii();
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn flag(text: &str) -> Option<bool> {
    match text.trim_ascii() {
        "true" => Some(true),
        "false" => Some(false),
        text => match number(text) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
    }
}

fn maintenance(sys: &Sysfs, controller: &Path) -> Result<Value, String> {
    let read = |name: &str| sys.attribute(&controller.join(name));
    let value = |name| read(name).map(|value| value.as_deref().and_then(number));
    let boolean = |name| read(name).map(|value| value.as_deref().and_then(flag));

    let buffer_type_code = value("device_descriptor/wb_type")?;
    let buffer_type = match buffer_type_code {
        Some(0) => "dedicated",
        Some(1) => "shared",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let flush_code = value("attributes/wb_flush_status")?;
    let flush_status = match flush_code {
        Some(0) => "idle",
        Some(1) => "in_progress",
        Some(2) => "stopped_prematurely",
        Some(3) => "completed",
        Some(4) => "failed",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let background_code = value("attributes/bkops_status")?;
    let background_status = match background_code {
        Some(0) => "no_operation_required",
        Some(1) => "non_critical",
        Some(2) => "performance_impact",
        Some(3) => "critical",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let deciles_as_percent = |value: u64| (value <= 10).then(|| value * 10);

    Ok(json!({
        "write_booster": {
            "supported_by_host_device_pair": boolean("capabilities/write_booster")?,
            "kernel_enabled": boolean("wb_on")?,
            "device_enabled": boolean("flags/wb_enable")?,
            "buffer_type_code": buffer_type_code,
            "buffer_type": buffer_type,
            "shared_buffer_allocation_units": value("device_descriptor/wb_shared_alloc_units")?,
            "current_buffer_allocation_units": value("attributes/wb_cur_buf")?,
            "available_buffer_percent": value("attributes/wb_avail_buf")?.and_then(deciles_as_percent),
            "flush_threshold_percent": value("wb_flush_threshold")?.and_then(deciles_as_percent),
            "kernel_flush_enabled": boolean("enable_wb_buf_flush")?,
            "device_flush_enabled": boolean("flags/wb_flush_en")?,
            "device_flush_during_hibern8": boolean("flags/wb_flush_during_h8")?,
            "flush_status_code": flush_code,
            "flush_status": flush_status,
        },
        "background_operations": {
            "device_enabled": boolean("flags/bkops_enable")?,
            "status_code": background_code,
            "status": background_status,
        },
        "auto_hibern8_us": value("auto_hibern8")?,
    }))
}

fn wear(code: Option<u64>) -> Value {
    let used_percent_range = match code {
        Some(value @ 1..=10) => Some([(value - 1) * 10, value * 10]),
        _ => None,
    };
    let status = match code {
        None | Some(0) => "unavailable",
        Some(1..=10) => "estimated_range",
        Some(11) => "exceeded_estimated_lifetime",
        Some(_) => "reserved_code",
    };
    json!({"code":code, "status":status, "used_percent_range":used_percent_range})
}

fn counters(stats: Option<&str>) -> Map<String, Value> {
    let values = stats.unwrap_or_default().lines();
    COUNTERS.iter().map(|(label, key)| {
        let mut matched = values.clone().filter_map(|line| {
            let (name, count) = line.split_once(':')?;
            (name.trim_ascii() == *label).then_some(count)
        });
        let value = matched.next().and_then(|count| count.trim_ascii().parse::<u64>().ok());
        let value = match matched.next() {
            Some(_) => None,
            None => value,
        };
        ((*key).into(), json!(value))
    }).collect()
}

pub fn health(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let driver = sys.root().join("sys/bus/platform/drivers/ufshcd-qcom");
    let devices = sys.root().join("sys/devices");
    let debug = sys.root().join("sys/kernel/debug/ufshcd");
    let mut controllers = Vec::new();
    for path in sys.entries(&driver)? {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
        let Some((address, suffix)) = name.split_once('.') else { continue };
        if !matches!(suffix, "ufs" | "ufshc") || address.is_empty()
            || !address.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            continue;
        }
        let Some(path) = sys.resolve(&path).filter(|path| path.starts_with(&devices)) else {
            continue;
        };
        let field = |name| sys.attribute(&path.join(name)).map(|value| value.as_deref().and_then(number));
        let eol = field("health_descriptor/eol_info")?;
        let status = match eol {
            None | Some(0) => "unavailable",
            Some(1) => "normal",
            Some(2) => "warning",
            Some(3) => "urgent",
            Some(_) => "reserved_code",
        };
        let stats_path = debug.join(name).join("stats");
        let stats = match sys.resolve(&stats_path).filter(|resolved| resolved == &stats_path) {
            Some(path) => sys.attribute(&path)?,
            None => None,
        };
        let events = counters(stats.as_deref());
        let availability = if events.values().all(Value::is_null) {
            "unavailable"
        } else if events.values().any(Value::is_null) {
            "partial"
        } else {
            "available"
        };
        controllers.push(json!({
            "controller":name,
            "pre_eol":{"code":eol,"status":status},
            "device_type_a":wear(field("health_descriptor/life_time_estimation_a")?),
            "device_type_b":wear(field("health_descriptor/life_time_estimation_b")?),
            "write_booster":wear(field("attributes/wb_life_time_est")?),
            "maintenance":maintenance(&sys, &path)?,
            "critical_health_events":field("critical_health")?,
            "uic_link_error_count":field("uic_link_error_count")?,
            "driver_events":{"availability":availability,"unit":"events_since_driver_initialization","counts":events},
        }));
    }
    Ok(json!({"schema":"org.uke.control.hardware.ufs-health.v1","read_only":true,"controllers":controllers}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ufs_distinguishes_wear_ranges_missing_values_and_zero_errors() {
        assert_eq!(wear(number("0x00000001"))["used_percent_range"], json!([0, 10]));
        assert_eq!(wear(number("0x0a"))["used_percent_range"], json!([90, 100]));
        assert_eq!(wear(number("0x0b"))["status"], "exceeded_estimated_lifetime");
        assert_eq!(wear(Some(0))["status"], "unavailable");
        assert_eq!(wear(Some(255))["status"], "reserved_code");
        let events = counters(Some("Data Link Layer errors: 0\nPM Suspend errors : 3\nHost Resets: 2\nHost Resets: 8\n"));
        assert_eq!(events["data_link"], 0);
        assert_eq!(events["suspend"], 3);
        assert!(events["host_resets"].is_null());
        assert!(events["transport"].is_null());
    }
}
