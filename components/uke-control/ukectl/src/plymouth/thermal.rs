// SPDX-License-Identifier: MIT
//! Read-only thermal shutdown attribution. No temperature polling, thresholds,
//! recovery decisions or changes to the kernel's emergency power-off path.
use crate::process::capture_stdout_quiet;
use std::process::Command;
use std::time::Duration;

const THERMAL: &str = "reboot: HARDWARE PROTECTION shutdown (Temperature too high)";
const MAX_AGE_US: u64 = 30_000_000;

fn confirmed(records: &[u8], boot: &str, now_us: u64) -> bool {
    let mut found = false;
    for line in records.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
        let Ok(row) = crate::state::strict_json(line, 4) else {
            return false;
        };
        // The kernel prints the protection action before its one-shot guard.
        // Never override a different protection decision in the same boot.
        if row["_BOOT_ID"] != boot
            || row["_TRANSPORT"] != "kernel"
            || row["SYSLOG_FACILITY"] != "0"
            || row["PRIORITY"] != "0"
            || row["MESSAGE"] != THERMAL
        {
            return false;
        }
        let Some(timestamp) = row["_SOURCE_MONOTONIC_TIMESTAMP"]
            .as_str()
            .and_then(|stamp| stamp.parse::<u64>().ok())
        else {
            return false;
        };
        if !now_us.checked_sub(timestamp).is_some_and(|age| age <= MAX_AGE_US) {
            return false;
        }
        found = true;
    }
    found
}

pub(super) fn shutdown() -> bool {
    let Ok(boot) = std::fs::read_to_string("/proc/sys/kernel/random/boot_id") else {
        return false;
    };
    let boot = boot.trim();
    if !crate::boot_notice::valid_boot_id(boot) {
        return false;
    }
    // Only the power-off unit invokes this bounded local query. No additional
    // wait for journald, no retry and no persistent marker across boots.
    let Ok((status, data)) = capture_stdout_quiet(
        Command::new("/usr/bin/journalctl").args([
            "--quiet",
            "--no-pager",
            "--boot=0",
            "--dmesg",
            "--output=json",
            "--output-fields=MESSAGE,_TRANSPORT,_SOURCE_MONOTONIC_TIMESTAMP,SYSLOG_FACILITY,PRIORITY",
            "--grep=^reboot: HARDWARE PROTECTION ",
            "SYSLOG_FACILITY=0",
            "PRIORITY=0",
        ]),
        Duration::from_millis(100),
        16384,
    ) else {
        return false;
    };
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if !status.success() || unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0 {
        return false;
    }
    let now_us = now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000;
    confirmed(&data, &boot.replace('-', ""), now_us)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fresh_current_kernel_shutdown_decisions_are_thermal() {
        let message = serde_json::json!({
            "_BOOT_ID": "1234", "_TRANSPORT": "kernel", "SYSLOG_FACILITY": "0",
            "PRIORITY": "0", "MESSAGE": THERMAL, "_SOURCE_MONOTONIC_TIMESTAMP": "50"
        });
        let wire = message.to_string();
        assert!(confirmed(wire.as_bytes(), "1234", 60));
        assert!(!confirmed(wire.as_bytes(), "1234", 49));
        assert!(!confirmed(wire.as_bytes(), "1234", MAX_AGE_US + 51));
        assert!(!confirmed(wire.as_bytes(), "5678", 60));
        assert!(!confirmed(b"", "1234", 60));
        for (key, value) in [
            ("MESSAGE", "thermal: critical temperature reached"),
            (
                "MESSAGE",
                "reboot: HARDWARE PROTECTION reboot (Temperature too high)",
            ),
            (
                "MESSAGE",
                "reboot: HARDWARE PROTECTION shutdown (Regulator failure)",
            ),
            ("_TRANSPORT", "journal"),
            ("SYSLOG_FACILITY", "1"),
            ("PRIORITY", "3"),
            ("_SOURCE_MONOTONIC_TIMESTAMP", "invalid"),
        ] {
            let mut other = message.clone();
            other[key] = value.into();
            assert!(!confirmed(other.to_string().as_bytes(), "1234", 60));
            assert!(!confirmed(format!("{other}\n{wire}\n").as_bytes(), "1234", 60));
        }
    }
}
