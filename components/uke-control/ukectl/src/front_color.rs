// SPDX-License-Identifier: MIT

use crate::overview;
use serde_json::{json, Value};
use std::ffi::CStr;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

const SOURCE: &str = "org.uke.sensors.front-color.v1";
const SCHEMA: &str = "org.uke.control.front-color.v1";
const SAMPLE_WINDOW: u64 = 30_000_000_000;
const PUBLISHER_WINDOW: u64 = 5_000_000_000;
const FIELDS: &[&str] = &[
    "schema", "version", "data_type", "connected", "has_sample", "fresh", "available", "error", "values",
    "status", "timestamp_ticks", "dsp_clock_hz", "dsp_clock_mapping", "received_boottime_ns",
    "published_boottime_ns", "freshness_window_ns", "units", "calibration",
];

fn unavailable(reason: &str) -> Value {
    json!({"schema": SCHEMA, "version": 1, "available": false, "reader_reason": reason,
        "values": [], "units": "unverified", "calibration": "unverified"})
}

fn unsigned(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        let real = value.as_f64()?;
        (real >= 0.0 && real < 18_446_744_073_709_551_616.0 && real.fract() == 0.0).then_some(real as u64)
    })
}

fn lossless_real(value: &Value) -> Option<f64> {
    let real = value.as_f64()?;
    let integer = value.as_i64().map(i128::from).or_else(|| value.as_u64().map(i128::from));
    integer.is_none_or(|integer| real as i128 == integer).then_some(real)
}

fn snapshot(bytes: &[u8], now: u64) -> Option<Value> {
    if bytes.is_empty() || bytes.len() > 4096 || bytes.contains(&0) { return None; }
    let mut value = overview::parse(bytes).ok()?;
    let fields = value.as_object()?;
    if fields.len() != FIELDS.len() || !FIELDS.iter().all(|key| fields.contains_key(*key)) { return None; }
    if value["schema"] != SOURCE || unsigned(&value["version"])? != 1 || value["data_type"] != "cct_front"
        || value["calibration"] != "unverified" || value["units"] != "unverified"
        || value["dsp_clock_mapping"] != "unverified" || !value["dsp_clock_hz"].is_null()
        || unsigned(&value["freshness_window_ns"])? != SAMPLE_WINDOW { return None; }
    let connected = value["connected"].as_bool()?;
    let has_sample = value["has_sample"].as_bool()?;
    let published_available = value["available"].as_bool()?;
    let published_fresh = value["fresh"].as_bool()?;
    let error = value["error"].as_str()?;
    if !matches!(error, "" | "starting" | "awaiting_sample" | "metadata_unavailable" | "transport_unavailable" | "invalid_sample") {
        return None;
    }
    let values = value["values"].as_array()?;
    if values.len() > 16 || has_sample == values.is_empty() || values.iter().any(|item| {
        !lossless_real(item).is_some_and(|number| number.is_finite() && number.abs() <= f32::MAX.into())
    }) { return None; }
    let published = unsigned(&value["published_boottime_ns"])?;
    if published > now { return None; }
    let (received, status) = if has_sample {
        let received = unsigned(&value["received_boottime_ns"])?;
        let status = unsigned(&value["status"])?;
        if !connected || !error.is_empty() || received > published || status > 3 || unsigned(&value["timestamp_ticks"])? == 0 {
            return None;
        }
        (received, status)
    } else {
        if !value["received_boottime_ns"].is_null() || !value["status"].is_null() || !value["timestamp_ticks"].is_null()
            || error.is_empty() || connected != (error == "awaiting_sample") { return None; }
        (0, 0)
    };
    let was_fresh = connected && has_sample && published - received <= SAMPLE_WINDOW;
    if published_fresh != was_fresh || published_available != (was_fresh && status > 0 && error.is_empty()) {
        return None;
    }
    let alive = now - published <= PUBLISHER_WINDOW;
    let fresh = connected && has_sample && now - received <= SAMPLE_WINDOW;
    let available = alive && fresh && status > 0 && error.is_empty();
    let reason = if !alive { "publisher_stale" } else if !connected { "disconnected" }
        else if !has_sample { "awaiting_sample" } else if !fresh { "sample_stale" }
        else if status == 0 { "sample_unreliable" } else { "" };
    value["fresh"] = json!(fresh);
    value["available"] = json!(available);
    value["publisher_alive"] = json!(alive);
    value["reader_boottime_ns"] = json!(now);
    value["reader_reason"] = json!(reason);
    value["source_schema"] = json!(SOURCE);
    value["schema"] = json!(SCHEMA);
    Some(value)
}

fn trusted(file: &File, directory: bool) -> bool {
    file.metadata().is_ok_and(|metadata| {
        metadata.uid() == 0 && if directory {
            metadata.is_dir() && metadata.mode() & 0o7777 == 0o755
        } else {
            metadata.is_file() && metadata.mode() & 0o7777 == 0o644
                && metadata.nlink() == 1 && (1..=4096).contains(&metadata.len())
        }
    })
}

fn open_at(directory: &File, name: &CStr, directory_entry: bool) -> Option<File> {
    let kind = if directory_entry { libc::O_DIRECTORY } else { libc::O_NONBLOCK };
    // The parent fd is pinned, the child is a literal path component and links are refused.
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | kind) };
    (fd >= 0).then(|| unsafe { File::from_raw_fd(fd) })
}

pub fn status() -> Value {
    let run = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open("/run");
    let Ok(run) = run else { return unavailable("untrusted_path") };
    if !trusted(&run, true) { return unavailable("untrusted_path"); }
    let Some(directory) = open_at(&run, c"uke-sensors", true).filter(|file| trusted(file, true)) else {
        return unavailable("not_publishing");
    };
    let Some(file) = open_at(&directory, c"front-color.json", false).filter(|file| trusted(file, false)) else {
        return unavailable("not_publishing");
    };
    let mut bytes = Vec::new();
    if file.take(4097).read_to_end(&mut bytes).is_err() { return unavailable("read_failed"); }
    let Ok(now) = crate::monotonic_ns(libc::CLOCK_BOOTTIME) else { return unavailable("clock_unavailable") };
    snapshot(&bytes, now).unwrap_or_else(|| unavailable("invalid_snapshot"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_publisher_metadata_and_never_promotes_stale_samples() {
        let mut input = json!({
            "schema": SOURCE, "version": 1, "data_type": "cct_front", "connected": true, "has_sample": true,
            "fresh": true, "available": true, "error": "", "values": [36.0], "status": 1, "timestamp_ticks": 1,
            "dsp_clock_hz": null, "dsp_clock_mapping": "unverified", "received_boottime_ns": 1,
            "published_boottime_ns": 100, "freshness_window_ns": SAMPLE_WINDOW,
            "units": "unverified", "calibration": "unverified",
        });
        assert_eq!(snapshot(input.to_string().as_bytes(), 100).unwrap()["available"], true);
        input["values"] = json!([0, 36]);
        assert_eq!(snapshot(input.to_string().as_bytes(), 100).unwrap()["available"], true);
        assert!(lossless_real(&json!(9_007_199_254_740_993_u64)).is_none());
        let stale = snapshot(input.to_string().as_bytes(), 100 + PUBLISHER_WINDOW + 1).unwrap();
        assert_eq!(stale["available"], false);
        assert_eq!(stale["reader_reason"], "publisher_stale");
        input["status"] = json!(9);
        assert!(snapshot(input.to_string().as_bytes(), 100).is_none());
    }
}
