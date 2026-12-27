// SPDX-License-Identifier: MIT
use super::read;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

fn number(s: &str, key: &str) -> Option<u64> {
    s.split_ascii_whitespace()
        .filter_map(|v| v.split_once('='))
        .find(|(k, _)| *k == key)?
        .1
        .parse()
        .ok()
}

pub(super) fn cooldown(stats: &str, now: u64) -> u64 {
    let Some(when) = number(stats, "last_boot_ns") else {
        return 0;
    };
    let streak = number(stats, "retry_streak").unwrap_or(0);
    if streak < 2 || when > now {
        return 0;
    }
    let seconds = 1_u64 << (streak - 2).min(6);
    seconds.saturating_sub((now - when) / 1_000_000_000)
}

pub(super) fn clock(id: libc::clockid_t) -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // BOOTTIME includes suspend. MONOTONIC excludes it.
    assert_eq!(unsafe { libc::clock_gettime(id, &mut t) }, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn entries(root: &str) -> impl Iterator<Item = std::path::PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}

pub(super) fn thermal_margin() -> Option<i64> {
    entries("/sys/class/thermal")
        .filter_map(|zone| {
            let temperature = read(zone.join("temp"))?.parse::<i64>().ok()?;
            fs::read_dir(&zone)
                .ok()?
                .flatten()
                .filter_map(|p| {
                    let name = p.file_name();
                    let trip = name.to_str()?.strip_suffix("_type")?;
                    if !trip.starts_with("trip_point_")
                        || !matches!(
                            read(p.path()).as_deref(),
                            Some("passive" | "hot" | "critical")
                        )
                    {
                        return None;
                    }
                    let limit = read(zone.join(format!("{trip}_temp")))?
                        .parse::<i64>()
                        .ok()?;
                    (limit > 0)
                        .then(|| limit.checked_sub(temperature))
                        .flatten()
                })
                .min()
        })
        .min()
}

fn field(text: &str, name: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (key, n) = line.split_once(' ')?;
        (key == name)
            .then(|| n.trim().parse::<u64>().ok())
            .flatten()
    })
}

type Counters = BTreeMap<String, u64>;
fn counters() -> Counters {
    let mut out = Counters::new();
    if let Some(s) = read("/sys/kernel/wakeup_reasons/sleep_stats") {
        for k in [
            "attempts",
            "aborts",
            "short_sleeps",
            "sleep_ns",
            "transition_ns",
            "idle_ns",
        ] {
            if let Some(n) = number(&s, k) {
                out.insert(k.into(), n);
            }
        }
    }
    if let Some(s) = read("/proc/vmstat") {
        for k in [
            "pswpin",
            "pswpout",
            "workingset_refault_file",
            "workingset_refault_anon",
            "pgmajfault",
        ] {
            if let Some(n) = field(&s, k) {
                out.insert(k.into(), n);
            }
        }
    }
    for kind in ["cpu", "io", "memory"] {
        if let Some(s) = read(format!("/proc/pressure/{kind}")) {
            for line in s.lines() {
                if let (Some("some" | "full"), Some(n)) =
                    (line.split_whitespace().next(), number(line, "total"))
                {
                    out.insert(
                        format!("{kind}_{}_us", line.split_whitespace().next().unwrap()),
                        n,
                    );
                }
            }
        }
    }
    for state in ["aosd", "cxsd", "adsp", "cdsp", "modem", "slpi"] {
        if let Some(s) = read(format!("/sys/kernel/debug/qcom_stats/{state}")) {
            for (k, key) in [("Count: ", "count"), ("Accumulated Duration: ", "ticks")] {
                if let Some(n) = s
                    .lines()
                    .find_map(|l| l.strip_prefix(k)?.trim().parse().ok())
                {
                    out.insert(format!("{state}_{key}"), n);
                }
            }
        }
    }
    for wake in entries("/sys/class/wakeup") {
        if let (Some(name), Some(n), Some(id)) = (
            read(wake.join("name")),
            read(wake.join("wakeup_count")).and_then(|s| s.parse().ok()),
            wake.file_name(),
        ) {
            out.insert(format!("wake/{}/{name}", id.to_string_lossy()), n);
        }
    }
    out
}

fn delta(before: &Counters, after: &Counters) -> Counters {
    after
        .iter()
        .filter_map(|(k, n)| {
            let value = n.checked_sub(*before.get(k)?)?;
            if value == 0 && k.starts_with("wake/") {
                return None;
            }
            Some((k.clone(), value))
        })
        .collect()
}

// Uke exports the gauge and USB input as separate battmgr supplies.
// A generic "battery" entry may be missing or describe another device.
fn gauge(root: &Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let battery = root.join("class/power_supply/qcom-battmgr-bat");
    let provider = crate::battery_provider::verified_provider(&battery, root)?;
    if !provider.starts_with(root)
        || read(battery.join("type"))? != "Battery"
        || read(battery.join("present"))? != "1"
    {
        return None;
    }
    Some((battery, provider))
}

fn charge_counter(root: &Path) -> Option<i64> {
    let (battery, _) = gauge(root)?;
    read(battery.join("charge_counter"))?.parse().ok()
}

pub(super) fn external_power(root: &Path) -> bool {
    let Some((battery, provider)) = gauge(root) else {
        return false;
    };
    let usb = root.join("class/power_supply/qcom-battmgr-usb");
    crate::battery_provider::verified_provider(&usb, root).as_ref() == Some(&provider)
        && read(battery.join("health")).as_deref() == Some("Good")
        && matches!(read(battery.join("status")).as_deref(), Some("Charging" | "Full"))
        && read(usb.join("online")).as_deref() == Some("1")
}

fn battery() -> Option<i64> {
    charge_counter(Path::new("/sys"))
}

#[cfg(test)]
mod supply_tests;

pub(super) fn status() -> Value {
    let sleep = read("/sys/kernel/wakeup_reasons/sleep_stats");
    let paths = [
        "kernel/mm/lru_gen/enabled",
        "kernel/mm/transparent_hugepage/enabled",
        "block/zram0/mm_stat",
        "block/zram0/bd_stat",
        "block/zram0/recomp_algorithm",
        "power/mem_sleep",
        "power/suspend_stats/last_failed_dev",
        "power/suspend_stats/last_failed_step",
        "module/ath11k/parameters/uke_mon_backoff",
        "firmware/acpi/platform_profile",
    ];
    let state: BTreeMap<_, _> = paths.map(|p| (p, read(Path::new("/sys").join(p)))).into();
    json!({"inhibitors":super::cache::inhibitors(),"sleep":sleep,"last_wake":read("/sys/kernel/wakeup_reasons/last_resume_reason"),
        "maintenance_backoff_s": cooldown(sleep.as_deref().unwrap_or(""),clock(libc::CLOCK_BOOTTIME)),
        "thermal_trip_margin_mC":thermal_margin(),"charge_counter_raw_uAh":battery(),
        "pelt_multiplier":read("/proc/sys/kernel/sched_pelt_multiplier"),"sys":state,
        "counters":counters()})
}

pub(super) fn measure(seconds: u64) -> Result<Value, String> {
    let begin = counters();
    let charge = battery();
    let start = clock(libc::CLOCK_BOOTTIME);
    let awake = clock(libc::CLOCK_MONOTONIC);
    let mut left = libc::timespec {
        tv_sec: seconds as _,
        tv_nsec: 0,
    };
    loop {
        let req = left;
        // A normal BOOTTIME timer expires on natural resume. Never arm an alarm.
        let rc = unsafe { libc::clock_nanosleep(libc::CLOCK_BOOTTIME, 0, &req, &mut left) };
        if rc == 0 {
            break;
        }
        if rc != libc::EINTR {
            return Err(std::io::Error::from_raw_os_error(rc).to_string());
        }
    }
    let active = clock(libc::CLOCK_MONOTONIC) - awake;
    let elapsed = clock(libc::CLOCK_BOOTTIME) - start;
    let changes = delta(&begin, &counters());
    // A suspend-to-idle wait can include running monotonic time on some SoCs.
    // Use the larger observation, without adding overlapping time twice.
    let stopped = elapsed.saturating_sub(active);
    let suspended = changes
        .get("sleep_ns")
        .copied()
        .unwrap_or(0)
        .max(stopped)
        .min(elapsed);
    Ok(
        json!({"elapsed_ns":elapsed,"awake_ns":elapsed-suspended,"stopped_clock_ns":stopped,"suspended_ns":suspended,
        "suspend_percent":100.0*suspended as f64/elapsed.max(1) as f64,
        "charge_counter_delta_raw_uAh":battery().zip(charge).and_then(|(a,b)|a.checked_sub(b)),
        "delta":changes, "end":status()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_retry_only_after_short_or_aborted_streak() {
        let stats = "retry_streak=99 last_boot_ns=2";
        assert_eq!(cooldown(stats, 2), 64);
        assert_eq!(cooldown(stats, 64_000_000_002), 0);
        assert_eq!(cooldown(stats, 1), 0);
        assert_eq!(cooldown("last_boot_ns=2 retry_streak=1", 2), 0);
        assert_eq!(cooldown("last_boot_ns=2 retry_streak=2", 2), 1);
        assert_eq!(cooldown("", 2), 0);
    }
    #[test]
    fn missing_or_reset_counters_are_not_zero_deltas() {
        let before = Counters::from([("a".into(), 9), ("b".into(), 3)]);
        let after = Counters::from([("a".into(), 1), ("b".into(), 3), ("c".into(), 1)]);
        assert_eq!(delta(&before, &after), Counters::from([("b".into(), 0)]));
    }
}
