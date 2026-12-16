// SPDX-License-Identifier: MIT

use super::{directories, file_row, ordered_entries, row, Report};
use crate::resource::sample;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

fn group(kind: &str) -> &'static str {
    let kind = kind.to_lowercase();
    if kind.starts_with("cpuss") || kind.strip_prefix("cpu-").is_some_and(|id| {
        id.as_bytes().first().is_some_and(u8::is_ascii_digit)
    }) {
        "CPU die"
    } else if kind.starts_with("gpuss") {
        "GPU die"
    } else if kind.contains("batt") {
        "Battery"
    } else if kind.contains("conn") || kind.contains("usb") {
        "Connector"
    } else if ["charger", "chg", "pmic"].into_iter().any(|name| kind.contains(name)) {
        "Power management"
    } else {
        "Board and peripherals"
    }
}

fn signed(value: &str, scale: f64, min: f64, max: f64) -> Option<f64> {
    let value = value.parse::<f64>().ok()? / scale;
    (min..=max).contains(&value).then_some(value)
}

fn sensor(path: &Path, name: &str, groups: &mut BTreeMap<&str, Vec<Value>>, metrics: &mut serde_json::Map<String, Value>) {
    let bucket = group(name);
    let (data, status) = sample(path);
    let value = signed(&data, 1000.0, -273.15, 300.0);
    let label = value.map_or_else(String::new, |value| format!("{value:.1} °C"));
    let rows = groups.entry(bucket).or_default();
    if rows.len() < 512 {
        rows.push(row(name, &label, status));
    }
    if let Some(value) = value {
        let id = format!("thermal/{bucket}");
        if metrics.get(&id).and_then(Value::as_f64).is_none_or(|previous| value > previous) {
            metrics.insert(id, json!(value));
        }
    }
}

impl Report {
    pub(super) fn thermal(&mut self, sys: &Path) {
        let thermal = sys.join("class/thermal");
        let mut groups = BTreeMap::new();
        let mut seen = HashSet::new();
        let mut providers = HashSet::new();
        let mut thresholds = Vec::new();
        for name in directories(&thermal, |name| name.starts_with("thermal_zone")) {
            let zone = thermal.join(name);
            let label = sample(&zone.join("type")).0;
            if !seen.insert(label.clone()) { continue; }
            if let Ok(provider) = zone.canonicalize() { providers.insert(provider); }
            sensor(&zone.join("temp"), &label, &mut groups, &mut self.metrics);
            let trips = ordered_entries(&zone, |name, path| {
                name.starts_with("trip_point_") && name.ends_with("_temp") && path.is_file()
            });
            for trip in trips {
                if thresholds.len() >= 512 { break; }
                let Some(value) = signed(&sample(&zone.join(&trip)).0, 1000.0, -273.15, 300.0) else { continue };
                let kind = sample(&zone.join(trip.replace("_temp", "_type"))).0;
                thresholds.push(row(&format!("{label} / {kind}"), &format!("{value:.1} °C (informational)"), "available"));
            }
        }

        let hwmon = sys.join("class/hwmon");
        for name in directories(&hwmon, |name| name.starts_with("hwmon")) {
            let monitor = hwmon.join(name);
            if monitor.join("device").canonicalize().is_ok_and(|path| providers.contains(&path)) { continue; }
            let inputs = ordered_entries(&monitor, |name, path| name.starts_with("temp") && name.ends_with("_input") && path.is_file());
            for input in inputs {
                let label = sample(&monitor.join(input.replace("_input", "_label"))).0;
                let provider = sample(&monitor.join("name")).0;
                if seen.contains(&label) || seen.contains(&provider) { continue; }
                let name = if label.is_empty() { format!("{provider} / {input}") } else { label };
                sensor(&monitor.join(input), &name, &mut groups, &mut self.metrics);
                seen.insert(name);
            }
        }
        for (group, rows) in groups {
            self.section(group, rows);
            self.chart(&format!("thermal/{group}"), &format!("{group} maximum"), "°C", 0.0);
        }
        self.section("Kernel thermal thresholds", thresholds);

        let cooling = directories(&thermal, |name| name.starts_with("cooling_device"));
        let rows = cooling.into_iter().take(512).map(|name| {
            let device = thermal.join(name);
            let read = |entry| sample(&device.join(entry)).0;
            row(&read("type"), &format!("state {} / {} (policy levels, not a performance percentage)", read("cur_state"), read("max_state")), "available")
        }).collect();
        self.section("Cooling policy", rows);
        let power = sys.join("power");
        let mut rows = vec![file_row("Advertised suspend modes", &power.join("mem_sleep")),
            row("Qualification", "An advertised mode does not prove physical suspend or wake reliability.", "available")];
        let statistics = power.join("suspend_stats");
        rows.extend(["success", "fail", "last_failed_dev", "last_failed_errno", "last_failed_step", "failed_freeze", "failed_suspend", "failed_resume"]
            .map(|name| file_row(name, &statistics.join(name))));
        rows.push(file_row("Last wake IRQ", &power.join("pm_wakeup_irq")));
        rows.push(file_row("Wakeup event count", &power.join("wakeup_count")));
        self.section("Suspend and wake", rows);

        let supplies = sys.join("class/power_supply");
        for name in directories(&supplies, |_| true) {
            let battery = supplies.join(name);
            if sample(&battery.join("type")).0 != "Battery" { continue; }
            let rows = ["status", "power_now", "current_now", "voltage_now", "temp", "charge_control_start_threshold", "charge_control_end_threshold"]
                .map(|name| file_row(name, &battery.join(name))).to_vec();
            self.section("Battery power", rows);
            let power = signed(&sample(&battery.join("power_now")).0, 1000000.0, -200.0, 200.0);
            let current = signed(&sample(&battery.join("current_now")).0, 1000.0, -30000.0, 30000.0);
            self.metrics.insert("battery/power".into(), json!(power));
            self.chart("battery/power", "Battery reported power", "W", 0.0);
            self.metrics.insert("battery/current".into(), json!(current));
            self.chart("battery/current", "Battery reported current", "mA", 0.0);
        }
    }
}
