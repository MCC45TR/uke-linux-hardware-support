// SPDX-License-Identifier: MIT

use crate::process;
use serde_json::{json, Value};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};

const DEVICE: &str = "/dev/cpu_dma_latency";
pub const USAGE: &str = "Usage: ukectl pm-qos status | pm-qos hold PID LIMIT_US MILLISECONDS";

pub struct Request {
    pid: libc::pid_t,
    limit: i32,
    millis: u32,
}

pub fn request(args: &[OsString]) -> Option<Request> {
    let [pid, limit, millis] = args else { return None };
    let pid = pid.to_str()?.parse().ok().filter(|&pid| pid > 1)?;
    let limit = limit.to_str()?.parse().ok().filter(|limit| (50..=2000).contains(limit))?;
    let millis = millis.to_str()?.parse().ok().filter(|ms| (100..=5000).contains(ms))?;
    Some(Request { pid, limit, millis })
}

fn device(write: bool) -> io::Result<File> {
    let file = OpenOptions::new().read(true).write(write)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(DEVICE)?;
    if !file.metadata()?.file_type().is_char_device() {
        return Err(io::Error::other("The CPU DMA latency endpoint is not a character device"));
    }
    Ok(file)
}

fn read_limit() -> io::Result<i32> {
    let mut data = [0; std::mem::size_of::<i32>()];
    device(false)?.read_exact(&mut data)?;
    Ok(i32::from_ne_bytes(data))
}

pub fn status() -> Result<Value, String> {
    read_limit().map(|limit| json!({"effective_limit_us": limit}))
        .map_err(|err| format!("Cannot read the CPU PM QoS aggregate: {err}"))
}

fn uid_from_status(status: &str, expected: libc::uid_t) -> bool {
    let Some(value) = status.lines().find_map(|line| line.strip_prefix("Uid:")) else { return false };
    value.split_ascii_whitespace().map(|part| part.parse::<libc::uid_t>().ok())
        .eq([Some(expected); 4])
}

fn caller_uid(sudo_uid: Option<&OsStr>, effective: libc::uid_t) -> io::Result<libc::uid_t> {
    if effective != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "A CPU PM QoS lease requires root"));
    }
    match sudo_uid {
        None => Ok(effective),
        Some(value) => value.to_str().and_then(|uid| uid.parse().ok())
            .ok_or_else(|| io::Error::other("Cannot identify the invoking account")),
    }
}

fn read_events(fds: &mut [libc::pollfd], timeout: libc::c_int) -> io::Result<()> {
    loop {
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) } >= 0 {
            if fds.iter().any(|fd| fd.revents & (libc::POLLERR | libc::POLLNVAL) != 0) {
                return Err(io::Error::other("Cannot monitor the CPU PM QoS lease"));
            }
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

pub(crate) fn lease_timer(millis: u32) -> io::Result<OwnedFd> {
    // BOOTTIME includes time spent suspended. This timer need not wake the system.
    let fd = unsafe { libc::timerfd_create(libc::CLOCK_BOOTTIME, libc::TFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let interval = libc::itimerspec {
        it_interval: libc::timespec { tv_sec: 0, tv_nsec: 0 },
        it_value: libc::timespec {
            tv_sec: (millis / 1000) as libc::time_t,
            tv_nsec: ((millis % 1000) * 1_000_000) as libc::c_long,
        },
    };
    if unsafe { libc::timerfd_settime(fd.as_raw_fd(), 0, &interval, std::ptr::null_mut()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

fn hold_until_exit(req: Request) -> io::Result<Value> {
    let caller = caller_uid(env::var_os("SUDO_UID").as_deref(), unsafe { libc::geteuid() })?;
    let target = process::open_pidfd(req.pid).ok_or_else(|| io::Error::other("Cannot open the workload process descriptor"))?;
    let status = fs::read_to_string(format!("/proc/{}/status", req.pid))?;
    if !uid_from_status(&status, caller) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "The workload must belong to the invoking account"));
    }
    let target_event = libc::pollfd { fd: target.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let mut initial = [target_event];
    read_events(&mut initial, 0)?;
    if initial[0].revents != 0 {
        return Err(io::Error::other("The workload process has already exited"));
    }
    let initial_limit = read_limit()?;
    let mut lease = device(true)?;
    let timer = lease_timer(req.millis)?;
    lease.write_all(&req.limit.to_ne_bytes())?;
    let active_limit = read_limit()?;
    if active_limit > req.limit {
        return Err(io::Error::other("The kernel did not apply the requested CPU PM QoS limit"));
    }
    let mut watches = [target_event, libc::pollfd { fd: timer.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
    read_events(&mut watches, -1)?;
    let reason = if watches[0].revents & (libc::POLLIN | libc::POLLHUP) != 0 {
        "workload_exited"
    } else if watches[1].revents & libc::POLLIN != 0 {
        "deadline"
    } else {
        return Err(io::Error::other("The CPU PM QoS deadline became unavailable"));
    };
    drop(lease);
    Ok(json!({
        "pid": req.pid, "requested_limit_us": req.limit, "maximum_duration_ms": req.millis,
        "initial_limit_us": initial_limit, "active_limit_us": active_limit,
        "released_limit_us": read_limit()?, "release_reason": reason,
    }))
}

pub fn hold(req: Request) -> Result<Value, String> {
    hold_until_exit(req).map_err(|err| format!("CPU PM QoS lease failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bounded_requests_and_checks_all_process_credentials() {
        let args = ["123", "100", "5000"].map(OsString::from);
        let lease = request(&args).unwrap();
        assert_eq!((lease.pid, lease.limit, lease.millis), (123, 100, 5000));
        for invalid in [["1", "100", "500"], ["123", "49", "500"], ["123", "2001", "500"],
            ["123", "100", "99"], ["123", "100", "5001"]] {
            assert!(request(&invalid.map(OsString::from)).is_none());
        }
        assert!(uid_from_status("Name: sleep\nUid:\t1000\t1000\t1000\t1000\n", 1000));
        assert!(!uid_from_status("Uid:\t1000\t0\t1000\t1000\n", 1000));
        assert!(!uid_from_status("Uid:\t1000\t1000\t1000\n", 1000));
        assert!(caller_uid(Some(OsStr::new("1000")), 1000).is_err());
    }
}
