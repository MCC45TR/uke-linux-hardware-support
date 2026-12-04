// SPDX-License-Identifier: MIT

use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{File, OpenOptions, Permissions};
use std::io::{Read, Write};
use std::mem::MaybeUninit;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const MAX_FILE: usize = 8 * 1024 * 1024;
pub const DOMAINS: &[&str] = &[
    "battery", "charge", "display", "usb", "desktop", "hardware", "sensors", "audio", "camera", "nfc",
    "sleep", "storage", "updates", "recovery", "workload",
];
const AVAILABILITY: &[&str] = &["available", "unsupported", "not_qualified", "unknown", "denied", "stale", "error"];

#[derive(Clone, Copy)]
struct StrictValue {
    depth: usize,
    limit: usize,
}

impl StrictValue {
    fn child(self) -> Self {
        Self { depth: self.depth + 1, ..self }
    }
}

impl<'de> DeserializeSeed<'de> for StrictValue {
    type Value = Value;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        if self.depth >= self.limit { return Err(de::Error::custom("JSON depth limit exceeded")); }
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for StrictValue {
    type Value = Value;

    fn expecting(&self, writer: &mut fmt::Formatter<'_>) -> fmt::Result {
        writer.write_str("a JSON value without duplicate object fields")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> { Ok(Value::Null) }
    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> { Ok(value.into()) }
    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> { Ok(value.into()) }
    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        serde_json::Number::from_f64(value).map(Value::Number)
            .ok_or_else(|| E::custom("non-finite number"))
    }
    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> { Ok(value.into()) }
    fn visit_string<E: de::Error>(self, value: String) -> Result<Value, E> { Ok(value.into()) }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Value, A::Error> {
        let mut result = Vec::new();
        while let Some(item) = sequence.next_element_seed(self.child())? { result.push(item); }
        Ok(Value::Array(result))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut result = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if result.contains_key(&key) { return Err(de::Error::custom("duplicate JSON field")); }
            result.insert(key, map.next_value_seed(self.child())?);
        }
        Ok(Value::Object(result))
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() > MAX_FILE { return Err("Snapshot exceeds 8 MiB".into()); }
    parse_strict(bytes, 65).map_err(|_| "Invalid snapshot JSON".into())
}

pub(crate) fn parse_strict(bytes: &[u8], limit: usize) -> Result<Value, serde_json::Error> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let value = StrictValue { depth: 0, limit }.deserialize(&mut decoder)?;
    decoder.end()?;
    Ok(value)
}

pub(crate) fn read_bounded(file: File, limit: usize, prefix: bool) -> Result<Vec<u8>, String> {
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("A regular readable file is required".into());
    }
    let mut bytes = Vec::new();
    let read_limit = if prefix { limit } else { limit + 1 };
    file.take(read_limit as u64).read_to_end(&mut bytes).map_err(|_| "Cannot read snapshot")?;
    if !prefix && bytes.len() > limit { return Err("Snapshot file exceeds its limit".into()); }
    Ok(bytes)
}

fn load(path: &Path) -> Result<Value, String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(|_| "A regular readable file is required")?;
    parse(&read_bounded(file, MAX_FILE, false)?)
}

fn save(path: &Path, value: &Value) -> Result<(), String> {
    let bytes = format!("{value}\n");
    if bytes.len() > MAX_FILE { return Err("Output exceeds 8 MiB".into()); }
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(path)
        .map_err(|_| "Cannot create private output; existing files are preserved")?;
    file.set_permissions(Permissions::from_mode(0o600)).map_err(|_| "Cannot protect output")?;
    file.write_all(bytes.as_bytes()).map_err(|_| "Output write failed")?;
    file.sync_all().map_err(|_| "Output synchronization failed".into())
}

fn components(value: &Value) -> Result<&[Value], String> {
    let entries = value["components"].as_array()
        .filter(|entries| value["schema"] == "org.uke.control.overview.v1" && entries.len() <= DOMAINS.len())
        .ok_or("Expected a versioned Uke overview snapshot")?;
    let mut seen = BTreeSet::new();
    for entry in entries {
        let name = entry["component"].as_str().ok_or("Unknown or duplicate snapshot component")?;
        if !DOMAINS.contains(&name) || !seen.insert(name) {
            return Err("Unknown or duplicate snapshot component".into());
        }
        if !entry["availability"].as_str().is_some_and(|status| AVAILABILITY.contains(&status)) {
            return Err("Snapshot availability is invalid".into());
        }
    }
    Ok(entries)
}

pub fn fixture(path: &Path) -> Result<Value, String> {
    let mut value = load(path)?;
    components(&value)?;
    value["simulation"] = json!(true);
    value["physical_acceptance"] = Value::Null;
    Ok(value)
}

fn receipt(mut command: Command) -> Value {
    let result = crate::process::capture(&mut command, Duration::from_secs(5), 262_144);
    match result {
        Ok((status, bytes)) => json!({"exit_status": status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default()),
            "timed_out": false, "truncated": false, "output": String::from_utf8_lossy(&bytes)}),
        Err(error) => {
            let timed_out = error.kind() == std::io::ErrorKind::TimedOut;
            let truncated = error.kind() == std::io::ErrorKind::InvalidData;
            let exit = if timed_out || truncated { 124 } else if error.kind() == std::io::ErrorKind::NotFound { 127 } else { 125 };
            json!({"exit_status": exit, "timed_out": timed_out, "truncated": truncated, "output": ""})
        }
    }
}

fn filesystem_space() -> (Option<u64>, Option<u64>) {
    let mut space = MaybeUninit::<libc::statvfs>::uninit();
    // statvfs initializes the structure on success and reads metadata only.
    if unsafe { libc::statvfs(c"/".as_ptr(), space.as_mut_ptr()) } != 0 { return (None, None); }
    let space = unsafe { space.assume_init() };
    (space.f_blocks.checked_mul(space.f_frsize), space.f_bavail.checked_mul(space.f_frsize))
}

fn read_text(path: &str, limit: u64) -> String {
    crate::state::read_bounded(Path::new(path), limit)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_else(|_| "unavailable\n".into())
}

fn query_result(bytes: &[u8], code: u8) -> Result<Value, String> {
    let mut value = parse(bytes)?;
    let object = value.as_object_mut().ok_or("Expected an object from the provider")?;
    object.insert("query_exit_status".into(), json!(code));
    Ok(value)
}

pub fn device_status() -> Result<Value, String> {
    let charge = crate::charge::status().unwrap_or_else(|reason| json!({"available": false, "reason": reason}));
    let swap = parse(crate::swap::status(true)?.as_bytes())?;
    let usb = crate::usb::snapshot(Path::new("/"))?;
    Ok(json!({"schema": "org.uke.control.status.v1", "version": env!("CARGO_PKG_VERSION"),
        "swap": swap, "charge": charge, "usb": usb}))
}

fn collect(domain: &str) -> Result<Value, String> {
    use crate::{battery, boot, charge, desktop, hardware, nfc, usb, wake};
    let root = Path::new("/");
    let sys = Path::new("/sys");
    match domain {
        "battery" => {
            let (text, code) = battery::query(battery::View::Status, true)?;
            query_result(text.as_bytes(), code)
        }
        "charge" => {
            let (code, bytes) = charge::query("admission")?;
            query_result(&bytes, code)
        }
        "desktop" => desktop::status(),
        "usb" => usb::snapshot(root),
        "hardware" | "camera" => hardware::snapshot(root),
        "nfc" => nfc::status(sys),
        "storage" => {
            let mut value = parse(&boot::inventory(false)?)?;
            let (capacity, available) = filesystem_space();
            value["root_capacity_bytes"] = json!(capacity);
            value["root_available_bytes"] = json!(available);
            Ok(value)
        }
        "audio" => {
            let mut wpctl = Command::new("/usr/bin/wpctl");
            wpctl.args(["status", "--name"]);
            Ok(json!({"devices": hardware::snapshot(root)?, "session": receipt(wpctl),
                "stream_started": false, "recording_started": false}))
        }
        "sleep" => Ok(json!({"wake_permissions": wake::status(sys, None)?,
            "selected_modes": read_text("/sys/power/mem_sleep", 4096), "suspend_tested": null})),
        "updates" => {
            let mut helper = Command::new("/usr/libexec/uke-control/packages");
            helper.arg0("channel").args(["status", "--json"]);
            let channel = receipt(helper);
            let channel_info = if channel["exit_status"] == 0 {
                Some(parse(channel["output"].as_str().unwrap_or_default().as_bytes())?)
            } else { None };
            let mut result = json!({"channel": channel, "boot": receipt(Command::new("/usr/bin/uke-boot-status")),
                "userspace_rollback_available": false});
            if let Some(info) = channel_info { result["channel_info"] = info; }
            Ok(result)
        }
        "recovery" => {
            // Reading the private recovery journal requires effective root privileges.
            let private = unsafe { libc::geteuid() } == 0;
            let mut result = json!({"private_state_readable": private, "automatic_recovery": false,
                "layout_prepared": private.then(|| Path::new("/run/initramfs/etc/uke-layout/request.json").exists()),
                "resize_prepared": private.then(|| Path::new("/run/initramfs/etc/uke-resize-system.request").exists())});
            if private {
                for name in ["channel-pending", "channel-operation", "startup.json", "charge-intent"] {
                    result[name] = json!(read_text(&format!("/var/lib/uke-control/{name}"), 65_536));
                }
            }
            Ok(result)
        }
        "workload" => {
            let (_, available) = filesystem_space();
            Ok(json!({"meminfo": read_text("/proc/meminfo", 65_536), "pressure/cpu": read_text("/proc/pressure/cpu", 65_536),
                "pressure/memory": read_text("/proc/pressure/memory", 65_536), "pressure/io": read_text("/proc/pressure/io", 65_536),
                "root_available_bytes": available, "power_policy": desktop::status()?, "policy_changed": false}))
        }
        "sensors" => crate::sensors::sysfs_report(sys),
        "display" => Ok(json!({"stream": crate::display::bits(root)?, "profiles": crate::display::profiles(root)?,
            "session": crate::plasma::status()})),
        _ => Err("Unknown overview component".into()),
    }
}

fn observation(domain: &str) -> Result<Value, String> {
    let start = crate::monotonic_ns(libc::CLOCK_BOOTTIME)?;
    let mut result = json!({"schema": "org.uke.control.component.v1", "component": domain,
        "read_only": true, "snapshot_atomic": false, "physical_acceptance": null,
        "observed_boottime_ns": start, "source_sample_age_ms": null});
    match collect(domain) {
        Ok(data) => {
            let availability = if domain == "charge" && data["profile_qualified"] == false { "not_qualified" }
                else if data["query_exit_status"].as_i64().is_some_and(|code| code != 0) { "error" }
                else { "available" };
            result["availability"] = json!(availability);
            result["data"] = data;
        }
        Err(message) => {
            result["availability"] = json!("error");
            result["data"] = Value::Null;
            result["error"] = json!({"code": "QUERY_FAILED", "message": message});
        }
    }
    result["collection_span_ms"] = json!(crate::monotonic_ns(libc::CLOCK_BOOTTIME)?.saturating_sub(start) / 1_000_000);
    Ok(result)
}

pub fn live(domain: Option<&str>, output: Option<&Path>) -> Result<Value, String> {
    let entries = match domain.filter(|name| !name.is_empty()) {
        Some(name) if DOMAINS.contains(&name) => vec![observation(name)?],
        Some(_) => return Err("Unknown overview component".into()),
        None => DOMAINS.iter().map(|name| observation(name)).collect::<Result<_, _>>()?,
    };
    let data = json!({"schema": "org.uke.control.overview.v1", "application_version": env!("CARGO_PKG_VERSION"),
        "device_family": "Uke / SM7675", "physical_acceptance": null, "components": entries});
    if let Some(path) = output {
        save(path, &data)?;
        return Ok(json!({"mode": "0600", "saved": true}));
    }
    Ok(data)
}

pub fn export_support(input: &Path, output: &Path) -> Result<Value, String> {
    let input = load(input)?;
    let entries: Vec<_> = components(&input)?.iter().map(|entry| json!({
        "availability": entry["availability"], "component": entry["component"],
    })).collect();
    let safe = json!({
        "application_version": env!("CARGO_PKG_VERSION"), "components": entries,
        "device_family": "Uke / SM7675", "physical_acceptance": null,
        "schema": "org.uke.control.support.v1",
    });
    save(output, &safe)?;
    Ok(safe)
}

type Fields<'a> = BTreeMap<String, &'a Value>;

fn flatten<'a>(value: &'a Value, path: String, fields: &mut Fields<'a>, depth: usize) -> Result<(), String> {
    if depth > 32 || fields.len() >= 50_000 { return Err("Comparison exceeds its structural bound".into()); }
    match value {
        Value::Object(members) if !members.is_empty() => {
            for (key, item) in members {
                if matches!(key.as_str(), "observed_boottime_ns" | "observed_monotonic_ns" | "observed_monotonic_us"
                    | "collection_span_ms" | "collection_started_ns" | "collection_finished_ns" | "timestamp" | "pid") {
                    continue;
                }
                let key = key.replace('~', "~0").replace('/', "~1");
                flatten(item, format!("{path}/{key}"), fields, depth + 1)?;
            }
        }
        Value::Array(elements) if !elements.is_empty() => {
            for (index, item) in elements.iter().enumerate() {
                flatten(item, format!("{path}/{index}"), fields, depth + 1)?;
            }
        }
        _ => { fields.insert(path, value); }
    }
    Ok(())
}

fn flatten_components(entries: &[Value]) -> Result<Fields<'_>, String> {
    let mut fields = Fields::new();
    for entry in entries {
        let name = entry["component"].as_str().ok_or("Unknown or duplicate snapshot component")?;
        flatten(entry, format!("/{name}"), &mut fields, 0)?;
    }
    Ok(fields)
}

fn observations(entries: &[Value]) -> Vec<Value> {
    entries.iter().map(|entry| json!({
        "component": entry["component"], "observed_boottime_ns": entry["observed_boottime_ns"],
    })).collect()
}

pub fn compare(before: &Path, after: &Path) -> Result<Value, String> {
    let before = load(before)?;
    let after = load(after)?;
    let previous = components(&before)?;
    let current = components(&after)?;
    let previous_fields = flatten_components(previous)?;
    let current_fields = flatten_components(current)?;
    let keys: BTreeSet<_> = previous_fields.keys().chain(current_fields.keys()).collect();
    let changes: Vec<_> = keys.into_iter().filter_map(|key| {
        let before = previous_fields.get(key);
        let after = current_fields.get(key);
        (before != after).then(|| json!({
            "after": after, "after_present": after.is_some(), "before": before,
            "before_present": before.is_some(), "path": key,
        }))
    }).collect();
    Ok(json!({
        "after_observations": observations(current), "before_observations": observations(previous),
        "causality_established": false, "changes": changes, "schema": "org.uke.control.comparison.v1",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::{symlink, MetadataExt};

    #[test]
    fn rejects_duplicate_keys_and_preserves_numeric_width() {
        assert!(parse(br#"{"value":{"x":1,"x":2}}"#).is_err());
        assert!(parse(b"{}\n{}\n").is_err());
        assert_eq!(parse(b"18446744073709551615").unwrap(), json!(u64::MAX));
        let nested = format!("{}0{}", "[".repeat(65), "]".repeat(65));
        assert!(parse(nested.as_bytes()).is_err());
    }

    #[test]
    fn compares_missing_and_null_and_redacts_support_output() {
        let dir = std::env::temp_dir().join(format!("ukectl-overview-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let before = dir.join("before");
        let after = dir.join("after");
        let output = dir.join("export");
        let mut value = json!({"schema":"org.uke.control.overview.v1", "physical_acceptance":true,
            "components":[{"component":"battery", "availability":"available", "data":{"private":"unique-value"},
                "observed_boottime_ns": 1}]
        });
        save(&before, &value).unwrap();
        value["components"][0]["data"]["a/~"] = Value::Null;
        value["components"][0]["observed_boottime_ns"] = json!(2);
        save(&after, &value).unwrap();
        let delta = compare(&before, &after).unwrap();
        assert_eq!(delta["changes"].as_array().unwrap().len(), 1);
        assert_eq!(delta["changes"][0]["path"], "/battery/data/a~1~0");
        assert_eq!(delta["changes"][0]["before_present"], false);
        assert_eq!(delta["changes"][0]["after_present"], true);
        assert!(delta["changes"][0]["after"].is_null());
        assert!(fixture(&before).unwrap()["physical_acceptance"].is_null());
        let exported = export_support(&after, &output).unwrap();
        assert!(!exported.to_string().contains("unique-value"));
        assert_eq!(fs::metadata(&output).unwrap().mode() & 0o777, 0o600);
        assert!(export_support(&after, &output).is_err());
        symlink(&before, dir.join("link")).unwrap();
        assert!(fixture(&dir.join("link")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
