// SPDX-License-Identifier: MIT

use crate::task_io::Worker;
use ashpd::zbus::{Connection, Error, Message};
use serde_json::Value;
use std::ffi::{c_char, CStr, CString};
use std::ptr;
use std::time::Duration;

const IDLE: u32 = 0;
const SET_COLOR: u32 = 1;
const AUTOMATIC: u32 = 2;
const SERVICE: &str = "org.senemos.Uke.Rgb";
const PATH: &str = "/org/senemos/Uke/Rgb";
const INTERFACE: &str = "org.senemos.Uke.Rgb1";
const SCHEMA: &str = "org.uke.control.rgb.v1";

#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LedView {
    available: bool,
    camera: bool,
    battery: bool,
}

fn view(document: &[u8], stale: bool) -> LedView {
    let Ok(report) = serde_json::from_slice::<Value>(document) else { return LedView::default() };
    LedView {
        available: report["schema"] == SCHEMA && report["available"] == true && !stale,
        camera: report["camera_integration_available"] == true,
        battery: report["battery_valid"] == true,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub struct LedCommand {
    kind: u32,
    rgb: u32,
    percent: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Color(String, u32),
    Automatic,
}

impl Request {
    fn from_command(command: LedCommand) -> Option<Self> {
        match command.kind {
            SET_COLOR if command.rgb <= 0xff_ff_ff && (1..=100).contains(&command.percent) => {
                Some(Self::Color(format!("#{:06x}", command.rgb), command.percent))
            }
            AUTOMATIC => Some(Self::Automatic),
            _ => None,
        }
    }

    async fn send(self) -> Result<Message, Error> {
        let bus = Connection::system().await?;
        match self {
            Self::Color(color, percent) => bus.call_method(Some(SERVICE), PATH, Some(INTERFACE),
                "SetColor", &(color, percent)).await,
            Self::Automatic => bus.call_method(Some(SERVICE), PATH, Some(INTERFACE), "Automatic", &()).await,
        }
    }
}

fn confirmed(reply: &str) -> Option<CString> {
    let report = crate::flashlight::light_service_report(reply, SCHEMA)?;
    if report["available"] != true {
        return None;
    }
    CString::new(report.to_string()).ok()
}

async fn execute(request: Request) -> Option<CString> {
    let reply = tokio::time::timeout(Duration::from_secs(3), request.send()).await.ok()?.ok()?;
    confirmed(&reply.body().deserialize::<String>().ok()?)
}

pub type Job = Worker<Option<CString>>;

#[repr(C)]
pub struct ResultView {
    report: *mut c_char,
    ready: bool,
}

/// # Safety
/// The document must be readable and NUL terminated throughout this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_view(document: *const c_char, stale: bool) -> LedView {
    if document.is_null() {
        return LedView::default();
    }
    view(unsafe { CStr::from_ptr(document) }.to_bytes(), stale)
}

#[no_mangle]
pub extern "C" fn uke_qt_led_start(command: LedCommand) -> *mut Job {
    let Some(request) = Request::from_command(command) else { return ptr::null_mut() };
    Worker::start("uke-notification-light", execute(request))
        .map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)))
}

#[no_mangle]
pub extern "C" fn uke_qt_led_fd(job: &Job) -> i32 {
    job.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_led_take(job: &Job) -> ResultView {
    let result = job.take();
    ResultView {
        ready: result.is_some(),
        report: result.flatten().map_or(ptr::null_mut(), CString::into_raw),
    }
}

/// # Safety
/// Drop an allocated task once after detaching its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_drop(job: *mut Job) {
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) });
    }
}

#[derive(Default)]
#[repr(C)]
pub struct Led {
    testing: bool,
    pending: bool,
    queued: LedCommand,
}

impl Led {
    fn preview(&mut self, rgb: u32, percent: i32) -> bool {
        if rgb > 0xff_ff_ff || !(1..=100).contains(&percent) { return false; }
        self.testing = true;
        self.queued = LedCommand { kind: SET_COLOR, rgb, percent: percent as u32 };
        true
    }

    fn automatic(&mut self) -> bool {
        if !self.testing { return false; }
        self.testing = false;
        self.queued = LedCommand { kind: AUTOMATIC, ..LedCommand::default() };
        true
    }

    fn next(&mut self) -> LedCommand {
        if self.pending || self.queued.kind == IDLE { return LedCommand::default(); }
        self.pending = true;
        std::mem::take(&mut self.queued)
    }

    fn complete(&mut self, confirmed: bool) {
        if !confirmed && self.queued.kind == SET_COLOR {
            self.queued = LedCommand::default();
        }
        self.pending = false;
    }
}

/// `state` is the corresponding mutable Qt-owned state for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_preview(state: *mut Led, rgb: u32, percent: i32) -> bool {
    (unsafe { state.as_mut() }).is_some_and(|state| state.preview(rgb, percent))
}

/// `state` is the corresponding mutable Qt-owned state for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_automatic(state: *mut Led) -> bool {
    (unsafe { state.as_mut() }).is_some_and(Led::automatic)
}

/// `state` is the corresponding mutable Qt-owned state for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_next(state: *mut Led) -> LedCommand {
    (unsafe { state.as_mut() }).map_or_else(LedCommand::default, Led::next)
}

/// `state` is the corresponding mutable Qt-owned state for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_led_complete(state: *mut Led, confirmed: bool) {
    if let Some(state) = unsafe { state.as_mut() } { state.complete(confirmed); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_only_valid_rgb_or_automatic_and_keeps_the_provider_readback_contract() {
        assert_eq!(Request::from_command(LedCommand { kind: SET_COLOR, rgb: 0x0000ff, percent: 23 }),
            Some(Request::Color("#0000ff".into(), 23)));
        assert_eq!(Request::from_command(LedCommand { kind: AUTOMATIC, ..LedCommand::default() }),
            Some(Request::Automatic));
        assert!(Request::from_command(LedCommand::default()).is_none());
        assert!(Request::from_command(LedCommand { kind: SET_COLOR, rgb: 0xffffff, percent: 101 }).is_none());
        let report = r#"{"schema":"org.uke.control.rgb.v1","available":true,"battery_valid":true}"#;
        assert!(confirmed(report).is_some());
        assert_eq!(view(report.as_bytes(), true), LedView { available: false, camera: false, battery: true });
        assert!(confirmed(r#"{"schema":"org.uke.control.rgb.v1","available":false}"#).is_none());
    }

    #[test]
    fn keeps_only_the_latest_preview_and_never_discards_an_automatic_request_on_failure() {
        let mut led = Led::default();
        assert!(!led.preview(0x0100_0000, 20));
        assert!(!led.preview(0xff, 101));
        assert!(led.preview(0x112233, 20));
        assert!(led.preview(0x445566, 30));
        assert_eq!(led.next(), LedCommand { kind: SET_COLOR, rgb: 0x445566, percent: 30 });
        assert!(led.preview(0xff, 40));
        assert_eq!(led.next().kind, IDLE);
        led.complete(false);
        assert_eq!(led.next().kind, IDLE);
        assert!(led.preview(0x000000, 50));
        assert_eq!(led.next().kind, SET_COLOR);
        assert!(led.automatic());
        led.complete(false);
        assert_eq!(led.next().kind, AUTOMATIC);
        led.complete(true);
        assert!(!led.testing && !led.pending && !led.automatic());
    }
}
