// SPDX-License-Identifier: MIT

use std::process::Command;
use std::time::Duration;

use crate::{login, process};

const NEXT_ALARM_HORIZON: u64 = 12 * 60 * 60;

fn session_command(uid: libc::uid_t) -> Command {
    let mut command = Command::new("/usr/bin/systemd-run");
    // The transient process uses the existing session bus as its owner. No
    // PAM login, desktop activation or access across user homes is needed.
    command.args(["--quiet", "--pipe", "--wait", "--collect", "--service-type=exec"])
        .arg(format!("--uid={uid}"))
        .args(["--property=NoNewPrivileges=yes", "--property=RuntimeMaxSec=2s"])
        .arg(format!("--setenv=XDG_RUNTIME_DIR=/run/user/{uid}"))
        .arg(format!("--setenv=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus"))
        .args(["--", "/usr/bin/ukectl", "--json", "charge", "next-alarm"]);
    command
}

pub(super) fn future_reply(bytes: &[u8], now: u64) -> Option<u64> {
    let mut fields = std::str::from_utf8(bytes).ok()?.split_ascii_whitespace();
    if fields.next()? != "t" { return None; }
    let text = fields.next()?;
    if fields.next().is_some() || !text.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
    let alarm: u64 = text.parse().ok()?;
    let delay = alarm.checked_sub(now)?;
    (alarm != 0 && (1..=86400).contains(&delay)).then_some(alarm)
}

pub(super) fn next(now: u64) -> Option<u64> {
    let session = login::active_graphical_seat_user()?;
    let (status, output) = process::capture_stdout_quiet(
        &mut session_command(session.1), Duration::from_secs(3), 512).ok()?;
    if !status.success() || login::active_graphical_seat_user().as_ref() != Some(&session) {
        return None;
    }
    let data: serde_json::Value = serde_json::from_slice(&output).ok()?;
    let alarm = data["unix"].as_u64()?;
    (1..=NEXT_ALARM_HORIZON).contains(&alarm.checked_sub(now)?).then_some(alarm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accepts_one_typed_future_alarm_within_a_day() {
        let now = 1000;
        assert_eq!(future_reply(b"t 1001\n", now), Some(1001));
        assert_eq!(future_reply(b"t 44200\n", now), Some(44200));
        for input in ["t 0\n", "t 999\n", "t 1000\n", "t 87401\n", "u 1001\n",
            "t +1001\n", "t 1001 1002\n", "t 18446744073709551616\n"]
        {
            assert_eq!(future_reply(input.as_bytes(), now), None);
        }
    }

    #[test]
    fn queries_only_the_active_user_session() {
        let command = session_command(1001);
        assert_eq!(command.get_program(), "/usr/bin/systemd-run");
        let args: Vec<_> = command.get_args().collect();
        assert!(args.contains(&std::ffi::OsStr::new("--uid=1001")));
        assert!(args.contains(&std::ffi::OsStr::new("--setenv=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1001/bus")));
        assert!(!args.iter().any(|value| value.to_string_lossy().contains("PAM")));
        assert_eq!(args[args.len() - 5..], ["--", "/usr/bin/ukectl", "--json", "charge", "next-alarm"]);
    }
}
