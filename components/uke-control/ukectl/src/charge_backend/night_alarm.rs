// SPDX-License-Identifier: MIT

use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::process::bounded_report;

use super::platform;
use super::session::IoResult;

const MIN_LEAD_SEC: u64 = 60;
const MAX_HOLD_SEC: u64 = 10 * 60 * 60;
const SYSTEMD: &str = "org.freedesktop.systemd1";
const TIMER_INTERFACE: &str = "org.freedesktop.systemd1.Timer";
const HELPER: &str = "/usr/libexec/uke-charge-control";

pub(super) fn unix_seconds() -> IoResult<u64> {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs())
        .map_err(|_| "night_alarm_realtime_unavailable".into())
}

pub(super) fn lead_time(deadline: u64, now: u64) -> IoResult<u64> {
    let remaining = deadline.saturating_sub(now);
    if !(MIN_LEAD_SEC..=MAX_HOLD_SEC).contains(&remaining) {
        return Err("night_alarm_deadline_out_of_range".into());
    }
    Ok(remaining)
}

fn unit_name(deadline: u64) -> String {
    format!("uke-charge-night-{deadline}")
}

fn alarm_command(deadline: u64, remaining: u64) -> Command {
    let mut run = Command::new("/usr/bin/systemd-run");
    run.args([
        "--system", "--quiet", "--expand-environment=no",
        "--service-type=oneshot",
        "--property=TimeoutStartSec=35s",
        "--property=NoNewPrivileges=yes",
        "--property=CapabilityBoundingSet=CAP_SYS_ADMIN",
        "--timer-property=WakeSystem=yes",
        "--timer-property=AccuracySec=1s",
        "--timer-property=RemainAfterElapse=no",
    ]);
    run.arg(format!("--unit={}", unit_name(deadline)));
    run.arg(format!("--on-calendar=@{deadline}"));
    // The boot-time alarm also bounds the hold if the realtime clock is set back.
    run.arg(format!("--on-active={remaining}s"));
    run.args([HELPER, "night-release", &deadline.to_string()]);
    run
}

fn timer_status(deadline: u64, remaining: u64, before: u64) -> IoResult<()> {
    let unit_path = format!("/org/freedesktop/systemd1/unit/uke_2dcharge_2dnight_2d{deadline}_2etimer");
    let mut inspect = Command::new("/usr/bin/busctl");
    inspect.args(["--system", "get-property", SYSTEMD, &unit_path, TIMER_INTERFACE,
        "WakeSystem", "NextElapseUSecRealtime", "TimersMonotonic", "Unit"]);
    let report = bounded_report(&mut inspect, Duration::from_secs(3), 1024);
    let after = platform::now()? / 1000;
    if report.status != 0 {
        return Err("night_alarm_readback_failed".into());
    }
    let text = std::str::from_utf8(&report.output).map_err(|_| "night_alarm_readback_failed")?;
    if !timer_matches(text, deadline, remaining, before, after) {
        return Err("night_alarm_readback_failed".into());
    }

    let mut state = Command::new("/usr/bin/busctl");
    state.args(["--system", "get-property", SYSTEMD, &unit_path, "org.freedesktop.systemd1.Unit",
        "ActiveState", "SubState"]);
    let state = bounded_report(&mut state, Duration::from_secs(3), 1024);
    if state.status != 0 || state.output != b"s \"active\"\ns \"waiting\"\n" {
        return Err("night_alarm_inactive".into());
    }
    Ok(())
}

fn timer_matches(text: &str, deadline: u64, remaining: u64, before: u64, after: u64) -> bool {
    let Some(realtime_us) = deadline.checked_mul(1_000_000) else { return false; };
    let Some(interval_us) = remaining.checked_mul(1_000_000) else { return false; };
    let mut fields = text.lines();
    if fields.next() != Some("b true") || fields.next() != Some(format!("t {realtime_us}").as_str()) {
        return false;
    }
    let expected = format!("a(stt) 1 \"OnActiveUSec\" {interval_us} ");
    let alarm = fields.next().and_then(|line| line.strip_prefix(&expected))
        .and_then(|value| value.parse::<u64>().ok());
    // With WakeSystem= the raw timer tuple is in CLOCK_BOOTTIME. The single
    // trigger must originate inside the measured systemd arm/read window.
    if !alarm.is_some_and(|usec| {
        (before.saturating_add(interval_us)..=after.saturating_add(interval_us)).contains(&usec)
    }) {
        return false;
    }
    let service = format!("s \"{}.service\"", unit_name(deadline));
    fields.next() == Some(service.as_str()) && fields.next().is_none()
}

pub(super) fn arm(deadline: u64, remaining: u64) -> IoResult<()> {
    let before = platform::now()? / 1000;
    let report = bounded_report(&mut alarm_command(deadline, remaining), Duration::from_secs(6), 4096);
    if report.status != 0 {
        return Err("night_alarm_start_failed".into());
    }
    if let Err(reason) = timer_status(deadline, remaining, before) {
        let _ = disarm(deadline);
        return Err(reason);
    }
    Ok(())
}

// Stop only an alarm this process successfully created or inherited from its owner record.
pub(super) fn disarm(deadline: u64) -> bool {
    let mut stop = Command::new("/usr/bin/systemctl");
    stop.args(["--system", "stop", &format!("{}.timer", unit_name(deadline))]);
    bounded_report(&mut stop, Duration::from_secs(3), 1024).status == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_names_and_helper_arguments_are_bound_to_the_deadline() {
        let run = alarm_command(1_800_000_000, 3_600);
        let args: Vec<&str> = run.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert!(args.contains(&"--timer-property=WakeSystem=yes"));
        assert!(args.contains(&"--unit=uke-charge-night-1800000000"));
        assert!(args.contains(&"--on-active=3600s"));
        assert!(args.contains(&"--on-calendar=@1800000000"));
        assert!(args.ends_with(&[HELPER, "night-release", "1800000000"]));
    }

    #[test]
    fn readback_must_bind_both_deadlines_wake_and_the_exact_service() {
        let valid = concat!("b true\nt 1800000000000000\n",
            "a(stt) 1 \"OnActiveUSec\" 3600000000 4600001234\n",
            "s \"uke-charge-night-1800000000.service\"\n");
        let matches = |report: &str| timer_matches(report, 1_800_000_000, 3_600, 1_000_000_000, 1_000_010_000);
        assert!(matches(valid));
        assert!(!matches(&valid.replace("true", "false")));
        assert!(!matches(&valid.replace("4600001234", "4600011234")));
        assert!(!matches(&valid.replace("OnActiveUSec", "OnBootUSec")));
        assert!(!matches(&valid.replace("1800000000.service", "2.service")));
    }

    #[test]
    fn reject_elapsed_near_or_overlong_window() {
        assert!(lead_time(99, 100).is_err());
        assert!(lead_time(159, 100).is_err());
        assert_eq!(lead_time(160, 100).unwrap(), 60);
        assert_eq!(lead_time(36_100, 100).unwrap(), 36_000);
        assert!(lead_time(36_101, 100).is_err());
    }
}
