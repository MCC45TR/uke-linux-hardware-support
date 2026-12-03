// SPDX-License-Identifier: MIT

use crate::client::text;
use serde_json::Value;
use std::ffi::c_char;
use std::ptr;

pub(super) const MAX_REPLY: usize = 65536;

fn object(bytes: &[u8]) -> Option<Value> {
    if bytes.len() > MAX_REPLY {
        return None;
    }
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value.is_object().then_some(value)
}

fn status(bytes: &[u8], simulation: bool) -> Option<Value> {
    let report = object(bytes)?;
    (simulation || report["schema"] == "org.uke.waydroid-installer.v1").then_some(report)
}

fn failure(report: &Value) -> &str {
    report["error"].as_str().unwrap_or("request-failed")
}

#[derive(Debug, Eq, PartialEq)]
enum RequestOutcome {
    Complete,
    Error(String),
    GoogleId(String),
}

fn request(bytes: &[u8], code: i32, normal_exit: bool, google_id: bool) -> RequestOutcome {
    if matches!(code, 126 | 127) {
        return RequestOutcome::Error("authorization-cancelled".into());
    }
    if code != 0 || !normal_exit {
        return RequestOutcome::Error(failure(&object(bytes).unwrap_or(Value::Null)).into());
    }
    if !google_id {
        return RequestOutcome::Complete;
    }
    let reply = object(bytes).unwrap_or(Value::Null);
    if let Some(value) = reply["android_id"].as_str().filter(|value| {
        (1..=20).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
    }) {
        return RequestOutcome::GoogleId(value.into());
    }
    RequestOutcome::Error("google-id-unavailable".into())
}

#[repr(C)]
pub struct Status {
    document: *mut c_char,
    error: *mut c_char,
    busy: bool,
    launch_ready: bool,
    google_ready: bool,
}

impl Status {
    pub(super) fn project(bytes: &[u8], simulation: bool) -> Self {
        let Some(report) = status(bytes, simulation) else {
            return Self {
                error: text("status-unavailable".into()),
                ..Self::empty()
            };
        };
        let ready = report["ready"] == true;
        Self {
            document: text(report.to_string()),
            error: if report["phase"] == "failed" { text(failure(&report).into()) } else { ptr::null_mut() },
            busy: report["busy"] == true,
            launch_ready: ready && report["kernel_ready"] == true,
            google_ready: ready && report["variant"] == "GAPPS",
        }
    }

    pub(super) fn empty() -> Self {
        Self {
            document: ptr::null_mut(), error: ptr::null_mut(),
            busy: false, launch_ready: false, google_ready: false,
        }
    }
}

#[repr(C)]
pub struct RequestReply {
    error: *mut c_char,
    google_id: *mut c_char,
}

impl RequestReply {
    pub(super) fn project(bytes: &[u8], code: i32, normal_exit: bool, google_id: bool) -> Self {
        match request(bytes, code, normal_exit, google_id) {
            RequestOutcome::Complete => Self::empty(),
            RequestOutcome::Error(error) => Self::failure(&error),
            RequestOutcome::GoogleId(value) => Self { google_id: text(value), ..Self::empty() },
        }
    }

    pub(super) fn failure(reason: &str) -> Self {
        Self { error: text(reason.into()), ..Self::empty() }
    }

    pub(super) fn empty() -> Self {
        Self { error: ptr::null_mut(), google_id: ptr::null_mut() }
    }
}

// Return an empty slice before trying to construct an oversized input slice.
unsafe fn payload<'a>(data: *const u8, size: usize) -> &'a [u8] {
    if data.is_null() || size > MAX_REPLY {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(data, size) }
    }
}

/// # Safety
/// Non-null data of at most MAX_REPLY bytes must remain readable during the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_waydroid_status(
    data: *const u8,
    size: usize,
    simulation: bool,
) -> Status {
    Status::project(unsafe { payload(data, size) }, simulation)
}

/// # Safety
/// Non-null arguments and their lengths describe buffers readable for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_waydroid_check_edition(
    existing: *const u8,
    existing_size: usize,
    requested: *const u8,
    requested_size: usize,
) -> u32 {
    if (existing.is_null() && existing_size != 0) || requested.is_null() || existing_size > MAX_REPLY {
        return 0;
    }
    let (Ok(existing), Ok(requested)) = (std::str::from_utf8(unsafe { payload(existing, existing_size) }),
        std::str::from_utf8(unsafe { payload(requested, requested_size) })) else { return 0; };
    if !super::valid_variant(requested) {
        0
    } else if super::allows_variant(existing, requested) {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn accepts_fixture_objects_and_requires_the_live_status_schema() {
        let standard = br#"{"schema":"org.uke.waydroid-installer.v1","ready":true,"phase":"ready","variant":"GAPPS"}"#;
        assert_eq!(status(standard, false).unwrap()["variant"], "GAPPS");
        assert!(status(br#"{"ready":true}"#, false).is_none());
        assert!(status(br#"{"ready":true}"#, true).is_some());
        assert!(status(b"[]", true).is_none());
        assert!(status(&vec![b' '; MAX_REPLY + 1], false).is_none());
    }

    #[test]
    fn launch_and_google_admission_track_independent_report_fields() {
        let gates = |data: &[u8]| {
            let report = unsafe { uke_qt_waydroid_status(data.as_ptr(), data.len(), true) };
            assert!(!report.document.is_null() && report.error.is_null());
            drop(unsafe { CString::from_raw(report.document) });
            (report.busy, report.launch_ready, report.google_ready)
        };
        assert_eq!(gates(br#"{"ready":true,"kernel_ready":true,"variant":"GAPPS"}"#), (false, true, true));
        assert_eq!(gates(br#"{"ready":true,"kernel_ready":false,"variant":"GAPPS"}"#), (false, false, true));
        assert_eq!(gates(br#"{"ready":true,"kernel_ready":true,"variant":"VANILLA","busy":true}"#), (true, true, false));
        assert_eq!(gates(br#"{"ready":"true","kernel_ready":true,"variant":"GAPPS"}"#), (false, false, false));
    }

    #[test]
    fn distinguishes_authorization_failure_and_validates_google_identifier() {
        let valid = br#"{"android_id":"01234567890123456789"}"#;
        assert_eq!(request(valid, 0, true, true), RequestOutcome::GoogleId("01234567890123456789".into()));
        assert_eq!(request(valid, 0, true, false), RequestOutcome::Complete);
        assert_eq!(request(valid, 126, true, true), RequestOutcome::Error("authorization-cancelled".into()));
        assert_eq!(request(br#"{"error":"installer-busy"}"#, 1, true, false), RequestOutcome::Error("installer-busy".into()));
        assert_eq!(request(b"invalid", 1, false, false), RequestOutcome::Error("request-failed".into()));
        for invalid in [r#"{"android_id":12}"#, r#"{"android_id":"123456789012345678901"}"#, r#"{"android_id":"123\n"}"#, r#"{"android_id":"１２"}"#] {
            assert_eq!(request(invalid.as_bytes(), 0, true, true), RequestOutcome::Error("google-id-unavailable".into()));
        }
    }

    #[test]
    fn edition_reuses_the_installer_conflict_rule() {
        let check = |existing: &[u8], requested: &[u8]| unsafe {
            uke_qt_waydroid_check_edition(existing.as_ptr(), existing.len(), requested.as_ptr(), requested.len())
        };
        assert_eq!(check(b"", b"VANILLA"), 1);
        assert_eq!(check(b"GAPPS", b"GAPPS"), 1);
        assert_eq!(check(b"VANILLA", b"GAPPS"), 2);
        assert_eq!(check(b"VANILLA", b"vanilla"), 0);
        assert_eq!(check(b"", b"GAPPS\0trailing"), 0);
    }
}
