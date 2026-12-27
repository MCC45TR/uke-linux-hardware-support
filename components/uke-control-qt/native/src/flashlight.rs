// SPDX-License-Identifier: MIT

use crate::task_io::Worker;
use ashpd::zbus::{fdo, Connection, Error, Message};
use serde_json::Value;
use std::ffi::{c_char, CStr, CString};
use std::ptr;
use std::time::Duration;

const SERVICE: &str = "org.senemos.Uke.Torch";
const PATH: &str = "/org/senemos/Uke/Torch";
const INTERFACE: &str = "org.senemos.Uke.Torch1";
const SCHEMA: &str = "org.uke.control.lights.v1";
const TIMEOUT: Duration = Duration::from_secs(3);
const REPORT_LIMIT: usize = 65_536;

#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq)]
pub struct State {
    level: u32,
    step: u32,
    available: bool,
    on: bool,
}

fn state(document: &[u8], stale: bool) -> State {
    let Ok(report) = serde_json::from_slice::<Value>(document) else { return State::default() };
    let torch = &report["flashlight"];
    let available = !stale && report["schema"] == SCHEMA && torch["available"] == true && torch["on"].is_boolean();
    let step = match torch["brightness_step_percent"].as_f64() {
        Some(50.0) => 50,
        Some(5.0) if torch["max_microamp"] == 200_000 => 5,
        _ => 0,
    };
    let requested = torch["requested_percent"].as_f64()
        .filter(|percent| (1.0..=100.0).contains(percent) && percent.fract() == 0.0);
    let level = match requested {
        Some(p) if step > 0 => (p as u32 / step).max(1) * step,
        _ => 0,
    };
    State { level, step, available, on: available && torch["on"] == true }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Request {
    Enable(bool),
    Brightness(u32),
}

impl Request {
    fn new(brightness: bool, value: u32) -> Option<Self> {
        match (brightness, value) {
            (false, 0 | 1) => Some(Self::Enable(value == 1)),
            (true, 5..=100) if value % 5 == 0 => Some(Self::Brightness(value)),
            _ => None,
        }
    }

    async fn send(self) -> Result<Message, Error> {
        let bus = Connection::system().await?;
        // The default D-Bus method flags omit interactive authorization.
        match self {
            Self::Enable(enabled) => bus.call_method(Some(SERVICE), PATH, Some(INTERFACE),
                "SetEnabled", &(enabled,)).await,
            Self::Brightness(percent) => bus.call_method(Some(SERVICE), PATH, Some(INTERFACE),
                "SetBrightness", &(percent,)).await,
        }
    }
}

#[derive(Debug)]
pub enum Outcome {
    Confirmed(CString),
    Denied,
    Failed,
}

pub(crate) fn light_service_report(reply: &str, schema: &str) -> Option<Value> {
    if reply.encode_utf16().take(REPORT_LIMIT + 1).count() > REPORT_LIMIT {
        return None;
    }
    let report = serde_json::from_str::<Value>(reply.strip_prefix('\u{feff}').unwrap_or(reply)).ok()?;
    (report["schema"] == schema).then_some(report)
}

fn confirmed(reply: &str) -> Option<CString> {
    let report = light_service_report(reply, SCHEMA)?;
    if !report["flashlight"].is_object() {
        return None;
    }
    CString::new(report.to_string()).ok()
}

async fn change(request: Request) -> Outcome {
    match tokio::time::timeout(TIMEOUT, request.send()).await {
        Ok(Ok(message)) => message.body().deserialize::<String>().ok().and_then(|reply| confirmed(&reply))
            .map_or(Outcome::Failed, Outcome::Confirmed),
        Ok(Err(Error::FDO(error))) if matches!(*error, fdo::Error::AccessDenied(_)) => Outcome::Denied,
        _ => Outcome::Failed,
    }
}

pub type Job = Worker<Outcome>;

#[repr(C)]
pub struct Response {
    report: *mut c_char,
    status: Status,
}

#[repr(u32)]
pub enum Status {
    Pending,
    Confirmed,
    Denied,
    Failed,
}

/// # Safety
/// The document must be readable and NUL terminated for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_flashlight_state(document: *const c_char, stale: bool) -> State {
    if document.is_null() {
        return State::default();
    }
    state(unsafe { CStr::from_ptr(document) }.to_bytes(), stale)
}

#[no_mangle]
pub extern "C" fn uke_qt_flashlight_start(brightness: bool, value: u32) -> *mut Job {
    let Some(request) = Request::new(brightness, value) else { return ptr::null_mut() };
    Worker::start("uke-torch-request", change(request)).map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)))
}

#[no_mangle]
pub extern "C" fn uke_qt_flashlight_fd(job: &Job) -> i32 {
    job.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_flashlight_take(job: &Job) -> Response {
    let (report, status) = match job.take() {
        None => (ptr::null_mut(), Status::Pending),
        Some(Outcome::Confirmed(report)) => (report.into_raw(), Status::Confirmed),
        Some(Outcome::Denied) => (ptr::null_mut(), Status::Denied),
        Some(Outcome::Failed) => (ptr::null_mut(), Status::Failed),
    };
    Response { report, status }
}

/// # Safety
/// Drop the Rust-owned handle once, after detaching its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_flashlight_drop(job: *mut Job) {
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torch_uses_only_the_two_admitted_request_shapes_and_supported_levels() {
        assert_eq!(Request::new(false, 0), Some(Request::Enable(false)));
        assert_eq!(Request::new(false, 1), Some(Request::Enable(true)));
        assert_eq!(Request::new(true, 50), Some(Request::Brightness(50)));
        assert_eq!(Request::new(true, 100), Some(Request::Brightness(100)));
        assert_eq!(Request::new(true, 76), None);
        for level in 1..=20 {
            assert_eq!(Request::new(true, level * 5), Some(Request::Brightness(level * 5)));
        }
        assert_eq!(Request::new(false, 50), None);
    }

    #[test]
    fn torch_preserves_unavailable_and_stale_state_and_checks_the_readback_schema() {
        let report = br#"{"schema":"org.uke.control.lights.v1","flashlight":{"available":true,"on":true,"requested_percent":75,"brightness_step_percent":50}}"#;
        assert_eq!(state(report, false), State { level: 50, step: 50, available: true, on: true });
        assert_eq!(state(report, true), State { level: 50, step: 50, available: false, on: false });
        let extended = br#"{"schema":"org.uke.control.lights.v1","flashlight":{"available":true,"on":true,"requested_percent":75,"brightness_step_percent":5,"max_microamp":200000}}"#;
        assert_eq!(state(extended, false), State { level: 75, step: 5, available: true, on: true });
        assert!(confirmed(std::str::from_utf8(report).unwrap()).is_some());
        assert!(confirmed(r#"{"schema":"org.uke.control.lights.v1","flashlight":null}"#).is_none());
        assert!(confirmed(&" ".repeat(REPORT_LIMIT + 1)).is_none());
    }
}
