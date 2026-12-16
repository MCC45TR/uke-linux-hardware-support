// SPDX-License-Identifier: MIT

use std::ffi::{c_char, CStr, CString, OsStr, OsString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::thread;
use ukectl::tui::{Catalog, Entry, Execution, Fixture, Language, Mode, Parameters, Query, Review};

use crate::display::{applied, DESKTOP_TIMEOUT};
use crate::setting_actions::Launch;
use crate::task_io::Events;

static CATALOG: OnceLock<Result<Catalog, String>> = OnceLock::new();

fn request(id: &str, values: &str) -> Result<(&'static Catalog, Parameters), String> {
    if id.len() > 128 || values.len() > 192 * 1024 {
        return Err("Action request exceeds its input bounds".into());
    }
    let parameters: Parameters = serde_json::from_str(values)
        .map_err(|_| "Invalid action parameter object")?;
    let catalog = CATALOG.get_or_init(Catalog::load).as_ref().map_err(Clone::clone)?;
    Ok((catalog, parameters))
}

fn capture_review(id: &str, values: &str) -> Result<Review, String> {
    let (catalog, parameters) = request(id, values)?;
    let review = catalog.review(id, &parameters)?;
    if review.admit(Mode::ReadOnly, Language::English, "", false)? != Execution::Capture {
        return Err("Only captured read-only queries may run in the background".into());
    }
    Ok(review)
}

pub(crate) fn parameterless_observation(id: &str) -> bool {
    capture_review(id, "{}").is_ok_and(|review| review.values().is_empty())
}

pub struct QueryJob {
    _cancel_on_drop: UnixStream,
    events: Arc<Events<Entry>>,
}

impl QueryJob {
    fn start(review: Review, stream: bool) -> io::Result<Self> {
        let (cancel_on_drop, cancellation) = UnixStream::pair()?;
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        thread::Builder::new().name("uke-qt-query".into()).spawn(move || {
            let run = || -> Result<Entry, String> {
                let query = Query::start(&review, Mode::ReadOnly, Language::English)?;
                let result = if stream {
                    query.wait_with_progress(&cancellation, |entry| delivery.push(entry.clone(), |_| true))
                } else {
                    query.wait(&cancellation)
                };
                result.map_err(|error| error.to_string())?.ok_or_else(|| "Query result is unavailable".into())
            };
            let result = run().unwrap_or_else(|error| {
                let mut failed = Entry::new(&review);
                failed.running = false;
                failed.status = 69;
                failed.error = error.into_bytes();
                failed
            });
            delivery.push(result, |_| true);
        })?;
        Ok(Self { _cancel_on_drop: cancel_on_drop, events })
    }
}

#[cfg(test)]
#[test]
fn sensor_query_uses_the_shared_read_only_review_and_deadline() {
    let review = capture_review("sensors.once", "{}").unwrap();
    assert_eq!(review.action_id(), "sensors.once");
    assert_eq!(review.arguments(), ["/usr/bin/uke-control", "--json", "sensors", "--once"]);
    assert_eq!(review.admit(Mode::ReadOnly, Language::English, "", false), Ok(Execution::Capture));
    let inventory = capture_review("sensors.inventory", "{}").unwrap();
    assert_eq!(inventory.arguments(), ["/usr/bin/uke-control", "--json", "sensors", "inventory", "--include-desktop"]);
    let sample = capture_review("sensors.sample", r#"{"source":"SensorProxy/LightLevel"}"#).unwrap();
    assert_eq!(sample.arguments(), ["/usr/bin/uke-control", "--json", "sensors", "sample", "SensorProxy/LightLevel"]);
    assert!(capture_review("sensors.sample", r#"{"source":"--once"}"#).is_err());
    assert_eq!(review.capture_timeout(), Some(std::time::Duration::from_secs(20)));
    assert!(capture_review("update.apply", "{}").is_err());
}

pub(crate) fn text(value: String) -> *mut c_char {
    CString::new(value.replace('\0', "\\0")).map_or(ptr::null_mut(), CString::into_raw)
}

pub(crate) fn fixture_document(path: &Path) -> Result<serde_json::Value, String> {
    let catalog = CATALOG.get_or_init(Catalog::load).as_ref().map_err(Clone::clone)?;
    Fixture::verified_document(path, catalog)
}

fn desktop_preference(id: &str, value: &str) -> Option<tokio::process::Command> {
    let (id, value) = match (id, value) {
        ("desktop.rotation", "tablet") => ("desktop.rotation-tablet", None),
        ("desktop.brightness" | "desktop.rotation", _) => (id, Some(value)),
        _ => return None,
    };
    let catalog = CATALOG.get_or_init(Catalog::load).as_ref().ok()?;
    let action = catalog.action(id).ok()?;
    if action["access"] != "user" || action["effect"] != "device" {
        return None;
    }
    let values = match (action["parameters"].as_array()?.as_slice(), value) {
        ([parameter], Some(value)) => Parameters::from([(parameter["id"].as_str()?.into(), value.into())]),
        ([], None) => Parameters::new(),
        _ => return None,
    };
    let request = catalog.review(id, &values).ok()?;
    let (program, args) = request.arguments().split_first()?;
    if program != "/usr/bin/uke-control" {
        return None;
    }
    let mut command = tokio::process::Command::new(program);
    command.args(args);
    Some(command)
}

#[cfg(test)]
#[test]
fn desktop_preferences_use_the_shared_core_catalog_and_refuse_unexpected_arguments() {
    for (id, action, value) in [
        ("desktop.brightness", "brightness", "on"),
        ("desktop.rotation", "rotation", "off"),
        ("desktop.rotation", "rotation", "tablet"),
    ] {
        let command = desktop_preference(id, value).unwrap();
        assert_eq!(command.as_std().get_program(), "/usr/bin/uke-control");
        assert!(command.as_std().get_args().eq(["desktop", action, value].map(OsStr::new)));
    }
    assert!(desktop_preference("desktop.brightness", "--help").is_none());
    assert!(desktop_preference("desktop.brightness", "tablet").is_none());
    assert!(desktop_preference("desktop.rotation", "on\0off").is_none());
    assert!(desktop_preference("boot.set-slot", "a").is_none());
}

/// # Safety
/// Both strings must point to their stated numbers of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_desktop_preference_start(
    id: *const u8, id_len: usize, value: *const u8, value_len: usize,
) -> Launch {
    if id.is_null() || value.is_null() || id_len > 18 || value_len > "tablet".len() {
        return Launch::refused();
    }
    let (Ok(id), Ok(value)) = (
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(id, id_len) }),
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(value, value_len) }),
    ) else { return Launch::refused() };
    let Some(command) = desktop_preference(id, value) else { return Launch::refused() };
    Launch::start("uke-desktop-preference", applied(command, DESKTOP_TIMEOUT))
}

// The input strings are owned by the Qt adapter for the duration of each call.
unsafe fn inputs<'a>(id: *const c_char, values: *const c_char) -> Result<(&'a str, &'a str), String> {
    if id.is_null() || values.is_null() {
        return Err("Missing action request".into());
    }
    let id = unsafe { CStr::from_ptr(id) }.to_str().map_err(|_| "Invalid action identifier")?;
    let values = unsafe { CStr::from_ptr(values) }.to_str().map_err(|_| "Invalid action parameter text")?;
    Ok((id, values))
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_plan(
    id: *const c_char,
    values: *const c_char,
    error: *mut *mut c_char,
) -> *mut c_char {
    let result = (|| {
        let (id, values) = unsafe { inputs(id, values) }?;
        let (catalog, parameters) = request(id, values)?;
        let review = catalog.review(id, &parameters)?;
        let arguments: Vec<_> = parameters.into_iter()
            .map(|(key, value)| OsString::from(format!("{key}={value}"))).collect();
        let mut plan = catalog.plan(id, &arguments)?;
        plan["confirmation_token"] = review.confirmation(Language::English).into();
        plan["display_command"] = ukectl::tui::text::command_arguments(review.arguments()).into();
        Ok(plan.to_string())
    })();
    match result {
        Ok(value) => text(value),
        Err(message) => {
            unsafe { error.write(text(message)) };
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_catalog(error: *mut *mut c_char) -> *mut c_char {
    match catalog_document() {
        Ok(output) => text(output.to_string()),
        Err(message) => {
            unsafe { error.write(text(message)) };
            ptr::null_mut()
        }
    }
}

pub(crate) fn catalog_document() -> Result<&'static serde_json::Value, String> {
    static DOCUMENT: OnceLock<Result<serde_json::Value, String>> = OnceLock::new();
    DOCUMENT.get_or_init(|| {
        let document = ukectl::actions::command(&[], true)?;
        serde_json::from_str(&document).map_err(|error| error.to_string())
    }).as_ref().map_err(Clone::clone)
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_load_fixture(path: *const c_char, error: *mut *mut c_char) -> *mut c_char {
    let result = (|| {
        if path.is_null() {
            return Err("Missing fixture path".into());
        }
        let path = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
        fixture_document(path).map(|fixture| fixture.to_string())
    })();
    match result {
        Ok(document) => text(document),
        Err(message) => {
            unsafe { error.write(text(message)) };
            ptr::null_mut()
        }
    }
}

fn executable(path: &CStr) -> bool {
    unsafe { libc::access(path.as_ptr(), libc::X_OK) == 0 }
}

#[test]
fn channel_choices_follow_ukectl() {
    let catalog = Catalog::load().unwrap();
    for id in ["channel.set", "channel.preview"] {
        for value in ["dev","stable"] {
            let params = Parameters::from([("channel".into(), value.into())]);
            let review = catalog.review(id, &params).unwrap();
            assert_eq!(review.values(), &params);
            assert!(review.arguments().iter().any(|arg| arg == value));
        }
        for legacy in ["test","unstable"] {
            let params = Parameters::from([("channel".into(), legacy.into())]);
            assert!(catalog.review(id, &params).is_err());
        }
    }
}

fn launch(id: &str, values: &str, phrase: &str, approved: bool) -> Result<Option<String>, String> {
    if unsafe { libc::geteuid() } == 0 {
        return Err("Run the graphical application as your normal session user.".into());
    }
    let (catalog, parameters) = request(id, values)?;
    let review = catalog.review(id, &parameters)?;
    if !approved {
        return Err("Review and explicitly approve this request first.".into());
    }
    if review.admit(Mode::Live, Language::English, phrase, approved)? != Execution::Terminal {
        return Err("Use the read-only query interface for captured observations.".into());
    }
    let mut terminal = if executable(c"/usr/bin/gnome-terminal") {
        let mut terminal = Command::new("/usr/bin/gnome-terminal");
        terminal.args(["--wait", "--"]);
        terminal
    } else if executable(c"/usr/bin/konsole") {
        let mut terminal = Command::new("/usr/bin/konsole");
        terminal.args(["--separate", "-e"]);
        terminal
    } else {
        return Err("Install gnome-terminal or konsole to open the existing authenticated terminal workflow.".into());
    };
    if !executable(c"/usr/libexec/uke-control/frontend-request") {
        return Err("Install the matching Uke Control frontend-request helper to keep terminal results visible.".into());
    }
    terminal.arg("/usr/libexec/uke-control/frontend-request").arg(review.action_id());
    for (key, value) in review.values() {
        // The installed frontend-request helper still validates the old
        // spelling before passing the reviewed channel to ukectl.
        if matches!(review.action_id(), "channel.set" | "channel.preview") && key == "channel" && value == "dev" {
            terminal.arg("channel=unstable");
        } else {
            terminal.arg(format!("{key}={value}"));
        }
    }
    terminal.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // The terminal launcher must not inherit any GUI descriptors.
    unsafe {
        terminal.pre_exec(|| {
            if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = terminal.spawn().map_err(|error| format!("Cannot open terminal: {error}"))?;
    let tracker = thread::Builder::new().spawn(move || { let _ = child.wait(); });
    Ok(tracker.err().map(|_| {
        "Terminal opened; launcher tracking unavailable. Inspect the terminal before any further request.".into()
    }))
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_launch(
    id: *const c_char,
    values: *const c_char,
    confirmation: *const c_char,
    approved: bool,
    message: *mut *mut c_char,
) -> bool {
    let result = (|| {
        let (id, values) = unsafe { inputs(id, values) }?;
        if confirmation.is_null() {
            return Err("Confirmation is missing".into());
        }
        let phrase = unsafe { CStr::from_ptr(confirmation) }.to_str().map_err(|_| "Invalid confirmation text")?;
        launch(id, values, phrase, approved)
    })();
    match result {
        Ok(warning) => {
            if let Some(warning) = warning {
                unsafe { message.write(text(warning)) };
            }
            true
        }
        Err(error) => {
            unsafe { message.write(text(error)) };
            false
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_query_start(
    id: *const c_char,
    values: *const c_char,
    stream: bool,
    error: *mut *mut c_char,
) -> *mut QueryJob {
    let result = (|| {
        let (id, values) = unsafe { inputs(id, values) }?;
        QueryJob::start(capture_review(id, values)?, stream).map_err(|error| error.to_string())
    })();
    match result {
        Ok(query) => Box::into_raw(Box::new(query)),
        Err(message) => {
            unsafe { error.write(text(message)) };
            ptr::null_mut()
        }
    }
}

#[repr(C)]
pub struct QueryState {
    output: *const u8,
    output_size: usize,
    error: *const u8,
    error_size: usize,
    elapsed_ms: u64,
    status: i32,
    running: bool,
    cancelled: bool,
    timed_out: bool,
    truncated: bool,
    output_usable: bool,
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_query_state(result: &Entry, state: *mut QueryState) {
    // The adapter copies the slices while the independent entry is owned.
    unsafe {
        state.write(QueryState {
            output: result.output.as_ptr(),
            output_size: result.output.len(),
            error: result.error.as_ptr(),
            error_size: result.error.len(),
            elapsed_ms: result.elapsed_ms,
            status: result.status,
            running: result.running,
            cancelled: result.cancelled,
            timed_out: result.timed_out,
            truncated: result.truncated,
            output_usable: !result.running && result.status == 0 && !result.cancelled
                && !result.timed_out && !result.truncated,
        })
    };
}

#[no_mangle]
pub extern "C" fn uke_qt_query_fd(query: &QueryJob) -> i32 {
    query.events.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_query_take(query: &QueryJob) -> *mut Entry {
    query.events.take().map_or(ptr::null_mut(), |entry| Box::into_raw(Box::new(entry)))
}

/// # Safety
/// Drop an entry returned by `uke_qt_query_take` exactly once.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_query_entry_drop(entry: *mut Entry) {
    if !entry.is_null() {
        drop(unsafe { Box::from_raw(entry) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_query_drop(query: *mut QueryJob) {
    if !query.is_null() {
        drop(unsafe { Box::from_raw(query) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn uke_qt_text_drop(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}
