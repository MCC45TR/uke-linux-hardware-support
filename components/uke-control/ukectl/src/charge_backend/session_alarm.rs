// SPDX-License-Identifier: MIT
// Run only in the caller's own session. Never return alarm titles or app data.
use std::{fs, io::{Read, Write}, os::unix::fs::OpenOptionsExt, path::PathBuf, process::Command, time::Duration};
use gstreamer::glib::{DateTime, Variant, VariantDict, VariantTy};
use serde_json::{json, Value};
use crate::{actions::wake_minutes, process};
use super::night_desktop_alarm::future_reply;

fn runtime() -> Result<PathBuf, String> {
    let uid = unsafe { libc::geteuid() };
    if uid == 0 { return Err("Run this command in your desktop session".into()); }
    Ok(PathBuf::from(format!("/run/user/{uid}/uke-next-alarm")))
}

fn local_target(now: &DateTime, value: &str) -> Option<u64> {
    let minutes = wake_minutes(value)?;
    for day in 0..=1 {
        let date = now.add_days(day).ok()?;
        let target = DateTime::from_local(date.year(), date.month(), date.day_of_month(),
            i32::from(minutes / 60), i32::from(minutes % 60), 0.).ok()?;
        if target.to_unix() > now.to_unix() {
            return (target.format("%H:%M").ok()?.as_str() == value).then_some(target.to_unix() as u64);
        }
    }
    None
}

fn register(path: &std::path::Path, value: &str, now: &DateTime) -> Result<(), String> {
    if value == "clear" {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        };
    }
    let unix = local_target(now, value).ok_or("Use HH:MM or clear")?;
    let tmp = path.with_extension(std::process::id().to_string());
    let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)
        .map_err(|e| e.to_string())?;
    writeln!(f, "{unix}").and_then(|_| fs::rename(&tmp, path)).map_err(|e| {
        let _ = fs::remove_file(tmp);
        e.to_string()
    })
}

fn gnome_alarms(input: &str, now: u64) -> Option<u64> {
    let alarms = Variant::parse(Some(VariantTy::new("aa{sv}").ok()?), input).ok()?;
    alarms.iter().filter_map(|entry| {
        let dict = VariantDict::new(Some(&entry));
        let iso = dict.lookup::<String>("ring_time").ok()??;
        let ring = DateTime::from_iso8601(&iso, None).ok()?.to_unix();
        u64::try_from(ring).ok().filter(|t| *t > now)
    }).min()
}

fn query(cmd: &mut Command, limit: usize) -> Option<Vec<u8>> {
    let (status, data) = process::capture_stdout_quiet(cmd, Duration::from_millis(450), limit).ok()?;
    status.success().then_some(data)
}

pub fn report(update: Option<&str>) -> Result<Value, String> {
    let path = runtime()?;
    let clock = DateTime::now_local().map_err(|e| e.to_string())?;
    if let Some(value) = update { register(&path, value, &clock)?; }
    let now = clock.to_unix() as u64;
    let saved = || -> Option<u64> {
        let f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path).ok()?;
        if !f.metadata().ok()?.is_file() { return None; }
        let mut value = String::new();
        f.take(32).read_to_string(&mut value).ok()?;
        value.trim().parse().ok()
    };
    let kde = query(Command::new("/usr/bin/busctl").args(["--user", "--no-pager", "--auto-start=no",
        "--timeout=250ms", "call", "org.kde.kclockd", "/Alarms", "org.kde.kclock.AlarmModel", "getNextAlarm"]), 64)
        .and_then(|bytes| future_reply(&bytes, now));
    let gnome = query(Command::new("/usr/bin/gsettings").args(["get", "org.gnome.clocks", "alarms"]), 65536)
        .and_then(|bytes| gnome_alarms(std::str::from_utf8(&bytes).ok()?, now));
    let next = [(saved(), "ukectl"), (kde, "kclock"), (gnome, "gnome-clocks")]
        .into_iter().filter_map(|(t, source)| Some((t?, source)))
        .filter(|(t, _)| *t > now && *t - now <= 86400).min();
    let time = next.and_then(|(t, _)| DateTime::from_unix_local(t as i64).ok()?.format("%H:%M").ok())
        .map(|s| s.to_string());
    Ok(json!({"unix":next.map(|n| n.0), "source":next.map(|n| n.1), "time":time}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_only_future_ring_times() {
        let data = "[{'hour': <5>}, {'ring_time': <'1970-01-01T03:30:00+03:00'>}, {'ring_time': <'1970-01-01T01:00:00Z'>}]";
        assert_eq!(gnome_alarms(data, 0), Some(1800));
        assert_eq!(gnome_alarms(data, 1800), Some(3600));
        assert_eq!(gnome_alarms(data, 3600), None);
        assert_eq!(gnome_alarms("bad", 0), None);
    }
    #[test]
    fn midnight_rollover_and_strict_time() {
        let now = DateTime::from_local(2026, 12, 17, 23, 59, 0.).unwrap();
        assert_eq!(local_target(&now, "00:01"), Some(now.to_unix() as u64 + 120));
        assert_eq!(local_target(&now, "24:00"), None);
    }
}
