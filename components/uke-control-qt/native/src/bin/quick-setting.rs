// SPDX-License-Identifier: MIT
//! Only authenticated, explicit changes. Never persist a boot VRR request.
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::process::{Command, ExitCode};

const FLOOR: &str = "/sys/class/misc/uke-keyboard-panel/vrr_floor";
const SCHEDULE: &str = "/var/lib/uke-control/charge-night.json";

fn floor(text: &str) -> Option<(u32, u32)> {
    let (current, max) = text.trim().split_once(' ')?;
    let current = current.parse::<u32>().ok()?;
    let max = max.parse::<u32>().ok()?;
    (max < 144 && (30..=max).contains(&current)).then_some((current, max))
}

fn read_floor() -> Option<(u32, u32)> {
    let mut text = String::new();
    File::open(FLOOR).ok()?.take(32).read_to_string(&mut text).ok()?;
    floor(&text)
}

fn set_floor(hz: u32) -> bool {
    let Some((old, max)) = read_floor() else { return false };
    if !(30..=max).contains(&hz) { return false; }
    let Ok(mut node) = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(FLOOR)
        else { return false };
    // The driver compares the old floor and validates the live timing under KMS locks.
    let request = format!("{old} {hz}\n");
    node.write(request.as_bytes()).ok() == Some(request.len()) && read_floor() == Some((hz, max))
}

fn saved_wake() -> io::Result<Option<String>> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(SCHEDULE) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != 0 || meta.nlink() != 1 || meta.mode() & 0o7777 != 0o600 || meta.len() > 1024 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let settings: Value = serde_json::from_reader(file.take(1025))
        .map_err(|_| io::ErrorKind::InvalidData)?;
    match &settings["wake"] {
        Value::Null if settings.is_object() => Ok(None),
        Value::String(wake) if wake.len() == 5 && wake.as_bytes()[2] == b':' &&
            wake.bytes().enumerate().all(|(i,b)| i == 2 || b.is_ascii_digit()) => Ok(Some(wake.clone())),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn night(enabled: bool) -> bool {
    let mut command = Command::new("/usr/bin/uke-control");
    command.env_clear().env("PATH", "/usr/sbin:/usr/bin")
        .args(["--json", "charge", "night-schedule", if enabled { "on" } else { "off" }]);
    // Omitting an existing wake time would silently switch the user to learning mode.
    if enabled {
        let Ok(wake) = saved_wake() else { return false };
        if let Some(time) = wake { command.arg(time); }
    }
    let Ok(output) = command.output() else { return false };
    let Ok(reply) = serde_json::from_slice::<Value>(&output.stdout) else { return false };
    output.status.success() && reply["kind"] == "uke_charge_night_schedule" &&
        reply["request_converged"] == true && reply["enabled"] == enabled && reply["active"] == enabled
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [kind, value] = args.as_slice() else { return ExitCode::from(64) };
    if unsafe { libc::geteuid() } != 0 { return ExitCode::from(77); }
    let success = match (kind.to_str(), value.to_str()) {
        (Some("vrr"), Some(hz)) => hz.parse().is_ok_and(set_floor),
        (Some("night"), Some("on")) => night(true),
        (Some("night"), Some("off")) => night(false),
        _ => return ExitCode::from(64),
    };
    if success { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_inactive_or_unbounded_modes() {
        assert_eq!(floor("30 143\n"), Some((30,143)));
        for status in ["", "0 143", "30 0", "60 59", "30 144", "30 90 120"] {
            assert_eq!(floor(status), None);
        }
    }
}
