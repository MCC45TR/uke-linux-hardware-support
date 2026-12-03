// SPDX-License-Identifier: MIT

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub(super) struct Reading {
    pub(super) error: libc::c_int,
    pub(super) start_ns: u64,
    pub(super) receipt_ns: u64,
    pub(super) text: Vec<u8>,
    pub(super) number: Option<i64>,
    pub(super) validity: &'static str,
}

impl Default for Reading {
    fn default() -> Self {
        Self { error: 0, start_ns: 0, receipt_ns: 0, text: Vec::new(), number: None, validity: "unavailable" }
    }
}

pub(super) fn now(clock: libc::clockid_t) -> u64 {
    let mut sample = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    if unsafe { libc::clock_gettime(clock, &mut sample) } != 0 {
        return 0;
    }
    let seconds = u64::try_from(sample.tv_sec).ok();
    let nanos = u64::try_from(sample.tv_nsec).ok();
    seconds.and_then(|seconds| seconds.checked_mul(1_000_000_000))
        .zip(nanos).and_then(|(seconds, nanos)| seconds.checked_add(nanos)).unwrap_or(0)
}

#[repr(C)]
struct Reply {
    error: libc::c_int,
    length: u32,
    data: [u8; 516],
}

impl Reply {
    fn new() -> Self { Self { error: 0, length: 0, data: [0; 516] } }
}

fn child_read(path: &CStr, pipe_read: libc::c_int, pipe_write: libc::c_int) -> ! {
    // The fork child uses only raw syscalls before exit.
    unsafe {
        libc::close(pipe_read);
        let mut reply = Reply::new();
        let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK);
        if fd < 0 {
            reply.error = *libc::__errno_location();
        } else {
            loop {
                let len = libc::read(fd, reply.data.as_mut_ptr().cast(), 513);
                if len < 0 && *libc::__errno_location() == libc::EINTR {
                    continue;
                }
                if len < 0 {
                    reply.error = *libc::__errno_location();
                } else if len > 512 {
                    reply.error = libc::EOVERFLOW;
                } else {
                    reply.length = len as u32;
                }
                break;
            }
            libc::close(fd);
        }
        let size = std::mem::size_of::<Reply>();
        loop {
            let written = libc::write(pipe_write, std::ptr::from_ref(&reply).cast(), size);
            if written < 0 && *libc::__errno_location() == libc::EINTR {
                continue;
            }
            libc::close(pipe_write);
            libc::_exit(i32::from(written != size as libc::ssize_t));
        }
    }
}

fn wait_reply(fd: &OwnedFd, deadline: u64, reply: &mut Reply) -> libc::c_int {
    let mut descriptor = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let ready = loop {
        let timeout = deadline.saturating_sub(now(libc::CLOCK_MONOTONIC)).div_ceil(1_000_000).min(3_000) as libc::c_int;
        let ready = unsafe { libc::poll(&mut descriptor, 1, timeout) };
        if ready < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR)
            && now(libc::CLOCK_MONOTONIC) < deadline
        {
            continue;
        }
        break ready;
    };
    if ready == 0 {
        return libc::ETIMEDOUT;
    }
    if ready < 0 {
        return libc::EIO;
    }
    let size = std::mem::size_of::<Reply>();
    loop {
        let read = unsafe { libc::read(fd.as_raw_fd(), std::ptr::from_mut(reply).cast(), size) };
        if read < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        return if read == size as libc::ssize_t { 0 } else { libc::EIO };
    }
}

fn reap(child: libc::pid_t) -> io::Result<()> {
    let began = Instant::now();
    loop {
        let result = unsafe { libc::waitpid(child, std::ptr::null_mut(), libc::WNOHANG) };
        if result == child || (result < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)) {
            return Ok(());
        }
        if began.elapsed() >= Duration::from_secs(1) {
            return Err(io::Error::other("sysfs_worker_did_not_exit"));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn validity(error: libc::c_int) -> &'static str {
    match error {
        libc::ENOENT | libc::EOPNOTSUPP => "unsupported",
        libc::ENODATA => "unavailable",
        libc::EAGAIN => "not_ready",
        libc::ETIMEDOUT => "read_timeout",
        _ => "read_error",
    }
}

pub(super) fn read_field(path: &Path, deadline: u64) -> io::Result<Reading> {
    let mut reading = Reading { start_ns: now(libc::CLOCK_BOOTTIME), ..Reading::default() };
    let start = now(libc::CLOCK_MONOTONIC);
    if start >= deadline {
        reading.error = libc::ETIMEDOUT;
        reading.validity = "session_timeout";
        return Ok(reading);
    }
    let read_deadline = deadline.min(start.saturating_add(3_000_000_000));
    let name = CString::new(path.as_os_str().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut descriptors = [0; 2];
    if unsafe { libc::pipe2(descriptors.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        reading.error = io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO);
        reading.validity = "read_error";
        return Ok(reading);
    }
    let read_end = unsafe { OwnedFd::from_raw_fd(descriptors[0]) };
    let write_end = unsafe { OwnedFd::from_raw_fd(descriptors[1]) };
    let child = unsafe { libc::fork() };
    if child == 0 {
        child_read(&name, read_end.as_raw_fd(), write_end.as_raw_fd());
    }
    if child < 0 {
        reading.error = io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO);
        reading.validity = "read_error";
        return Ok(reading);
    }
    drop(write_end);
    let mut reply = Reply::new();
    let pipe_error = wait_reply(&read_end, read_deadline, &mut reply);
    drop(read_end);
    if pipe_error != 0 {
        unsafe { libc::kill(child, libc::SIGKILL) };
    }
    reap(child)?;
    reading.receipt_ns = now(libc::CLOCK_BOOTTIME);
    reading.error = if pipe_error == 0 { reply.error } else { pipe_error };
    if reading.error != 0 {
        reading.validity = validity(reading.error);
        return Ok(reading);
    }
    if reply.length > 512 {
        reading.error = libc::EOVERFLOW;
        reading.validity = "read_error";
        return Ok(reading);
    }
    reading.text = reply.data[..reply.length as usize].to_vec();
    while reading.text.last().is_some_and(|byte| matches!(*byte, b'\r' | b'\n')) {
        reading.text.pop();
    }
    reading.number = std::str::from_utf8(&reading.text).ok().filter(|text| !text.starts_with('+'))
        .and_then(|text| text.parse().ok());
    reading.validity = "unqualified";
    Ok(reading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_model::checkpoint::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn reads_bounded_firmware_text_without_opening_a_symlink_or_overlong_record() {
        let root = Scratch::new();
        let path = root.0.join("measurement");
        let deadline = || now(libc::CLOCK_MONOTONIC) + 3_000_000_000;
        let expired = read_field(&path, 0).unwrap();
        assert_eq!(expired.validity, "session_timeout");
        assert_eq!(expired.receipt_ns, 0);
        assert_eq!(read_field(&path, deadline()).unwrap().validity, "unsupported");
        fs::write(&path, b"-1000\r\n").unwrap();
        let valid = read_field(&path, deadline()).unwrap();
        assert_eq!(valid.number, Some(-1000));
        assert_eq!(valid.text, b"-1000");
        assert!(valid.receipt_ns >= valid.start_ns);
        fs::write(&path, b"+2\n").unwrap();
        assert_eq!(read_field(&path, deadline()).unwrap().number, None);
        fs::write(&path, [b'x'; 513]).unwrap();
        assert_eq!(read_field(&path, deadline()).unwrap().error, libc::EOVERFLOW);
        let link = root.0.join("substitute");
        symlink(&path, &link).unwrap();
        assert_eq!(read_field(&link, deadline()).unwrap().error, libc::ELOOP);
    }

    #[test]
    fn expires_unresponsive_worker_replies_without_an_unbounded_wait() {
        let mut descriptors = [0; 2];
        assert_eq!(unsafe { libc::pipe2(descriptors.as_mut_ptr(), libc::O_CLOEXEC) }, 0);
        let read_end = unsafe { OwnedFd::from_raw_fd(descriptors[0]) };
        let _write_end = unsafe { OwnedFd::from_raw_fd(descriptors[1]) };
        let clock = now(libc::CLOCK_MONOTONIC);
        assert_eq!(wait_reply(&read_end, clock + 15_000_000, &mut Reply::new()), libc::ETIMEDOUT);
    }
}
