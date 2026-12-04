// SPDX-License-Identifier: MIT

use super::{component_names, graphics, valid_kernel_release, DATA_LIMIT, UFS};
use crate::hardware::ufs;
use crate::state;
use serde::Serialize;
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::ffi::CStr;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const USB_SCHEMA: &str = "org.uke.control.usb.v1";
const COMPRESSION_SCHEMA: &str = "org.uke.control.display.compression.v1";
const MAX_OBJECTS: usize = 256;
const COLLECTION_LOG_LIMIT: u64 = 16 * 1024;
const UFS_LIMIT: u64 = 64 * 1024;

struct Report {
    directory: File,
    partial: bool,
    receipt: Value,
    components: Option<BTreeMap<String, ComponentStatus>>,
    graphics: Option<Value>,
    topology: Option<Value>,
    compression: Option<Value>,
}

fn read_member_bytes(directory: &File, member: &CStr, limit: u64) -> Option<Vec<u8>> {
    // O_PATH lets us reject non-regular files before opening them for reading.
    let fd = unsafe {
        libc::openat(directory.as_raw_fd(), member.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if fd < 0 {
        return None;
    }
    // The descriptor is owned by this function and stays open until the read finishes.
    let member = unsafe { File::from_raw_fd(fd) };
    let metadata = member.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let file = File::open(format!("/proc/self/fd/{}", member.as_raw_fd())).ok()?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    Some(bytes)
}

fn read_member(directory: &File, member: &CStr, limit: u64) -> Option<Value> {
    state::strict_json(&read_member_bytes(directory, member, limit)?, 16).ok()
}

impl Report {
    fn read(path: &Path) -> Result<Self, &'static str> {
        // Normalizing redundant separators keeps O_NOFOLLOW effective on the last component.
        let path: PathBuf = path.components().collect();
        let directory = OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| "cannot open report directory")?;
        let receipt = read_member(&directory, c"collection-state.json", 4096)
            .filter(|value| value["complete"].as_bool() == Some(true))
            .ok_or("report collection is incomplete or its receipt is unreadable")?;
        let partial = receipt["partial"].as_bool().ok_or("report receipt has no partial status")?;
        let graphics = read_member(&directory, c"graphics-stack.json", 64 * 1024)
            .filter(|value| value["available"].as_bool() == Some(true) && value["source"] == graphics::SOURCE);
        let topology = read_member(&directory, c"usb-topology.json", 1024 * 1024)
            .filter(|value| value["schema"] == USB_SCHEMA);
        let compression = read_member(&directory, c"display-compression.json", 64 * 1024)
            .filter(|value| value["schema"] == COMPRESSION_SCHEMA && value["control_available"].as_bool() == Some(true));
        let components = component_status(&directory);
        Ok(Self { directory, partial, receipt, components, graphics, topology, compression })
    }

    fn objects(&self, category: &str) -> Option<&[Value]> {
        let entries = self.topology.as_ref()?.get(category)?.as_array()?;
        (entries.len() <= MAX_OBJECTS && entries.iter().all(Value::is_object)).then_some(entries)
    }

    fn observed(&self) -> [(&'static str, Value); 13] {
        let graphic = |field: &str| self.graphics.as_ref().and_then(|value| value.get(field));
        let version = |field| graphic(field).and_then(Value::as_str).and_then(graphics::version);
        let driver = graphic("driver").and_then(Value::as_str)
            .filter(|driver| graphics::DRIVERS.iter().any(|(_, id, _)| id == driver));
        let software = graphic("software_rendering").and_then(Value::as_bool);
        let count = |category| self.objects(category).map(<[Value]>::len);
        let network = self.objects("usb_network");
        let displays = self.objects("displays").and_then(connected_displays);
        let policy = self.compression.as_ref().and_then(|value| value["policy"].as_str())
            .filter(|policy| matches!(*policy, "off" | "on" | "auto"));
        let dsc = self.compression.as_ref().and_then(|value| value["dsc_active"].as_bool());
        [
            ("kwin_version", json!(version("kwin_version"))),
            ("mesa_version", json!(version("mesa_version"))),
            ("graphics_driver", json!(driver)),
            ("software_rendering", json!(software)),
            ("type_c_ports", json!(count("typec"))),
            ("usb_device_entries", json!(count("usb_devices"))),
            ("usb_interface_entries", json!(count("usb_interfaces"))),
            ("usb_network_interfaces", json!(network.map(<[Value]>::len))),
            ("usb_network_rx_errors", json!(network.and_then(|entries| counter_total(entries, "statistics/rx_errors")))),
            ("usb_network_tx_errors", json!(network.and_then(|entries| counter_total(entries, "statistics/tx_errors")))),
            ("connected_external_displays", json!(displays)),
            ("display_compression_policy", json!(policy)),
            ("display_stream_compression_active", json!(dsc)),
        ]
    }
}

// Later failures take precedence over a process exit recorded before its file was stored.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum ComponentStatus {
    NotRecorded,
    Collected,
    Unavailable,
    Failed,
    Truncated,
    Bounded,
}

fn component_outcome(record: &str) -> Option<ComponentStatus> {
    use ComponentStatus::*;

    match record {
        "bounded=total_time_bytes_or_free_space" => return Some(Bounded),
        "unavailable=true" | "unavailable=unknown_or_ambiguous_graphical_session" => return Some(Unavailable),
        "truncated=true" => return Some(Truncated),
        _ => {}
    }
    let mut fields = record.split(' ');
    let code: u8 = fields.next()?.strip_prefix("exit=")?.parse().ok()?;
    let status = if code == 0 { Collected } else { Failed };
    let Some(elapsed) = fields.next() else { return Some(status); };
    elapsed.strip_prefix("elapsed_ms=")?.parse::<u64>().ok()?;
    match (fields.next(), fields.next()) {
        (None, None) => Some(status),
        (Some("truncated=true"), None) => Some(Truncated),
        _ => None,
    }
}

fn component_status(directory: &File) -> Option<BTreeMap<String, ComponentStatus>> {
    let bytes = read_member_bytes(directory, c"collection.log", COLLECTION_LOG_LIMIT)?;
    let mut components: BTreeMap<_, _> = component_names()
        .map(|name| (name, ComponentStatus::NotRecorded)).collect();
    for line in std::str::from_utf8(&bytes).ok()?.lines() {
        let Some((name, record)) = line.split_once(' ') else { continue; };
        let Some(status) = component_outcome(record) else { continue; };
        if let Some(previous) = components.get_mut(name) {
            *previous = (*previous).max(status);
        } else if status == ComponentStatus::Bounded {
            // A collector can exit successfully and then run out of its storage allowance.
            let name = name.strip_suffix(".log").or_else(|| name.strip_suffix(".error"));
            if let Some(previous) = name.and_then(|name| components.get_mut(name)) {
                *previous = ComponentStatus::Bounded;
            }
        }
    }
    components.values().any(|status| *status != ComponentStatus::NotRecorded).then_some(components)
}

fn compare_components(
    before: Option<&BTreeMap<String, ComponentStatus>>,
    after: Option<&BTreeMap<String, ComponentStatus>>,
) -> Value {
    use ComponentStatus::{Collected, NotRecorded};

    let mut changes = Vec::new();
    let mut missing = Vec::new();
    let mut persistent_issues = Vec::new();
    let mut unchanged_collected = 0;
    // Both maps are initialized from the same allowlist whenever a log is readable.
    for name in before.or(after).into_iter().flat_map(BTreeMap::keys) {
        let previous = before.and_then(|entries| entries.get(name)).copied().unwrap_or(NotRecorded);
        let current = after.and_then(|entries| entries.get(name)).copied().unwrap_or(NotRecorded);
        match (previous, current) {
            (NotRecorded, NotRecorded) => (),
            (NotRecorded, _) | (_, NotRecorded) => {
                missing.push(json!({"component":name, "before":previous, "after":current}));
            }
            (Collected, Collected) => unchanged_collected += 1,
            (previous, current) if previous == current => {
                persistent_issues.push(json!({"component":name, "status":current}));
            }
            _ => {
                let change = match (previous, current) {
                    (Collected, _) => "regression",
                    (_, Collected) => "recovery",
                    _ => "status_changed",
                };
                changes.push(json!({"component":name, "before":previous, "after":current,
                    "change":change}));
            }
        }
    }
    json!({"before_log_available":before.is_some(), "after_log_available":after.is_some(),
        "changes":changes, "missing_outcomes":missing, "persistent_issues":persistent_issues,
        "unchanged_collected":unchanged_collected})
}

fn connected_displays(entries: &[Value]) -> Option<usize> {
    let mut connected = 0;
    for entry in entries {
        match entry["status"].as_str()? {
            "connected" => connected += 1,
            "disconnected" => {}
            _ => return None,
        }
    }
    Some(connected)
}

fn counter_total(entries: &[Value], name: &str) -> Option<u64> {
    if entries.is_empty() {
        return None;
    }
    entries.iter().try_fold(0_u64, |total, entry| {
        let value = entry[name].as_str()?;
        if !(1..=20).contains(&value.len()) || !value.bytes().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        total.checked_add(value.parse().ok()?)
    })
}

struct UfsSnapshot {
    controller: String,
    health: BTreeMap<&'static str, Value>,
    counters: BTreeMap<&'static str, Option<u64>>,
}

impl UfsSnapshot {
    fn read(report: &Report) -> Result<Self, &'static str> {
        if let Some(status) = report.components.as_ref().and_then(|components| components.get(UFS)) {
            if !matches!(status, ComponentStatus::Collected | ComponentStatus::NotRecorded) {
                return Err("unavailable");
            }
        }
        let data = read_member(&report.directory, c"ufs-health.log", UFS_LIMIT)
            .filter(|value| value["schema"] == ufs::HEALTH_SCHEMA && value["read_only"] == true)
            .ok_or("unavailable")?;
        let controllers = data["controllers"].as_array().ok_or("unavailable")?;
        let device = match controllers.as_slice() {
            [device] => device,
            [] => return Err("unavailable"),
            _ => return Err("ambiguous_controller"),
        };
        let controller = device["controller"].as_str().filter(|name| ufs::controller_name(name))
            .ok_or("unavailable")?.to_owned();
        let code = |field: &str| device[field]["code"].as_u64().filter(|code| *code <= u64::from(u8::MAX));
        let health = BTreeMap::from([
            ("pre_eol", ufs::pre_eol(code("pre_eol"))),
            ("device_type_a", ufs::wear(code("device_type_a"))),
            ("device_type_b", ufs::wear(code("device_type_b"))),
            ("write_booster", ufs::wear(code("write_booster"))),
            ("critical_health_events", json!(device["critical_health_events"].as_u64())),
        ]);
        let driver = &device["driver_events"];
        let counts = (driver["unit"] == ufs::DRIVER_EVENT_UNIT).then(|| &driver["counts"]);
        let mut counters: BTreeMap<_, _> = ufs::COUNTERS.iter().map(|&(_, name)| {
            (name, counts.and_then(|counts| counts[name].as_u64()))
        }).collect();
        counters.insert("uic_link_error_count", device["uic_link_error_count"].as_u64());
        Ok(Self { controller, health, counters })
    }

    fn compare(&self, after: &Self) -> Value {
        let health: BTreeMap<_, _> = self.health.iter().map(|(&name, before)| {
            let after = &after.health[name];
            let unavailable = |value: &Value| value.is_null() || value.get("status").is_some_and(|status| status == "unavailable");
            let status = if unavailable(before) || unavailable(after) { "unavailable" }
                else if before == after { "unchanged" }
                else { "changed" };
            (name, json!({"before":before, "after":after, "status":status}))
        }).collect();
        let counters: BTreeMap<_, _> = self.counters.iter().map(|(&name, &before)| {
            let after = after.counters[name];
            let status = match before.zip(after).map(|(before, after)| after.cmp(&before)) {
                Some(Ordering::Greater) => "increased",
                Some(Ordering::Less) => "decreased",
                Some(Ordering::Equal) => "unchanged",
                None => "unavailable",
            };
            (name, json!({"before":before, "after":after, "status":status}))
        }).collect();
        json!({"health":health, "error_counters":counters, "driver_event_unit":ufs::DRIVER_EVENT_UNIT,
            "counter_basis":"snapshot_values_without_driver_epoch"})
    }
}

fn show_ufs(report: &Report) -> Value {
    match UfsSnapshot::read(report) {
        Ok(snapshot) => json!({"status":"available", "health":snapshot.health,
            "error_counters":snapshot.counters, "driver_event_unit":ufs::DRIVER_EVENT_UNIT,
            "counter_basis":"reported_snapshot_values"}),
        Err(status) => json!({"status":status}),
    }
}

fn compare_ufs(before: &Report, after: &Report) -> Value {
    let before = UfsSnapshot::read(before);
    let after = UfsSnapshot::read(after);
    let status = |snapshot: &Result<UfsSnapshot, &'static str>| snapshot.as_ref().err().copied().unwrap_or("available");
    let (match_status, comparison) = match (&before, &after) {
        (Ok(before), Ok(after)) if before.controller == after.controller => ("comparable", before.compare(after)),
        (Ok(_), Ok(_)) => ("different_controller", Value::Null),
        _ => ("unavailable", Value::Null),
    };
    json!({"status":match_status, "before_status":status(&before), "after_status":status(&after),
        "comparison":comparison})
}

pub(super) fn show(path: &Path) -> Result<Value, String> {
    let report = Report::read(path).map_err(|error| format!("Report: {error}"))?;
    let mut observed = serde_json::Map::new();
    let mut unavailable = Vec::new();
    for (field, value) in report.observed() {
        if value.is_null() {
            unavailable.push(field);
        } else {
            observed.insert(field.into(), value);
        }
    }
    let collection = &report.receipt;
    let release = collection["kernel_release"].as_str().filter(|release| {
        release.as_bytes().first().is_some_and(u8::is_ascii_digit) && valid_kernel_release(release)
    });
    let bytes = collection["data_bytes"].as_u64().filter(|bytes| *bytes <= DATA_LIMIT as u64);
    Ok(json!({
        "schema": "org.uke.control.report.show.v1",
        "partial": report.partial,
        "collection": {
            "started_unix_seconds": collection["collection_started_unix_seconds"].as_u64(),
            "elapsed_ms": collection["collection_elapsed_ms"].as_u64(),
            "data_bytes": bytes,
            "kernel_release": release,
        },
        "observed": observed,
        "unavailable_fields": unavailable,
        "component_status": report.components,
        "usb_network_counters": "reported snapshot totals",
        "ufs": show_ufs(&report),
    }))
}

pub(super) fn compare(before: &Path, after: &Path) -> Result<Value, String> {
    let before = Report::read(before).map_err(|error| format!("Before report: {error}"))?;
    let after = Report::read(after).map_err(|error| format!("After report: {error}"))?;
    let mut changes = Vec::new();
    let mut unchanged = Vec::new();
    let mut unavailable = Vec::new();
    for ((field, before), (_, after)) in before.observed().into_iter().zip(after.observed()) {
        if before.is_null() || after.is_null() {
            unavailable.push(json!({"field": field, "before": before, "after": after}));
        } else if before != after {
            changes.push(json!({"field": field, "before": before, "after": after}));
        } else {
            unchanged.push(field);
        }
    }
    Ok(json!({"schema":"org.uke.control.report.compare.v1", "before_partial":before.partial,
        "after_partial":after.partial, "changes":changes, "unchanged_fields":unchanged,
        "unavailable_fields":unavailable, "usb_network_counters":"reported snapshot totals",
        "collection_comparison":compare_components(before.components.as_ref(), after.components.as_ref()),
        "ufs":compare_ufs(&before, &after)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_topology_and_declines_unreadable_or_overflowing_counts() {
        assert_eq!(connected_displays(&[json!({"status":"connected"}), json!({"status":"disconnected"})]), Some(1));
        assert_eq!(connected_displays(&[json!({"status":"unknown"})]), None);
        assert_eq!(counter_total(&[], "rx"), None);
        assert_eq!(counter_total(&[json!({"rx":"2"}), json!({"rx":"14"})], "rx"), Some(16));
        assert_eq!(counter_total(&[json!({"rx":"2"}), json!({"rx":"-1"})], "rx"), None);
        assert_eq!(counter_total(&[json!({"rx": u64::MAX.to_string()}), json!({"rx":"1"})], "rx"), None);
        let report = Report { directory: File::open(".").unwrap(), partial: false, receipt: json!({}), components: None, graphics: None,
            topology: Some(json!({"usb_devices":vec![json!({}); MAX_OBJECTS + 1]})), compression: None };
        assert!(report.objects("usb_devices").is_none());
    }

    #[test]
    fn shows_only_allowlisted_component_outcomes_and_preserves_legacy_reports() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let path = std::env::temp_dir().join(format!("uke-report-component-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let cleanup = Cleanup(path);
        let path = &cleanup.0;
        fs::write(path.join("collection-state.json"), br#"{"complete":true,"partial":true}"#).unwrap();
        assert!(show(path).unwrap()["component_status"].is_null());
        let log = path.join("collection.log");
        fs::write(&log, b"kernel exit=0 elapsed_ms=9\npackages exit=0 elapsed_ms=25\npackages.log bounded=total_time_bytes_or_free_space\n\
                journal-kde unavailable=unknown_or_ambiguous_graphical_session\njournal-boot exit=124 elapsed_ms=4 truncated=true\n\
                firmware.json exit=1\nfirmware.json exit=0\nproc-pressure-cpu.log exit=0\nproc-meminfo.log truncated=true\n\
                deleted-account-id exit=0\nservices exit=0 elapsed_ms=unvalidated\nprocesses exit=0 extra=unvalidated\n").unwrap();
        let shown = show(path).unwrap();
        let status = &shown["component_status"];
        assert_eq!(status["kernel"], "collected");
        assert_eq!(status["packages"], "bounded");
        assert_eq!(status["journal-kde"], "unavailable");
        assert_eq!(status["journal-boot"], "truncated");
        assert_eq!(status["firmware.json"], "failed");
        assert_eq!(status["proc-pressure-cpu.log"], "collected");
        assert_eq!(status["proc-meminfo.log"], "truncated");
        assert_eq!(status["proc-swaps.log"], "not_recorded");
        assert_eq!(status["services"], "not_recorded");
        assert_eq!(status["processes"], "not_recorded");
        assert!(!shown.to_string().contains("deleted-account-id"));
        assert!(!shown.to_string().contains("unvalidated"));
        let compared = compare(path, path).unwrap();
        assert!(compared.get("component_status").is_none());
        assert_eq!(compared["collection_comparison"]["persistent_issues"].as_array().unwrap().len(), 5);
        assert!(!compared.to_string().contains("deleted-account-id"));

        fs::write(&log, vec![b'x'; COLLECTION_LOG_LIMIT as usize + 1]).unwrap();
        assert!(show(path).unwrap()["component_status"].is_null());
        fs::remove_file(&log).unwrap();
        symlink("collection-state.json", &log).unwrap();
        assert!(show(path).unwrap()["component_status"].is_null());
        assert_eq!(compare(path, path).unwrap()["collection_comparison"]["before_log_available"], false);
    }

    #[test]
    fn compares_explicit_collector_changes_and_keeps_unrecorded_outcomes_separate() {
        use ComponentStatus::*;

        let before = BTreeMap::from([
            ("firmware.json".into(), Failed),
            ("graphics-stack.json".into(), Unavailable),
            ("journal-kde".into(), NotRecorded),
            ("kernel".into(), Collected),
            ("packages".into(), Collected),
            ("proc-swaps.log".into(), NotRecorded),
            ("ufs-health".into(), Bounded),
            ("wake.json".into(), Collected),
        ]);
        let after = BTreeMap::from([
            ("firmware.json".into(), Collected),
            ("graphics-stack.json".into(), Unavailable),
            ("journal-kde".into(), Failed),
            ("kernel".into(), Collected),
            ("packages".into(), Truncated),
            ("proc-swaps.log".into(), NotRecorded),
            ("ufs-health".into(), Failed),
            ("wake.json".into(), NotRecorded),
        ]);

        let result = compare_components(Some(&before), Some(&after));
        assert_eq!(result["changes"], json!([
            {"component":"firmware.json", "before":"failed", "after":"collected", "change":"recovery"},
            {"component":"packages", "before":"collected", "after":"truncated", "change":"regression"},
            {"component":"ufs-health", "before":"bounded", "after":"failed", "change":"status_changed"},
        ]));
        assert_eq!(result["missing_outcomes"], json!([
            {"component":"journal-kde", "before":"not_recorded", "after":"failed"},
            {"component":"wake.json", "before":"collected", "after":"not_recorded"},
        ]));
        assert_eq!(result["persistent_issues"], json!([
            {"component":"graphics-stack.json", "status":"unavailable"},
        ]));
        assert_eq!(result["unchanged_collected"], 1);

        let legacy = compare_components(None, Some(&after));
        assert_eq!(legacy["before_log_available"], false);
        assert_eq!(legacy["after_log_available"], true);
        assert_eq!(legacy["changes"], json!([]));
        assert_eq!(legacy["persistent_issues"], json!([]));
        assert_eq!(legacy["missing_outcomes"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn reports_ufs_health_and_compares_only_matching_controller_snapshots() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let path = std::env::temp_dir().join(format!("uke-report-ufs-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let cleanup = Cleanup(path);
        let before_path = cleanup.0.join("before");
        let after_path = cleanup.0.join("after");
        for report in [&before_path, &after_path] {
            fs::create_dir(report).unwrap();
            fs::write(report.join("collection-state.json"), br#"{"complete":true,"partial":true}"#).unwrap();
        }
        let before_file = before_path.join("ufs-health.log");
        let after_file = after_path.join("ufs-health.log");
        let write = |path: &Path, data: &Value| fs::write(path, data.to_string()).unwrap();
        let device = json!({
            "controller":"9999.ufshc", "serial":"private-value",
            "pre_eol":{"code":1,"status":"private-value"},
            "device_type_a":{"code":1,"used_percent_range":[7,17]},
            "device_type_b":{"code":0}, "write_booster":{"code":11},
            "uic_link_error_count":7,
            "driver_events":{"unit":ufs::DRIVER_EVENT_UNIT,"counts":{
                "data_link":3, "transport":5,"fatal":0,"network":"9","private-value":99
            }},
        });
        let before = json!({"schema":ufs::HEALTH_SCHEMA,"read_only":true,"controllers":[device]});
        write(&before_file, &before);
        let shown = show(&before_path).unwrap();
        assert_eq!(shown["ufs"]["status"], "available");
        assert_eq!(shown["ufs"]["health"]["pre_eol"]["status"], "normal");
        assert_eq!(shown["ufs"]["health"]["device_type_a"]["used_percent_range"], json!([0, 10]));
        assert_eq!(shown["ufs"]["health"]["write_booster"]["status"], "exceeded_estimated_lifetime");
        assert_eq!(shown["ufs"]["error_counters"]["fatal"], 0);
        assert!(shown["ufs"]["error_counters"]["network"].is_null());
        assert!(!shown.to_string().contains("private-value"));
        assert!(!shown.to_string().contains("9999.ufshc"));
        assert_eq!(compare(&before_path, &after_path).unwrap()["ufs"]["after_status"], "unavailable");

        let log = before_path.join("collection.log");
        fs::write(&log, b"ufs-health exit=1 elapsed_ms=5\n").unwrap();
        assert_eq!(show(&before_path).unwrap()["ufs"]["status"], "unavailable");
        fs::write(&log, b"ufs-health exit=0 elapsed_ms=7\n").unwrap();

        let mut after = before.clone();
        let controller = &mut after["controllers"][0];
        controller["pre_eol"]["code"] = json!(2);
        controller["device_type_b"]["code"] = json!(256);
        controller["driver_events"]["counts"]["data_link"] = json!(8);
        controller["driver_events"]["counts"]["transport"] = json!(1);
        controller["uic_link_error_count"] = Value::Null;
        write(&after_file, &after);
        let compared = compare(&before_path, &after_path).unwrap();
        let ufs = &compared["ufs"];
        assert_eq!(ufs["status"], "comparable");
        let comparison = &ufs["comparison"];
        assert_eq!(comparison["health"]["pre_eol"]["after"]["status"], "warning");
        assert_eq!(comparison["health"]["device_type_b"]["status"], "unavailable");
        let counters = &comparison["error_counters"];
        assert_eq!(counters["data_link"], json!({"before":3,"after":8,"status":"increased"}));
        assert_eq!(counters["transport"]["status"], "decreased");
        assert_eq!(counters["fatal"]["status"], "unchanged");
        assert_eq!(counters["uic_link_error_count"]["status"], "unavailable");
        assert!(!compared.to_string().contains("9999.ufshc"));

        after["controllers"][0]["driver_events"]["unit"] = json!("wrong_unit");
        write(&after_file, &after);
        assert!(show(&after_path).unwrap()["ufs"]["error_counters"]["data_link"].is_null());
        after["controllers"][0]["controller"] = json!("aaaa.ufs");
        write(&after_file, &after);
        assert_eq!(compare(&before_path, &after_path).unwrap()["ufs"]["status"], "different_controller");
        after["controllers"].as_array_mut().unwrap().push(json!({"controller":"bbbb.ufs"}));
        write(&after_file, &after);
        assert_eq!(show(&after_path).unwrap()["ufs"]["status"], "ambiguous_controller");

        fs::remove_file(&after_file).unwrap();
        symlink(&before_file, &after_file).unwrap();
        assert_eq!(show(&after_path).unwrap()["ufs"]["status"], "unavailable");
    }
}
