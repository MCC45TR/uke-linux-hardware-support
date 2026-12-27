// SPDX-License-Identifier: MIT
//! Bound the small replies used for status labels. An authorized action can
//! be waiting for the user or applying changes, so only reads get a deadline.
use std::{
    io::{self, Read},
    process::{Command, Stdio},
    time::Duration,
};

const MAX_REPLY: usize = 4096;

pub(super) fn status(program: &str, args: &[&str]) -> Option<String> {
    read_status(Command::new(program).args(args), Duration::from_secs(5))
}

fn read_status(command: &mut Command, timeout: Duration) -> Option<String> {
    let (status, bytes) = ukectl::capture_stdout_quiet(command, timeout, MAX_REPLY).ok()?;
    if !status.success() {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(super) fn action(command: &mut Command) -> bool {
    let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let valid = child.stdout.take().is_some_and(|mut pipe| {
        let mut reply = Vec::new();
        let Ok(size) = pipe
            .by_ref()
            .take(MAX_REPLY as u64 + 1)
            .read_to_end(&mut reply)
        else {
            return false;
        };
        if size > MAX_REPLY {
            // Drain without retaining extra bytes. A closed pipe must not
            // interrupt a transaction in progress.
            let _ = io::copy(&mut pipe, &mut io::sink());
            return false;
        }
        std::str::from_utf8(&reply).is_ok()
    });
    child.wait().is_ok_and(|status| status.success()) && valid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(body: &str) -> Command {
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", body]);
        command
    }

    #[test]
    fn exact_limit_and_diagnostics_preserve_status() {
        let body = "head -c 1048576 /dev/zero >&2; head -c 4096 /dev/zero";
        let data = read_status(&mut script(body), Duration::from_secs(5)).unwrap();
        assert_eq!(data.len(), MAX_REPLY);
        assert!(action(&mut script(body)));
    }

    #[test]
    fn reject_invalid_utf8_failure_and_excess_output() {
        for body in [
            "printf '\\377'",
            "printf ok; exit 2",
            "head -c 4097 /dev/zero",
        ] {
            assert!(read_status(&mut script(body), Duration::from_secs(5)).is_none());
            assert!(!action(&mut script(body)));
        }
    }

    #[test]
    fn status_deadline_also_covers_inherited_pipe() {
        let started = std::time::Instant::now();
        let mut cmd = script("sleep 8 & printf partial");
        assert!(read_status(&mut cmd, Duration::from_millis(120)).is_none());
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn excess_output_does_not_interrupt_action() {
        let dir = std::env::temp_dir().join(format!("uke-gtk-action-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let mut cmd = script("set -e; head -c 1048576 /dev/zero; printf completed > result");
        let accepted = action(cmd.current_dir(&dir));
        let result = std::fs::read_to_string(dir.join("result"));
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!accepted);
        assert_eq!(result.unwrap(), "completed");
    }
}
