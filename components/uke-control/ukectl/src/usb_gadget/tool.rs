// SPDX-License-Identifier: MIT

use std::ffi::OsStr;
use std::process::{Command, ExitStatus};
use std::time::Duration;

use crate::process;

pub(super) fn command(name: &str) -> Command {
    let mut command = Command::new(name);
    command.env_clear().env("PATH", "/usr/sbin:/usr/bin").env("LC_ALL", "C");
    command
}

pub(super) fn output(
    name: &str,
    args: impl IntoIterator<Item = impl AsRef<OsStr>>,
    seconds: u64,
    limit: usize,
) -> Result<String, String> {
    let mut command = command(name);
    command.args(args);
    let (status, stdout) = process::capture_stdout(&mut command, Duration::from_secs(seconds), limit)
        .map_err(|error| format!("{name}: {error}"))?;
    if !status.success() {
        return Err(format!("{name}: {status}"));
    }
    String::from_utf8(stdout).map_err(|_| format!("{name}: invalid output"))
}

pub(super) fn run(name: &str, args: &[&str], seconds: u64) -> Result<(), String> {
    output(name, args, seconds, 65_536).map(|_| ())
}

pub(super) fn status(name: &str, args: &[&str], seconds: u64) -> Result<(ExitStatus, Vec<u8>), String> {
    let mut command = command(name);
    command.args(args);
    process::capture(&mut command, Duration::from_secs(seconds), 4096).map_err(|error| format!("{name}: {error}"))
}

pub(super) fn boot_status(args: &[&str]) -> bool {
    run("/usr/bin/uke-boot-status", args, 17).is_ok()
}
