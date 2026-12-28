// SPDX-License-Identifier: MIT

use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub fn capture(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    capture_with_pidfd(command, timeout, limit, open_pidfd)
}

pub fn capture_stdout(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    collect(command, timeout, limit, open_pidfd, Stderr::Inherit)?.into_capture()
}

pub fn capture_stdout_quiet(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    collect(command, timeout, limit, open_pidfd, Stderr::Discard)?.into_capture()
}

/// Keep the caller's fixed environment and the original deadline across
/// retries. Only stdout is part of the helper's reply.
pub fn capture_stdout_quiet_until(
    command: &mut Command,
    deadline: Instant,
    limit: usize,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    if Instant::now() >= deadline {
        return Err(io::ErrorKind::TimedOut.into());
    }
    collect_until(command, deadline, limit, open_pidfd, Stderr::Discard)?.into_capture()
}

pub fn report(command: &mut Command, timeout: Duration, limit: usize) -> (u8, Vec<u8>) {
    let report = bounded_report(command, timeout, limit);
    (report.status, report.output)
}

pub struct Report {
    pub status: u8,
    pub output: Vec<u8>,
    pub truncated: bool,
}

pub fn bounded_report(command: &mut Command, timeout: Duration, limit: usize) -> Report {
    let (exit, mut output, failure) = match collect(command, timeout, limit, open_pidfd, Stderr::Capture) {
        Ok(collected) => (Some(collected.exit), collected.output, collected.failure),
        Err(error) => (None, Vec::new(), Some(error)),
    };
    let failure = failure.as_ref().map(io::Error::kind);
    let truncated = failure == Some(io::ErrorKind::InvalidData);
    let status = match failure {
        None => exit.and_then(|status| status.code().or_else(|| status.signal().map(|signal| 128 + signal)))
            .and_then(|code| u8::try_from(code).ok()).unwrap_or(125),
        Some(io::ErrorKind::NotFound) if exit.is_none() => 127,
        Some(io::ErrorKind::TimedOut | io::ErrorKind::InvalidData) => {
            output.extend_from_slice(b"\n[collection bounded by time/output limit]\n");
            124
        }
        _ => {
            output.extend_from_slice(b"\n[command output or wait failed]\n");
            125
        }
    };
    Report { status, output, truncated }
}

pub fn rpm_matches(result: &str, capability: &str, version: &str) -> bool {
    let prefix = format!("{capability}\t");
    let expected = format!("{prefix}{version}");
    result.ends_with('\n') && result.split_terminator('\n').filter(|line| line.starts_with(&prefix)).eq([expected.as_str()])
}

pub fn rpm_api(capability: &str, version: &str) -> bool {
    let mut rpm = Command::new("/usr/bin/rpm");
    rpm.args(["-q", "--whatprovides", "--qf", "[%{PROVIDENAME}\\t%{PROVIDEVERSION}\\n]", capability]);
    capture(&mut rpm, Duration::from_secs(5), 65_536).is_ok_and(|(status, output)|
        status.success() && std::str::from_utf8(&output).is_ok_and(|output| rpm_matches(output, capability, version)))
}

fn capture_with_pidfd(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
    pidfd: impl FnOnce(libc::pid_t) -> Option<OwnedFd>,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    collect(command, timeout, limit, pidfd, Stderr::Capture)?.into_capture()
}

enum Stderr {
    Capture,
    Inherit,
    Discard,
}

struct Collected {
    exit: ExitStatus,
    output: Vec<u8>,
    failure: Option<io::Error>,
}

impl Collected {
    fn into_capture(self) -> io::Result<(ExitStatus, Vec<u8>)> {
        match self.failure {
            Some(error) => Err(error),
            None => Ok((self.exit, self.output)),
        }
    }
}

fn collect(
    command: &mut Command,
    timeout: Duration,
    limit: usize,
    pidfd: impl FnOnce(libc::pid_t) -> Option<OwnedFd>,
    stderr: Stderr,
) -> io::Result<Collected> {
    let deadline = Instant::now() + timeout;
    let explicit_locale = command.get_envs()
        .any(|(key, value)| key == "LC_ALL" && value.is_some());
    if !explicit_locale {
        command.env("LC_ALL", "C");
    }
    command.env("SYSTEMD_COLORS", "0").env("SYSTEMD_PAGER", "cat");
    collect_until(command, deadline, limit, pidfd, stderr)
}

fn collect_until(
    command: &mut Command,
    deadline: Instant,
    limit: usize,
    pidfd: impl FnOnce(libc::pid_t) -> Option<OwnedFd>,
    stderr: Stderr,
) -> io::Result<Collected> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    let stderr = match stderr {
        Stderr::Capture => Stdio::from(OwnedFd::from(writer.try_clone()?)),
        Stderr::Inherit => Stdio::inherit(),
        Stderr::Discard => Stdio::null(),
    };
    let writer = OwnedFd::from(writer);
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::from(writer))
        .stderr(stderr)
        .process_group(0)
        .spawn()?;
    // Command retains the descriptors installed above. Close the parent's
    // writer copies before waiting for EOF from the child process group.
    command.stdout(Stdio::null()).stderr(Stdio::null());

    let pid = child.id() as libc::pid_t;
    let mut output = Vec::new();
    let failure = read_until_exit(reader, pid, pidfd(pid), deadline, limit, &mut output).err();
    if failure.is_some() {
        // The child has not been reaped, so its process group ID cannot be
        // reused by an unrelated process between a timeout and this kill.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    Ok(Collected { exit: child.wait()?, output, failure })
}

fn open_pidfd(pid: libc::pid_t) -> Option<OwnedFd> {
    // pidfd_open returns a new descriptor for this unreaped child.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) })
}

pub(crate) fn child_exited(pid: libc::pid_t) -> io::Result<bool> {
    // WNOWAIT observes an exited child without releasing its process group ID.
    let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
    let result = unsafe {
        libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            info.as_mut_ptr(),
            libc::WNOHANG | libc::WEXITED | libc::WNOWAIT,
        )
    };
    if result == 0 {
        return Ok(unsafe { info.assume_init().si_pid() } == pid);
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::Interrupted {
        return Ok(false);
    }
    Err(error)
}

fn read_until_exit(
    mut reader: UnixStream,
    pid: libc::pid_t,
    pidfd: Option<OwnedFd>,
    deadline: Instant,
    limit: usize,
    output: &mut Vec<u8>,
) -> io::Result<()> {
    let mut interests = [
        libc::pollfd {
            fd: reader.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: pidfd.as_ref().map_or(-1, AsRawFd::as_raw_fd),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let mut exited = false;
    let mut buffer = [0u8; 4096];

    while interests[0].fd >= 0 || !exited {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let maximum = if pidfd.is_none() && !exited {
            50
        } else {
            libc::c_int::MAX as u128
        };
        let milliseconds = remaining.as_millis().clamp(1, maximum);
        // Both polled descriptors are owned above for the duration of poll.
        let ready = unsafe {
            libc::poll(
                interests.as_mut_ptr(),
                interests.len() as libc::nfds_t,
                milliseconds as libc::c_int,
            )
        };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if interests[1].revents != 0 || (pidfd.is_none() && !exited && child_exited(pid)?) {
            interests[1].fd = -1;
            exited = true;
        }
        if interests[0].revents == 0 {
            continue;
        }
        match reader.read(&mut buffer) {
            Ok(0) => interests[0].fd = -1,
            Ok(count) if count <= limit - output.len() => {
                output.extend_from_slice(&buffer[..count]);
            }
            Ok(_) => {
                output.extend_from_slice(&buffer[..limit - output.len()]);
                return Err(io::Error::new(io::ErrorKind::InvalidData, "output limit exceeded"));
            }
            Err(error)
                if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn captures_both_streams_and_real_exit_status() {
        let (status, bytes) = capture(
            &mut shell("printf one; printf two >&2; exit 7"),
            Duration::from_secs(2),
            6,
        )
        .unwrap();
        assert_eq!(status.code(), Some(7));
        assert_eq!(bytes, b"onetwo");
    }

    #[test]
    fn stdout_capture_keeps_child_diagnostics_out_of_protocol_output() {
        let (status, bytes) = capture_stdout(
            &mut shell("printf json; printf 'test diagnostic\\n' >&2; exit 9"),
            Duration::from_secs(2),
            4,
        ).unwrap();
        assert_eq!(status.code(), Some(9));
        assert_eq!(bytes, b"json");
    }

    #[test]
    fn rejects_truncated_output() {
        let error = capture(&mut shell("printf data"), Duration::from_secs(2), 3).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn retains_only_the_admitted_prefix_in_diagnostic_reports() {
        let report = bounded_report(&mut shell("printf data"), Duration::from_secs(2), 3);
        assert_eq!(report.status, 124);
        assert!(report.truncated);
        assert_eq!(report.output, b"dat\n[collection bounded by time/output limit]\n");
    }

    #[test]
    fn bounds_a_child_after_it_closes_both_streams() {
        let error = capture(
            &mut shell("exec 1>&- 2>&-; exec /usr/bin/sleep 10"),
            Duration::from_millis(100),
            32,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn bounds_a_descendant_that_keeps_the_stream_open() {
        let error = capture(
            &mut shell("/usr/bin/sleep 10 & exit 0"),
            Duration::from_millis(100),
            32,
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn preserves_explicit_child_locale() {
        let mut child = shell("printf '%s' \"$LC_ALL\"");
        child.env("LC_ALL", "C.UTF-8");
        let (status, bytes) = capture(&mut child, Duration::from_secs(2), 16).unwrap();
        assert!(status.success());
        assert_eq!(bytes, b"C.UTF-8");
    }

    #[test]
    fn preserves_child_status_without_pidfd_access() {
        let (status, bytes) = capture_with_pidfd(
            &mut shell("printf '%s' \"$LC_ALL\"; exit 19"),
            Duration::from_secs(2),
            16,
            |_| None,
        )
        .unwrap();
        assert_eq!(status.code(), Some(19));
        assert_eq!(bytes, b"C");
    }
}
