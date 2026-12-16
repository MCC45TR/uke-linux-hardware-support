// SPDX-License-Identifier: MIT

use super::{document, operation, Task};
use crate::client::text;
use crate::task_io::{capture, OutputLimit, Worker};
use serde_json::Value;
use std::ffi::c_char;
use std::ptr;
use tokio::process::Command;

const MAX_OUTPUT: usize = 2 * 1024 * 1024;

fn command(task: Task) -> Command {
    let mut command = Command::new("/usr/bin/pkexec");
    command.args(["--disable-internal-agent", "/usr/libexec/uke-control-qt/package-task"])
        .args(task.helper_arguments());
    command
}

async fn execute(task: Task, command: Command) -> Value {
    let collected = capture(command, OutputLimit::KeepTail(MAX_OUTPUT)).await.ok();
    let report = collected.as_ref().and_then(|reply| serde_json::from_slice(&reply.data).ok())
        .unwrap_or(Value::Null);
    let success = collected.is_some_and(|reply| reply.normal_exit && reply.code == 0);
    operation(&report, success, task == Task::Check)
}

pub type Job = Worker<Value>;

#[repr(C)]
pub struct Launch {
    job: *mut Job,
    kind: u32,
}

/// # Safety
/// Each non-null input must point to its stated number of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_package_job_start(
    name: *const u8, name_len: usize, channel: *const u8, channel_len: usize,
    report: *const u8, report_len: usize, has_error: bool, offered: bool,
) -> Launch {
    let refused = Launch { job: ptr::null_mut(), kind: 0 };
    if name.is_null() || (channel.is_null() && channel_len != 0) || name_len > 7 || channel_len > 8 {
        return refused;
    }
    let target = if channel_len == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(channel, channel_len) } };
    let (Ok(name), Ok(channel)) = (
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(name, name_len) }),
        std::str::from_utf8(target),
    ) else {
        return refused;
    };
    let Some(task) = Task::parse(name, (!channel.is_empty()).then_some(channel)) else {
        return refused;
    };
    if !task.admitted(&unsafe { document(report, report_len) }, has_error, offered) {
        return refused;
    }
    let kind = match task {
        Task::Check => 1,
        Task::Update => 2,
        Task::Channel(_) => 3,
    };
    let job = Job::start("uke-package-task", execute(task, command(task)))
        .map_or(ptr::null_mut(), |job| Box::into_raw(Box::new(job)));
    Launch { job, kind }
}

/// # Safety
/// Drop once after removing the notifier and all remaining references to the job.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_package_job_drop(job: *mut Job) {
    if !job.is_null() {
        drop(unsafe { Box::from_raw(job) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_package_job_fd(job: &Job) -> i32 {
    job.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_package_job_take(job: &Job) -> *mut c_char {
    job.take().map_or(ptr::null_mut(), |report| text(report.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn uses_the_same_fixed_package_contract_and_external_authorization_agent() {
        let command = command(Task::Channel("test"));
        let native = command.as_std();
        assert_eq!(native.get_program(), "/usr/bin/pkexec");
        assert!(native.get_args().eq(["--disable-internal-agent", "/usr/libexec/uke-control-qt/package-task", "channel", "test"].map(OsStr::new)));
        assert_eq!(Task::from_words(&["channel".into(), "test".into()]).unwrap().control_arguments(),
            ["channel", "select", "test", "--yes"]);
    }

    #[test]
    fn notifies_once_with_the_final_large_output_report() {
        let mut helper = Command::new("/usr/bin/bash");
        helper.args(["-c", r#"printf '%-2097400s' x
printf '%s' '{"schema":"org.uke.control.packages.v1","preview_only":true,"packages":[{"action":"Upgrade","package":"uke-control"}]}'"#]);
        // The retained spaces precede the JSON and the older non-JSON byte falls out.
        let job = Job::start("uke-package-task", execute(Task::Check, helper)).unwrap();
        let mut fd = libc::pollfd { fd: job.fd(), events: libc::POLLIN, revents: 0 };
        assert_eq!(unsafe { libc::poll(&mut fd, 1, 2000) }, 1);
        let report = job.take().unwrap();
        assert_eq!(report["confirmed"], true);
        assert_eq!(report["packages"][0], "uke-control");
        assert!(job.take().is_none());
        assert_eq!(unsafe { libc::poll(&mut fd, 1, 0) }, 0);
    }
}
