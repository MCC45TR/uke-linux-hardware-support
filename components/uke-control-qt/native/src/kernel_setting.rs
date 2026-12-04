// SPDX-License-Identifier: MIT

use crate::client::text;
use crate::frequency::{configuration_matches, CONFIGURATION_FIELDS};
use crate::task_io::{capture, OutputLimit, Worker};
use serde_json::Value;
use std::ffi::c_char;
use std::ptr;
use std::time::Duration;
use tokio::process::Command;

const MAX_REVIEW: usize = 64 * 1024;
const MAX_REPLY: usize = 32 * 1024;
const APPLY_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Frequency,
    Resource,
    Application,
}

impl Kind {
    fn schema(self) -> &'static str {
        match self {
            Self::Frequency => "org.uke.qt.frequency-control.v1",
            Self::Resource => "org.uke.qt.resource-control.v1",
            Self::Application => "org.uke.qt.application-control.v1",
        }
    }

    fn command(self, review: &Value) -> Option<Command> {
        let mut command = match self {
            Self::Application => Command::new("/usr/libexec/uke-control-qt/application-control"),
            _ => Command::new("/usr/bin/pkexec"),
        };
        let fields: &[&str] = match self {
            Self::Frequency => {
                if !CONFIGURATION_FIELDS.contains(&review["field"].as_str()?) {
                    return None;
                }
                command.arg("/usr/libexec/uke-control-qt/frequency-control");
                &["kind", "name", "field", "minimum", "maximum", "governor", "value"]
            }
            Self::Resource => {
                command.arg("/usr/libexec/uke-control-qt/resource-control");
                &["id", "expected", "path", "value"]
            }
            Self::Application => &["unit", "invocation", "fingerprint", "preset"],
        };
        for field in fields {
            let argument = match review.get(*field)? {
                Value::String(text) => text.as_str(),
                Value::Null => "",
                _ => return None,
            };
            if argument.as_bytes().contains(&0) {
                return None;
            }
            command.arg(argument);
        }
        Some(command)
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum Submission {
    Refused,
    Stale,
    Started,
    Unavailable,
}

fn reviewed(document: &Value) -> Result<(Kind, Command), Submission> {
    let review = &document["review"];
    if review["blocked"] != false || !document["token"].as_str().is_some_and(|token| {
        !token.is_empty() && review["token"] == token
    }) {
        return Err(Submission::Refused);
    }
    let kind = match review["kind"].as_str() {
        Some("cpu" | "gpu") => {
            let current = &document["current"];
            if !review["id"].as_str().is_some_and(|id| !id.is_empty() && current["id"] == id)
                || !configuration_matches(current, review)
            {
                return Err(Submission::Stale);
            }
            Kind::Frequency
        }
        Some("resource") => Kind::Resource,
        Some("application") => Kind::Application,
        _ => return Err(Submission::Refused),
    };
    let command = kind.command(review).ok_or(Submission::Refused)?;
    Ok((kind, command))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Confirmed,
    Rejected(String),
    Failed,
}

fn interpret(kind: Kind, success: bool, bytes: &[u8]) -> Reply {
    let Ok(document) = serde_json::from_slice::<Value>(bytes) else { return Reply::Failed };
    if document["schema"] != kind.schema() {
        return Reply::Failed;
    }
    match document["error"].as_str() {
        Some("") if success && document["persistent"] == false => Reply::Confirmed,
        Some(error) if !error.is_empty() && error.len() <= 64 => Reply::Rejected(error.to_owned()),
        _ => Reply::Failed,
    }
}

async fn apply(kind: Kind, command: Command, timeout: Duration) -> Reply {
    let Ok(Ok(reply)) = tokio::time::timeout(timeout, capture(command, OutputLimit::Reject(MAX_REPLY))).await else {
        return Reply::Failed;
    };
    interpret(kind, reply.normal_exit && reply.code == 0, &reply.data)
}

pub type Job = Worker<Reply>;

#[repr(C)]
pub struct Launch {
    job: *mut Job,
    submission: Submission,
}

#[repr(u32)]
enum Outcome {
    Pending,
    Confirmed,
    Rejected,
    Failed,
}

#[repr(C)]
pub struct Completion {
    outcome: Outcome,
    reason: *mut c_char,
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_kernel_setting_start(document: *const u8, length: usize) -> Launch {
    let refused = |submission| Launch { job: ptr::null_mut(), submission };
    if document.is_null() || length > MAX_REVIEW {
        return refused(Submission::Refused);
    }
    let bytes = unsafe { std::slice::from_raw_parts(document, length) };
    let Ok(document) = serde_json::from_slice(bytes) else { return refused(Submission::Refused) };
    match reviewed(&document) {
        Err(state) => refused(state),
        Ok((kind, command)) => match Worker::start("uke-kernel-setting", apply(kind, command, APPLY_TIMEOUT)) {
            Ok(job) => Launch { job: Box::into_raw(Box::new(job)), submission: Submission::Started },
            Err(_) => refused(Submission::Unavailable),
        },
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_kernel_setting_fd(job: &Job) -> i32 {
    job.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_kernel_setting_take(job: &Job) -> Completion {
    let (outcome, reason) = match job.take() {
        None => (Outcome::Pending, ptr::null_mut()),
        Some(Reply::Confirmed) => (Outcome::Confirmed, ptr::null_mut()),
        Some(Reply::Rejected(reason)) => (Outcome::Rejected, text(reason)),
        Some(Reply::Failed) => (Outcome::Failed, ptr::null_mut()),
    };
    Completion { outcome, reason }
}

/// # Safety
/// Drop the returned job once, after detaching all observers of its descriptor.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_kernel_setting_drop(job: *mut Job) {
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::ffi::OsStr;

    fn review(data: Value, current: Value) -> Value {
        let mut data = data;
        data["blocked"] = false.into();
        data["token"] = "confirmed-review".into();
        json!({"review": data, "current": current, "token": "confirmed-review"})
    }

    #[test]
    fn refuses_unreviewed_restricted_and_stale_frequency_requests() {
        let mut request = review(
            json!({"kind":"cpu", "name":"policy0", "id":"cpu:policy0", "field":"maximum",
                "minimum":"100000", "maximum":"300000", "governor":"schedutil", "value":"200000"}),
            json!({"id":"cpu:policy0", "minimum":"100000", "maximum":"300000", "governor":"schedutil"}),
        );
        let (kind, command) = reviewed(&request).unwrap();
        assert_eq!(kind, Kind::Frequency);
        assert_eq!(command.as_std().get_program(), "/usr/bin/pkexec");
        assert!(command.as_std().get_args().eq([
            "/usr/libexec/uke-control-qt/frequency-control", "cpu", "policy0", "maximum",
            "100000", "300000", "schedutil", "200000",
        ].map(OsStr::new)));
        for key in CONFIGURATION_FIELDS {
            let saved = request["current"][key].take();
            request["current"][key] = "changed".into();
            assert_eq!(reviewed(&request).err(), Some(Submission::Stale));
            request["current"][key] = saved;
        }
        request["review"]["blocked"] = true.into();
        assert_eq!(reviewed(&request).err(), Some(Submission::Refused));
        request["review"]["blocked"] = false.into();
        request["token"] = "old-review".into();
        assert_eq!(reviewed(&request).err(), Some(Submission::Refused));
    }

    #[test]
    fn routes_resource_and_application_requests_to_their_fixed_helpers() {
        let resource = review(json!({"kind":"resource", "id":"memory.swappiness", "expected":"60",
            "path":"/proc/sys/vm/swappiness", "value":"61"}), Value::Null);
        let (kind, command) = reviewed(&resource).unwrap();
        assert_eq!(kind, Kind::Resource);
        assert_eq!(command.as_std().get_program(), "/usr/bin/pkexec");
        assert!(command.as_std().get_args().eq(["/usr/libexec/uke-control-qt/resource-control",
            "memory.swappiness", "60", "/proc/sys/vm/swappiness", "61"].map(OsStr::new)));
        let application = review(json!({"kind":"application", "unit":"app-example.scope",
            "invocation":"session", "fingerprint":"before", "preset":"background"}), Value::Null);
        let (kind, command) = reviewed(&application).unwrap();
        assert_eq!(kind, Kind::Application);
        assert_eq!(command.as_std().get_program(), "/usr/libexec/uke-control-qt/application-control");
        assert!(command.as_std().get_args().eq(["app-example.scope", "session", "before", "background"].map(OsStr::new)));
    }

    #[tokio::test]
    async fn only_accepts_the_expected_successful_and_bounded_readback() {
        let provider = |output: &str, exit: &str| {
            let mut command = Command::new("/usr/bin/bash");
            command.args(["-c", "printf '%s' \"$1\"; exit \"$2\"", "fixture", output, exit]);
            command
        };
        let success = r#"{"schema":"org.uke.qt.resource-control.v1","error":"","applied":false,"persistent":false}"#;
        assert_eq!(apply(Kind::Resource, provider(success, "0"), APPLY_TIMEOUT).await, Reply::Confirmed);
        assert_eq!(apply(Kind::Application, provider(success, "0"), APPLY_TIMEOUT).await, Reply::Failed);
        assert_eq!(apply(Kind::Resource, provider(success, "9"), APPLY_TIMEOUT).await, Reply::Failed);
        let denied = r#"{"schema":"org.uke.qt.resource-control.v1","error":"settings_changed","persistent":false}"#;
        assert_eq!(apply(Kind::Resource, provider(denied, "69"), APPLY_TIMEOUT).await,
            Reply::Rejected("settings_changed".into()));
        let mut large = Command::new("/usr/bin/bash");
        large.args(["-c", "printf '%32769s' x"]);
        assert_eq!(apply(Kind::Resource, large, APPLY_TIMEOUT).await, Reply::Failed);
        let mut held = Command::new("/usr/bin/sleep");
        held.arg("10");
        assert_eq!(apply(Kind::Resource, held, Duration::from_millis(35)).await, Reply::Failed);
    }
}
