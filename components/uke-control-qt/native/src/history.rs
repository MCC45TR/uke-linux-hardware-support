// SPDX-License-Identifier: MIT

use crate::client;
use crate::task_io::Worker;
use ashpd::zbus::{zvariant::{OwnedObjectPath, OwnedValue}, Connection, Message};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::c_char;
use std::ptr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_INPUT: usize = 4096;
const MAX_RECORDS: usize = 720;
const MAX_DEVICES: usize = 32;
const SERVICE: &str = "org.freedesktop.UPower";
const MANAGER_PATH: &str = "/org/freedesktop/UPower";
const DEVICE_INTERFACE: &str = "org.freedesktop.UPower.Device";
const DEVICE_PREFIX: &str = "/org/freedesktop/UPower/devices/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HistoryReading {
    time: i64,
    percent: f64,
    state: u32,
}

fn normalise(readings: &[HistoryReading], start: i64, end: i64) -> Option<Value> {
    if !end.checked_sub(start).is_some_and(|seconds| (1..=86400).contains(&seconds)) {
        return None;
    }

    let mut readings: Vec<_> = readings.iter().filter(|reading| {
        (start..=end).contains(&reading.time)
            && (0.0..=100.0).contains(&reading.percent)
            && reading.state <= 6
    }).collect();
    readings.sort_by_key(|reading| reading.time);
    let most_recent = readings.len().saturating_sub(MAX_RECORDS);

    let mut segments = Vec::new();
    let mut segment = Vec::new();
    let (mut previous, mut first, mut last) = (-1, 0, 0);
    let (mut points, mut gaps) = (0, 0);
    for reading in &readings[most_recent..] {
        let time = reading.time;
        // Unknown markers, duplicate timestamps and uncovered spans break the line.
        let omitted = reading.state == 0 || time == previous;
        if omitted || (previous >= 0 && time - previous > 1800) {
            if !segment.is_empty() {
                segments.push(std::mem::take(&mut segment));
            }
            gaps += 1;
        }
        previous = time;
        if omitted {
            continue;
        }
        if first == 0 {
            first = time;
        }
        last = time;
        points += 1;
        segment.push(json!({"time": time, "value": reading.percent, "state": reading.state}));
    }
    if !segment.is_empty() {
        segments.push(segment);
    }
    Some(json!({
        "busy": false, "available": points >= 2, "segments": segments, "points": points,
        "gaps": gaps, "start": start, "end": end, "first": first, "last": last,
    }))
}

fn plausible_device(path: &str) -> bool {
    path.strip_prefix(DEVICE_PREFIX).is_some_and(|name| !name.is_empty() &&
        name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
}

fn has_local_battery_history(properties: &HashMap<String, OwnedValue>) -> bool {
    properties.get("Type").and_then(|value| u32::try_from(value).ok()) == Some(2)
        && properties.get("PowerSupply").and_then(|value| bool::try_from(value).ok()) == Some(true)
        && properties.get("HasHistory").and_then(|value| bool::try_from(value).ok()) == Some(true)
}

async fn call(
    bus: &Connection, path: &str, interface: &str, method: &str,
    args: &(impl serde::Serialize + ashpd::zbus::zvariant::DynamicType),
) -> Option<Message> {
    tokio::time::timeout(REQUEST_TIMEOUT, bus.call_method(Some(SERVICE), path, Some(interface), method, args))
        .await.ok()?.ok()
}

pub enum Readback {
    Report(Value),
    ServiceUnavailable,
    Missing,
    Multiple,
    Invalid,
}

async fn read_history(seconds: u32) -> Readback {
    let Ok(Ok(bus)) = tokio::time::timeout(REQUEST_TIMEOUT, Connection::system()).await else {
        return Readback::ServiceUnavailable;
    };
    let Some(paths) = call(&bus, MANAGER_PATH, SERVICE, "EnumerateDevices", &()).await
        .and_then(|message| message.body().deserialize::<Vec<OwnedObjectPath>>().ok()) else {
        return Readback::ServiceUnavailable;
    };
    let mut found = None;
    for path in paths.iter().map(|path| path.as_str()).filter(|path| plausible_device(path)).take(MAX_DEVICES) {
        let properties = call(&bus, path, "org.freedesktop.DBus.Properties", "GetAll", &(DEVICE_INTERFACE,)).await
            .and_then(|message| message.body().deserialize::<HashMap<String, OwnedValue>>().ok());
        if properties.as_ref().is_some_and(has_local_battery_history) {
            if found.replace(path).is_some() {
                return Readback::Multiple;
            }
        }
    }
    let Some(path) = found else { return Readback::Missing };
    let Ok(end) = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs() as i64) else {
        return Readback::Invalid;
    };
    let reply = call(&bus, path, DEVICE_INTERFACE, "GetHistory", &("charge", seconds, MAX_RECORDS as u32)).await;
    let rows = reply.and_then(|message| message.body().deserialize::<Vec<(u32, f64, u32)>>().ok()).unwrap_or_default();
    let readings: Vec<_> = rows.into_iter().take(MAX_INPUT)
        .map(|(time, percent, state)| HistoryReading { time: time.into(), percent, state }).collect();
    normalise(&readings, end - i64::from(seconds), end).map_or(Readback::Invalid, Readback::Report)
}

pub type Job = Worker<Readback>;

#[repr(u32)]
pub enum Status {
    Pending,
    Report,
    ServiceUnavailable,
    Missing,
    Multiple,
    Invalid,
}

#[repr(C)]
pub struct Reply {
    report: *mut c_char,
    status: Status,
}

#[no_mangle]
pub extern "C" fn uke_qt_battery_history_start(seconds: u32) -> *mut Job {
    if !matches!(seconds, 3600 | 86400) {
        return ptr::null_mut();
    }
    Worker::start("uke-battery-history", read_history(seconds)).map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)))
}

#[no_mangle]
pub extern "C" fn uke_qt_battery_history_fd(job: &Job) -> i32 {
    job.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_battery_history_take(job: &Job) -> Reply {
    let mut report = ptr::null_mut();
    let status = match job.take() {
        Some(Readback::Report(value)) => {
            report = client::text(value.to_string());
            Status::Report
        }
        Some(Readback::ServiceUnavailable) => Status::ServiceUnavailable,
        Some(Readback::Missing) => Status::Missing,
        Some(Readback::Multiple) => Status::Multiple,
        Some(Readback::Invalid) => Status::Invalid,
        None => Status::Pending,
    };
    Reply { report, status }
}

/// # Safety
/// Drop this handle once after detaching its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_battery_history_drop(job: *mut Job) {
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) });
    }
}

/// # Safety
/// A nonempty input points to `count` initialized readings for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_battery_history(
    readings: *const HistoryReading,
    count: usize,
    start: i64,
    end: i64,
) -> *mut c_char {
    if count > MAX_INPUT || (readings.is_null() && count != 0) {
        return std::ptr::null_mut();
    }
    let readings = if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(readings, count) } };
    normalise(readings, start, end).map_or(std::ptr::null_mut(), |report| client::text(report.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_only_admits_upower_device_paths_and_rechargeable_local_sources() {
        assert!(plausible_device("/org/freedesktop/UPower/devices/battery_BAT0"));
        for path in ["", "/org/freedesktop/UPower/devices/", "/org/freedesktop/UPower/devices/share/child",
            "/org/freedesktop/UDisks2/devices/battery_BAT0", "/org/freedesktop/UPower/devices/a-b"] {
            assert!(!plausible_device(path));
        }
        let mut properties = HashMap::from([
            ("Type".to_owned(), OwnedValue::from(2u32)),
            ("PowerSupply".to_owned(), OwnedValue::from(true)),
            ("HasHistory".to_owned(), OwnedValue::from(true)),
        ]);
        assert!(has_local_battery_history(&properties));
        properties.insert("HasHistory".into(), OwnedValue::from(false));
        assert!(!has_local_battery_history(&properties));
    }

    #[test]
    fn history_window_rejects_overflow_and_retains_the_latest_records() {
        assert!(normalise(&[], i64::MIN, i64::MAX).is_none());
        let readings: Vec<_> = (1..=721).map(|time| HistoryReading { time, percent: 0.0, state: 1 }).collect();
        let report = normalise(&readings, 1, 721).unwrap();
        assert_eq!(report["first"], 2);
        assert_eq!(report["last"], 721);
        assert_eq!(report["points"], 720);
        assert_eq!(report["segments"][0][0]["value"], 0.0);
    }
}
