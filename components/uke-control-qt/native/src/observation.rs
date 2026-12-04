// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::{c_char, CStr};
use std::ptr;

const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_ROWS: usize = 2000;
const MAX_DEPTH: u32 = 16;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Status {
    exit_status: i32,
    running: bool,
    cancelled: bool,
    timed_out: bool,
    truncated: bool,
}

fn children(rows: &mut Vec<Value>, value: &Value, depth: u32) {
    match value {
        Value::Object(object) => {
            let mut fields: Vec<_> = object.iter().collect();
            fields.sort_unstable_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
            for (key, value) in fields {
                if rows.len() == MAX_ROWS {
                    break;
                }
                row(rows, key, value, depth);
            }
        }
        Value::Array(array) => {
            for (index, value) in array.iter().enumerate() {
                if rows.len() == MAX_ROWS {
                    break;
                }
                row(rows, &index.to_string(), value, depth);
            }
        }
        _ => {}
    }
}

fn row(rows: &mut Vec<Value>, key: &str, value: &Value, depth: u32) {
    let (kind, display) = match value {
        Value::Array(array) => ("array", json!(array.len())),
        Value::Object(object) => ("object", json!(object.len())),
        _ => ("scalar", value.clone()),
    };
    rows.push(json!({"key": key, "depth": depth, "kind": kind, "value": display}));
    if depth < MAX_DEPTH && rows.len() < MAX_ROWS {
        children(rows, value, depth + 1);
    }
}

fn parse(output: &[u8]) -> Option<Value> {
    serde_json::from_slice(output.strip_prefix(b"\xef\xbb\xbf").unwrap_or(output)).ok()
}

fn view(action: &[u8], output: &[u8], status: Status) -> Value {
    let document = parse(output).filter(|value| value.is_object() || value.is_array());
    let unavailable = !status.running && !status.cancelled && status.exit_status == 0
        && document.as_ref().is_some_and(|value| value.get("available") == Some(&Value::Bool(false)));
    let failed = status.exit_status != 0 && !status.running && !status.cancelled;
    let state = if unavailable { "unavailable" }
        else if status.running { "running" }
        else if status.cancelled { "cancelled" }
        else if status.timed_out { "timed_out" }
        else if failed { "failed" }
        else { "complete" };
    let icon = match state {
        "running" => "view-refresh",
        "cancelled" => "media-playback-stop",
        "complete" => "dialog-ok",
        _ => "dialog-warning",
    };
    let notice = if unavailable { "unavailable" }
        else if status.cancelled { "cancelled" }
        else if status.timed_out { "timed_out" }
        else if failed { "failed" }
        else if !status.running && output.is_empty() { "empty" }
        else { "" };
    let mut rows = Vec::new();
    match &document {
        Some(value @ Value::Array(_)) => row(&mut rows, "Result", value, 0),
        Some(value) => children(&mut rows, value, 0),
        None => {}
    }
    let text_result = document.is_none() && !output.is_empty();
    let boot_report = document.filter(|value| action == b"update.status"
        && value.get("schema").and_then(Value::as_str) == Some("org.uke.control.update-status.v1")
        && value.get("available").and_then(Value::as_bool) == Some(true));
    json!({
        "state": state, "icon": icon, "notice": notice, "failed": failed,
        "limit_reached": rows.len() == MAX_ROWS, "truncated": status.truncated,
        "text_result": text_result, "rows": rows, "boot_report": boot_report,
    })
}

fn settings_data(action: &[u8], output: &[u8], status: Status) -> Option<Value> {
    if status.running || status.exit_status != 0 || status.cancelled || status.timed_out || status.truncated {
        return None;
    }
    let mut value = parse(output).filter(Value::is_object)?;
    if action.starts_with(b"kernel.") && value["schema"] == "org.uke.qt.kernel-information.v1" {
        return Some(if value["data"].is_object() { value["data"].take() } else { json!({}) });
    }
    Some(value)
}

unsafe fn input<'a>(
    action: *const c_char, output: *const u8, length: usize,
) -> Option<(&'a [u8], &'a [u8])> {
    if action.is_null() || output.is_null() || length > MAX_OUTPUT {
        return None;
    }
    Some(unsafe { (CStr::from_ptr(action).to_bytes(), std::slice::from_raw_parts(output, length)) })
}

/// # Safety
/// The action must be NUL terminated, and output must contain length readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_observation_view(
    action: *const c_char,
    output: *const u8,
    length: usize,
    status: Status,
) -> *mut c_char {
    let Some((action, output)) = (unsafe { input(action, output, length) }) else {
        return ptr::null_mut();
    };
    crate::client::text(view(action, output, status).to_string())
}

/// # Safety
/// The action must be NUL terminated, and output must contain length readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_observation(
    action: *const c_char, output: *const u8, length: usize, status: Status,
) -> *mut c_char {
    let Some((action, output)) = (unsafe { input(action, output, length) }) else {
        return ptr::null_mut();
    };
    settings_data(action, output, status).map_or(ptr::null_mut(), |value| crate::client::text(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presents_typed_rows_in_qt_order_with_depth_and_count_bounds() {
        let report = view(b"status", br#"{"z":null,"a":{"value":0},"array":[false,2.5]}"#, Status::default());
        assert_eq!(report["rows"], json!([
            {"key":"a","depth":0,"kind":"object","value":1},
            {"key":"value","depth":1,"kind":"scalar","value":0},
            {"key":"array","depth":0,"kind":"array","value":2},
            {"key":"0","depth":1,"kind":"scalar","value":false},
            {"key":"1","depth":1,"kind":"scalar","value":2.5},
            {"key":"z","depth":0,"kind":"scalar","value":null},
        ]));
        let wide = Value::Array(vec![Value::Null; MAX_ROWS + 1]).to_string();
        let report = view(b"status", wide.as_bytes(), Status::default());
        assert_eq!(report["rows"].as_array().unwrap().len(), MAX_ROWS);
        assert_eq!(report["limit_reached"], true);
        let deep = (0..30).fold(Value::Null, |child, _| Value::Array(vec![child])).to_string();
        assert_eq!(view(b"status", deep.as_bytes(), Status::default())["rows"].as_array().unwrap().len(), 17);
    }

    #[test]
    fn preserves_boot_reports_and_distinguishes_partial_and_unavailable_reads() {
        let boot = br#"{"schema":"org.uke.control.update-status.v1","available":true,"slots":[]}"#;
        let complete = view(b"update.status", boot, Status::default());
        assert_eq!(complete["boot_report"], serde_json::from_slice::<Value>(boot).unwrap());
        assert_eq!(complete["state"], "complete");
        assert!(view(b"status", boot, Status::default())["boot_report"].is_null());
        let missing = br#"{"available":false}"#;
        assert_eq!(view(b"status", missing, Status::default())["state"], "unavailable");
        let cancelled = Status { exit_status: 130, cancelled: true, truncated: true, ..Status::default() };
        let result = view(b"status", b"partial text", cancelled);
        assert_eq!(result["state"], "cancelled");
        assert_eq!(result["failed"], false);
        assert_eq!(result["truncated"], true);
        assert_eq!(result["text_result"], true);
        let stalled = Status { exit_status: -1, running: true, timed_out: true, ..Status::default() };
        let result = view(b"status", missing, stalled);
        assert_eq!(result["state"], "running");
        assert_eq!(result["notice"], "timed_out");
    }

    #[test]
    fn settings_accepts_only_completed_objects_and_unwraps_only_kernel_reports() {
        let envelope = br#"{"schema":"org.uke.qt.kernel-information.v1","data":{"enabled":false}}"#;
        let normal = Status::default();
        assert_eq!(settings_data(b"kernel.dock", envelope, normal), Some(json!({"enabled":false})));
        assert_eq!(settings_data(b"status", envelope, normal).unwrap()["data"], json!({"enabled":false}));
        assert!(settings_data(b"status", b"[]", normal).is_none());
        assert!(settings_data(b"status", b"{}", Status { truncated: true, ..normal }).is_none());
        assert!(settings_data(b"status", b"{}", Status { exit_status: 30, ..normal }).is_none());
    }
}
