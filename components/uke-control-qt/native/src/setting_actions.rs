// SPDX-License-Identifier: MIT

use crate::task_io::{capture, OutputLimit, Worker};
use serde_json::Value;
use std::ptr;
use tokio::process::Command;

const MAX_OUTPUT: usize = 64 * 1024;

enum Action {
    Charge { start: String, end: String },
    UsbDeveloper(bool),
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Pending,
    Confirmed,
    Cancelled,
    AgentUnavailable,
    AdmissionDenied,
    Failed,
    ProfileUnavailable,
}

impl Action {
    fn command(&self) -> Command {
        let mut command = Command::new("/usr/bin/pkexec");
        command.arg("--disable-internal-agent");
        match self {
            Self::Charge { start, end } => {
                command.arg("/usr/libexec/uke-control-qt/charge-thresholds").args([start, end]);
            }
            Self::UsbDeveloper(enabled) => {
                command.args(["/usr/bin/uke-control", "--json", "cdc", if *enabled { "on" } else { "off" }]);
            }
        }
        command
    }

    fn outcome(&self, status: i32, payload: &[u8]) -> Outcome {
        if status == 126 {
            return Outcome::Cancelled;
        }
        let reply: Value = serde_json::from_slice(payload).unwrap_or(Value::Null);
        match self {
            Self::Charge { start, end } => {
                if status == 127 {
                    return Outcome::AgentUnavailable;
                }
                if status == 0
                    && crate::charge::verified(&reply, start.parse().unwrap_or(0), end.parse().unwrap_or(0))
                {
                    return Outcome::Confirmed;
                }
                if reply["reason"] == "charge_control_admission_not_ready" {
                    return Outcome::AdmissionDenied;
                }
            }
            Self::UsbDeveloper(enabled) => {
                if status == 0 && crate::usb::developer_confirmed(&reply, *enabled) {
                    return Outcome::Confirmed;
                }
            }
        }
        Outcome::Failed
    }

    async fn run(self, command: Command) -> Outcome {
        match capture(command, OutputLimit::DrainOversize(MAX_OUTPUT)).await {
            Ok(reply) => self.outcome(reply.code, &reply.data),
            Err(_) => Outcome::Failed,
        }
    }

    fn start(self) -> *mut Job {
        let command = self.command();
        self.start_with(command)
    }

    fn start_with(self, command: Command) -> *mut Job {
        Worker::start("uke-setting-action", self.run(command))
            .map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)))
    }
}

pub type Job = Worker<Outcome>;

// The applet can request only this closed set. The standalone Qt frontend
// keeps its existing administrator actions and their original policies.
pub(crate) fn quick_command(kind: &str) -> Command {
    let mut command = Command::new("/usr/bin/pkexec");
    command.args(["--disable-internal-agent", "/usr/libexec/uke-control-qt/quick-setting", kind]);
    command
}

#[no_mangle]
pub extern "C" fn uke_qt_tray_charge(start: u32, end: u32) -> *mut Job {
    if !(50..=95).contains(&start) || !(55..=100).contains(&end) || start >= end {
        return ptr::null_mut();
    }
    let action = Action::Charge { start: start.to_string(), end: end.to_string() };
    let mut command = quick_command("charge");
    command.args([start.to_string(), end.to_string()]);
    action.start_with(command)
}

#[no_mangle]
pub extern "C" fn uke_qt_tray_serial(enabled: bool) -> *mut Job {
    let mut command = quick_command("serial");
    command.arg(if enabled { "on" } else { "off" });
    Action::UsbDeveloper(enabled).start_with(command)
}

#[repr(C)]
pub struct Launch {
    job: *mut Job,
    admitted: bool,
}

impl Launch {
    pub(crate) fn refused() -> Self {
        Self { job: ptr::null_mut(), admitted: false }
    }

    pub(crate) fn start(
        name: &str,
        task: impl std::future::Future<Output = Outcome> + Send + 'static,
    ) -> Self {
        Self {
            job: Worker::start(name, task).map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job))),
            admitted: true,
        }
    }
}

/// # Safety
/// Each pointer must refer to its stated number of readable bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_charge_apply_start(
    start: *const u8, start_length: usize, end: *const u8, end_length: usize,
) -> *mut Job {
    if start.is_null() || end.is_null() {
        return ptr::null_mut();
    }
    let (Ok(start), Ok(end)) = (
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(start, start_length) }),
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(end, end_length) }),
    ) else {
        return ptr::null_mut();
    };
    Action::Charge { start: start.into(), end: end.into() }.start()
}

#[no_mangle]
pub extern "C" fn uke_qt_usb_developer_start(enabled: bool) -> *mut Job {
    Action::UsbDeveloper(enabled).start()
}

#[no_mangle]
pub extern "C" fn uke_qt_setting_action_fd(task: &Job) -> i32 {
    task.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_setting_action_take(task: &Job) -> Outcome {
    task.take().unwrap_or(Outcome::Pending)
}

/// # Safety
/// Drop once after removing the notifier and all remaining task references.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_setting_action_drop(task: *mut Job) {
    if !task.is_null() {
        drop(unsafe { Box::from_raw(task) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn charge() -> Action {
        Action::Charge { start: "71".into(), end: "81".into() }
    }

    #[test]
    fn keeps_the_fixed_external_authorization_paths_and_typed_usb_direction() {
        for (action, arguments) in [
            (charge(), &["/usr/libexec/uke-control-qt/charge-thresholds", "71", "81"][..]),
            (Action::UsbDeveloper(false), &["/usr/bin/uke-control", "--json", "cdc", "off"]),
            (Action::UsbDeveloper(true), &["/usr/bin/uke-control", "--json", "cdc", "on"]),
        ] {
            let command = action.command();
            assert_eq!(command.as_std().get_program(), "/usr/bin/pkexec");
            assert!(command.as_std().get_args().eq(
                std::iter::once(OsStr::new("--disable-internal-agent"))
                    .chain(arguments.iter().map(OsStr::new))
            ));
        }
    }

    #[test]
    fn interprets_live_readback_and_authorization_exit_separately() {
        let action = charge();
        let applied = br#"{"schema_version":1,"kind":"uke_charge_control","operation":"threshold_apply","applied":true,"configuration_readback_verified":true,"reported_feature_enabled":true,"start_percent":71,"end_percent":81}"#;
        let denied = br#"{"reason":"charge_control_admission_not_ready"}"#;
        assert_eq!(action.outcome(0, applied), Outcome::Confirmed);
        assert_eq!(action.outcome(7, applied), Outcome::Failed);
        assert_eq!(action.outcome(126, applied), Outcome::Cancelled);
        assert_eq!(action.outcome(127, denied), Outcome::AgentUnavailable);
        assert_eq!(action.outcome(7, denied), Outcome::AdmissionDenied);
        let usb = br#"{"request_converged":true,"scope":"project_manual_acm","gadget_bound_observed":true}"#;
        assert_eq!(Action::UsbDeveloper(true).outcome(0, usb), Outcome::Confirmed);
        assert_eq!(Action::UsbDeveloper(false).outcome(0, usb), Outcome::Failed);
        assert_eq!(Action::UsbDeveloper(true).outcome(127, usb), Outcome::Failed);
    }

    #[tokio::test]
    async fn oversized_output_does_not_cut_short_an_approved_operation() {
        let mut helper = Command::new("/usr/bin/bash");
        helper.args(["-c", "printf '%70000s' x; exit 126"]);
        assert_eq!(charge().run(helper).await, Outcome::Cancelled);
    }
}
