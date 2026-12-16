// SPDX-License-Identifier: MIT

use crate::task_io::{capture, ChildReply, OutputLimit, Worker};
use std::io::ErrorKind;
use std::ptr;
use std::time::Duration;
use tokio::process::Command;

const HELPER: &str = "/usr/libexec/uke-control-qt/kernel-information";
const MAX_OUTPUT: usize = 128 * 1024;
const DEADLINE: Duration = Duration::from_secs(20);

fn command(kind: &str) -> Option<Command> {
    let mut helper = match kind {
        "dock" => Command::new(HELPER),
        "quick-status" | "charging" | "charging-observations" | "tag" | "display-resources" => {
            let mut helper = Command::new("/usr/bin/pkexec");
            helper.arg(HELPER);
            helper
        }
        _ => return None,
    };
    helper.arg(kind);
    Some(helper)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Provider,
    TooLarge,
    TimedOut,
}

async fn read(command: Command, deadline: Duration) -> Result<ChildReply, Failure> {
    match tokio::time::timeout(deadline, capture(command, OutputLimit::Reject(MAX_OUTPUT))).await {
        Ok(Ok(reply)) => Ok(reply),
        Ok(Err(err)) if err.kind() == ErrorKind::InvalidData => Err(Failure::TooLarge),
        Ok(Err(_)) => Err(Failure::Provider),
        Err(_) => Err(Failure::TimedOut),
    }
}

pub type KernelRead = Worker<Result<ChildReply, Failure>>;

#[repr(C)]
pub struct Observation {
    reply: *mut ChildReply,
    data: *const u8,
    length: usize,
    status: i32,
    ready: bool,
    truncated: bool,
    timed_out: bool,
}

/// # Safety
/// The input must point to its stated number of readable bytes.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_kernel_read_start(kind: *const u8, length: usize) -> *mut KernelRead {
    if kind.is_null() || length > 21 {
        return ptr::null_mut();
    }
    let Ok(kind) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(kind, length) }) else {
        return ptr::null_mut();
    };
    let Some(command) = command(kind) else { return ptr::null_mut() };
    Worker::start("uke-kernel-information", read(command, DEADLINE))
        .map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_kernel_read_fd(task: &KernelRead) -> i32 {
    task.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_kernel_read_take(task: &KernelRead) -> Observation {
    let result = task.take();
    let mut observation = Observation {
        reply: ptr::null_mut(),
        data: ptr::null(),
        length: 0,
        status: 69,
        ready: result.is_some(),
        truncated: false,
        timed_out: false,
    };
    match result {
        Some(Ok(reply)) => {
            observation.data = reply.data.as_ptr();
            observation.length = reply.data.len();
            observation.status = reply.code;
            observation.reply = Box::into_raw(Box::new(reply));
        }
        Some(Err(Failure::TooLarge)) => observation.truncated = true,
        Some(Err(Failure::TimedOut)) => observation.timed_out = true,
        _ => {}
    }
    observation
}

/// # Safety
/// The reply owns its byte buffer and must be dropped once after its last use.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_kernel_reply_drop(reply: *mut ChildReply) {
    if !reply.is_null() {
        drop(unsafe { Box::from_raw(reply) });
    }
}

/// # Safety
/// Drop once after removing the notifier and all remaining task references.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_kernel_read_drop(task: *mut KernelRead) {
    if !task.is_null() {
        drop(unsafe { Box::from_raw(task) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn uses_the_existing_helper_and_privilege_for_each_page() {
        for kind in ["quick-status", "charging", "charging-observations", "tag", "display-resources"] {
            let task = command(kind).unwrap();
            let task = task.as_std();
            assert_eq!(task.get_program(), "/usr/bin/pkexec");
            assert!(task.get_args().eq([HELPER, kind].map(OsStr::new)));
        }
        let dock = command("dock").unwrap();
        assert_eq!(dock.as_std().get_program(), HELPER);
        assert!(dock.as_std().get_args().eq([OsStr::new("dock")]));
        assert!(command("power-off").is_none());
    }

    #[test]
    fn notifies_once_and_preserves_exact_provider_bytes_and_status() {
        let mut helper = Command::new("/usr/bin/bash");
        helper.args(["-c", r#"printf '\377\000A'; exit 17"#]);
        let task = Worker::start("test-observation", read(helper, DEADLINE)).unwrap();
        assert!(crate::task_io::wait_readable(task.fd(), Duration::from_secs(2)).unwrap());
        let result = uke_qt_kernel_read_take(&task);
        assert!(result.ready && !result.truncated && !result.timed_out);
        assert_eq!(result.status, 17);
        assert_eq!(unsafe { std::slice::from_raw_parts(result.data, result.length) }, [255, 0, b'A']);
        unsafe { uke_qt_kernel_reply_drop(result.reply) };
        assert!(!uke_qt_kernel_read_take(&task).ready);
        assert!(!crate::task_io::wait_readable(task.fd(), Duration::ZERO).unwrap());
    }

    #[tokio::test]
    async fn rejects_oversize_output_and_bounds_a_stalled_read() {
        let mut exact = Command::new("/usr/bin/bash");
        exact.args(["-c", "printf '%131072s' x"]);
        assert_eq!(read(exact, DEADLINE).await.unwrap().data.len(), MAX_OUTPUT);
        let mut oversize = Command::new("/usr/bin/bash");
        oversize.args(["-c", "printf '%131073s' x"]);
        assert_eq!(read(oversize, DEADLINE).await.err(), Some(Failure::TooLarge));
        let mut stalled = Command::new("/usr/bin/sleep");
        stalled.arg("10");
        assert_eq!(read(stalled, Duration::from_millis(50)).await.err(), Some(Failure::TimedOut));
    }
}
