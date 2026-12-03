// SPDX-License-Identifier: MIT

use super::{Access, Entry, Execution, Language, Mode, Review};
use crate::process::child_exited;
use std::io::{self, IsTerminal, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const STDOUT_LIMIT: usize = 1024 * 1024;
const STDERR_LIMIT: usize = 256 * 1024;
const GRACE: Duration = Duration::from_millis(200);

fn reset_child_context() -> io::Result<()> {
    // The child runs this hook after fork and before exec. Keep it to
    // async-signal-safe operations and leave the exec error pipe intact.
    let mut mask: libc::sigset_t = unsafe { std::mem::zeroed() };
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = libc::SIG_DFL;
    unsafe {
        libc::sigemptyset(&mut mask);
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigprocmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error());
        }
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGPIPE, libc::SIGQUIT] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn command(review: &Review, authorize: bool) -> Command {
    let arguments = review.arguments();
    let mut request = if authorize && review.access() == Access::Root && unsafe { libc::geteuid() } != 0 {
        let mut sudo = Command::new("/usr/bin/sudo");
        sudo.arg("--").args(arguments);
        sudo
    } else {
        let mut direct = Command::new(&arguments[0]);
        direct.args(&arguments[1..]);
        direct
    };
    unsafe { request.pre_exec(reset_child_context); }
    request
}

fn exit(status: ExitStatus) -> i32 {
    status.code().or_else(|| status.signal().map(|signal| 128 + signal)).unwrap_or(125)
}

pub fn run_terminal(review: &Review, mode: Mode, language: Language, phrase: &str, approved: bool) -> Result<Entry, String> {
    if review.admit(mode, language, phrase, approved)? != Execution::Terminal {
        return Err("This action requires terminal execution".into());
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("This action requires an interactive terminal".into());
    }
    let began = Instant::now();
    let mut entry = Entry::new(review);
    entry.running = false;
    entry.status = match command(review, true).status() {
        Ok(status) => exit(status),
        Err(error) => {
            entry.error = format!("Cannot start command: {error}").into_bytes();
            127
        }
    };
    entry.elapsed_ms = began.elapsed().as_millis() as u64;
    Ok(entry)
}

#[derive(Clone, Copy, Debug)]
enum Finish {
    Cancelled,
    TimedOut,
    Truncated,
    ReadError,
}

pub struct Query {
    child: Option<Child>,
    output: Option<ChildStdout>,
    error: Option<ChildStderr>,
    entry: Option<Entry>,
    started: Instant,
    timeout: Duration,
    termination: Option<(Instant, Finish)>,
}

impl Query {
    pub fn start(review: &Review, mode: Mode, language: Language) -> Result<Self, String> {
        if review.admit(mode, language, "", false)? != Execution::Capture {
            return Err("Only captured read-only queries may run in the background".into());
        }
        let timeout = review.capture_timeout().ok_or("Invalid query timeout")?;
        Self::spawn(command(review, false), Entry::new(review), timeout)
    }

    fn spawn(mut command: Command, mut entry: Entry, timeout: Duration) -> Result<Self, String> {
        let started = Instant::now();
        let mut child = match command.stdin(Stdio::null()).stdout(Stdio::piped())
            .stderr(Stdio::piped()).process_group(0).spawn()
        {
            Ok(child) => child,
            Err(error) => {
                entry.running = false;
                entry.status = 127;
                entry.error = format!("Cannot start command: {error}").into_bytes();
                return Ok(Self { child: None, output: None, error: None, entry: Some(entry), started, timeout, termination: None });
            }
        };
        let output = child.stdout.take().expect("piped query stdout");
        let error = child.stderr.take().expect("piped query stderr");
        for fd in [output.as_raw_fd(), error.as_raw_fd()] {
            if unsafe { libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK) } != 0 {
                // No other wait has taken place, so this is still our group.
                unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL); }
                let _ = child.wait();
                return Err("Cannot make query pipes nonblocking".into());
            }
        }
        Ok(Self { child: Some(child), output: Some(output), error: Some(error),
            entry: Some(entry), started, timeout, termination: None })
    }

    pub fn result(&self) -> &Entry {
        self.entry.as_ref().expect("query result")
    }

    pub fn into_result(mut self) -> Option<Entry> {
        if self.child.is_some() {
            return None;
        }
        self.entry.take()
    }

    pub fn cancel(&mut self) {
        self.terminate(Finish::Cancelled);
    }

    fn terminate(&mut self, reason: Finish) {
        if let (Some(child), None) = (&self.child, self.termination) {
            let pid = child.id() as libc::pid_t;
            self.termination = Some((Instant::now(), reason));
            let entry = self.entry.as_mut().expect("running query result");
            entry.cancelled = matches!(reason, Finish::Cancelled);
            entry.timed_out = matches!(reason, Finish::TimedOut);
            // The own child remains unreaped until the pipes close.
            unsafe { libc::kill(-pid, libc::SIGTERM); }
        }
    }

    pub fn poll(&mut self) {
        let Some(child) = &self.child else { return; };
        let pid = child.id() as libc::pid_t;
        let entry = self.entry.as_mut().expect("running query result");
        entry.elapsed_ms = self.started.elapsed().as_millis() as u64;
        let stdout = drain(&mut self.output, &mut entry.output, STDOUT_LIMIT);
        let stderr = drain(&mut self.error, &mut entry.error, STDERR_LIMIT);
        if matches!(stdout, Ok(true)) || matches!(stderr, Ok(true)) {
            entry.truncated = true;
            self.terminate(Finish::Truncated);
        } else if stdout.is_err() || stderr.is_err() {
            entry.error.extend_from_slice(b"\nOutput read failed");
            self.terminate(Finish::ReadError);
        }
        let exited = match child_exited(pid) {
            Ok(exited) => exited,
            Err(_) => {
                self.entry.as_mut().expect("running query result").error
                    .extend_from_slice(b"\nQuery child ownership was lost");
                self.termination = None;
                self.complete(125);
                return;
            }
        };
        if self.started.elapsed() >= self.timeout {
            self.terminate(Finish::TimedOut);
        }
        if self.termination.is_some_and(|(at, _)| at.elapsed() >= GRACE) {
            unsafe { libc::kill(-pid, libc::SIGKILL); }
            self.output = None;
            self.error = None;
        }
        if exited && self.output.is_none() && self.error.is_none() {
            let status = self.child.as_mut().and_then(|child| child.wait().ok()).map(exit).unwrap_or(125);
            self.complete(status);
        }
    }

    fn complete(&mut self, status: i32) {
        let entry = self.entry.as_mut().expect("query result");
        entry.status = match self.termination {
            Some((_, Finish::Cancelled)) => 130,
            Some((_, Finish::TimedOut | Finish::Truncated)) => 124,
            Some((_, Finish::ReadError)) => 125,
            None => status,
        };
        entry.running = false;
        self.child = None;
        self.output = None;
        self.error = None;
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        self.cancel();
        while self.child.is_some() && self.termination.is_some_and(|(at, _)| at.elapsed() < Duration::from_millis(400)) {
            self.poll();
            if self.child.is_some() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if let Some(mut child) = self.child.take() {
            // An uninterruptible child does not hold the terminal open.
            unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL); }
            let _ = std::thread::Builder::new().spawn(move || { let _ = child.wait(); });
        }
    }
}

fn drain<T: Read + AsRawFd>(source: &mut Option<T>, output: &mut Vec<u8>, limit: usize) -> io::Result<bool> {
    let Some(pipe) = source else { return Ok(false); };
    let mut buffer = [0u8; 8192];
    for _ in 0..32 {
        match pipe.read(&mut buffer) {
            Ok(0) => { *source = None; break; }
            Ok(size) => {
                let retained = size.min(limit.saturating_sub(output.len()));
                output.extend_from_slice(&buffer[..retained]);
                if retained < size {
                    return Ok(true);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
            Err(error) => { *source = None; return Err(error); }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{Catalog, Parameters};

    fn spawn(mut command: Command, timeout: Duration) -> Query {
        let catalog = Catalog::load().unwrap();
        let review = catalog.review("nfc.status", &Parameters::new()).unwrap();
        unsafe { command.pre_exec(reset_child_context); }
        Query::spawn(command, Entry::new(&review), timeout).unwrap()
    }

    fn finish(mut query: Query) -> Entry {
        let started = Instant::now();
        while query.result().running && started.elapsed() < Duration::from_secs(4) {
            query.poll();
            if query.result().running {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(!query.result().running);
        query.into_result().unwrap()
    }

    #[test]
    fn query_preserves_both_streams_and_actual_exit() {
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", "printf output; printf diagnostic >&2; exit 23"]);
        let entry = finish(spawn(command, Duration::from_secs(2)));
        assert_eq!(entry.output, b"output");
        assert_eq!(entry.error, b"diagnostic");
        assert_eq!(entry.status, 23);
    }

    #[test]
    fn query_times_out_and_cancels_only_the_owned_child() {
        let mut command = Command::new("/usr/bin/sleep");
        command.arg("10");
        let timeout = finish(spawn(command, Duration::from_millis(25)));
        assert!(timeout.timed_out && !timeout.cancelled);
        assert_eq!(timeout.status, 124);

        let mut command = Command::new("/usr/bin/sleep");
        command.arg("10");
        let mut pending = spawn(command, Duration::from_secs(2));
        pending.cancel();
        let cancelled = finish(pending);
        assert!(cancelled.cancelled && !cancelled.timed_out);
        assert_eq!(cancelled.status, 130);
    }

    #[test]
    fn query_retains_the_prefix_when_output_exceeds_its_bound() {
        let mut command = Command::new("/usr/bin/head");
        command.args(["-c", "1058576", "/dev/zero"]);
        let entry = finish(spawn(command, Duration::from_secs(2)));
        assert!(entry.truncated);
        assert_eq!(entry.output.len(), STDOUT_LIMIT);
        assert_eq!(entry.status, 124);
    }
}
