// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use ukectl::process;

const QUERY_TIMEOUT: Duration = Duration::from_millis(1500);
const MUTATION_TIMEOUT: Duration = Duration::from_secs(4);
const CONFIG_FILE: &str = "last-resource-preset.json";
const SCHEMA: &str = "org.uke.qt.application-control.v1";
const CGROUP: &str = "/sys/fs/cgroup";

fn manager(arguments: &[&str], timeout: Duration) -> Option<String> {
    if timeout.is_zero() {
        return None;
    }
    let (status, output) = process::capture_stdout_quiet(
        Command::new("/usr/bin/systemctl").arg("--user").args(arguments),
        timeout,
        262_144,
    ).ok()?;
    status.success().then(|| String::from_utf8_lossy(&output).into_owned())
}

fn allowed(unit: &str) -> bool {
    let Some(name) = unit.strip_prefix("app-") else { return false };
    let Some(name) = name.strip_suffix(".scope").or_else(|| name.strip_suffix(".service")) else { return false };
    (1..=180).contains(&name.len()) && !unit.contains("..")
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.@\\:-".contains(&byte))
}

struct Properties<'a> {
    values: BTreeMap<&'a str, &'a str>,
    cgroup: &'a str,
}

impl Properties<'_> {
    fn get(&self, key: &str) -> &str {
        self.values.get(key).copied().unwrap_or_default()
    }

    fn fingerprint(&self) -> String {
        let mut digest = Sha256::new();
        for field in ["InvocationID", "ControlGroup", "CPUWeight", "MemoryHigh", "CPUQuotaPerSecUSec"] {
            digest.update(self.get(field).as_bytes());
            digest.update([0]);
        }
        let mut output = String::with_capacity(64);
        for byte in digest.finalize().iter() {
            write!(output, "{byte:02x}").expect("writing a string cannot fail");
        }
        output
    }

    fn key(&self, name: &str) -> PathBuf {
        Path::new(CGROUP).join(self.cgroup.trim_start_matches('/')).join(name)
    }
}

fn parse_properties<'a>(output: &'a str, unit: &str, uid: u32) -> Option<Properties<'a>> {
    if !allowed(unit) {
        return None;
    }
    let values: BTreeMap<_, _> = output.lines().filter_map(|line| line.split_once('=')).collect();
    if values.get("Id").copied() != Some(unit) || values.get("ActiveState").copied() != Some("active") {
        return None;
    }
    let invocation = values.get("InvocationID")?;
    if invocation.len() != 32 || !invocation.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')) {
        return None;
    }
    let cgroup = *values.get("ControlGroup")?;
    let prefix = format!("/user.slice/user-{uid}.slice/user@{uid}.service/");
    let tail = cgroup.strip_prefix(&prefix)?;
    if tail.is_empty() || !Path::new(tail).components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    Some(Properties { values, cgroup })
}

fn query(unit: &str, timeout: Duration) -> Option<String> {
    if !allowed(unit) {
        return None;
    }
    manager(&[
        "show", unit,
        "--property=Id,Description,ActiveState,InvocationID,ControlGroup,CPUWeight,CPUQuotaPerSecUSec,MemoryCurrent,MemoryHigh",
    ], timeout)
}

fn cgroup_text(properties: &Properties<'_>, name: &str) -> String {
    let mut text = Vec::new();
    if File::open(properties.key(name)).and_then(|file| file.take(4096).read_to_end(&mut text)).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&text).trim().to_owned()
}

fn cpu_usage(text: &str) -> Option<f64> {
    text.lines().filter_map(|line| {
        let mut words = line.split_ascii_whitespace();
        if words.next()? != "usage_usec" { return None; }
        let value = words.next()?.parse::<f64>().ok()?;
        (words.next().is_none() && value.is_finite() && value >= 0.0).then_some(value)
    }).last()
}

fn scope(unit: &str, timeout: Duration) -> Value {
    let Some(output) = query(unit, timeout) else { return json!({}) };
    let Some(properties) = parse_properties(&output, unit, unsafe { libc::getuid() }) else { return json!({}) };
    let title = properties.get("Description").chars().scan(0, |length, character| {
        *length += character.len_utf16();
        (*length <= 200).then_some(character)
    }).collect::<String>();
    json!({
        "unit": unit,
        "title": title,
        "invocation": properties.get("InvocationID"),
        "fingerprint": properties.fingerprint(),
        "weight": properties.get("CPUWeight"),
        "memory": properties.get("MemoryCurrent"),
        "memoryHigh": properties.get("MemoryHigh"),
        "quota": properties.get("CPUQuotaPerSecUSec"),
        "quotaRaw": cgroup_text(&properties, "cpu.max"),
        "cpuUsage": cpu_usage(&cgroup_text(&properties, "cpu.stat")),
        "quotaSupported": properties.key("cpu.max").exists(),
        "uclampSupported": properties.key("cpu.uclamp.max").exists(),
        "ioLimitSupported": properties.key("io.max").exists(),
    })
}

pub fn application_scope(unit: &str) -> Value {
    scope(unit, QUERY_TIMEOUT)
}

pub fn application_scopes() -> Value {
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let Some(output) = manager(&["list-units", "--state=active", "--no-legend", "--plain", "app-*.scope", "app-*.service"], QUERY_TIMEOUT) else {
        return json!([]);
    };
    let mut applications = Vec::new();
    for unit in output.lines().filter_map(|line| line.split_ascii_whitespace().next()).filter(|unit| allowed(unit)) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if applications.len() == 32 || remaining.is_zero() {
            break;
        }
        let application = scope(unit, remaining);
        if application.as_object().is_some_and(|application| !application.is_empty()) {
            applications.push(application);
        }
    }
    Value::Array(applications)
}

struct Preset {
    weight: &'static str,
    memory: &'static str,
    quota: &'static str,
}

fn preset(name: &str) -> Option<Preset> {
    let (weight, memory, quota) = match name {
        "normal" => ("100", "infinity", "infinity"),
        "priority" => ("200", "infinity", "infinity"),
        "background" => ("25", "infinity", "infinity"),
        "limited" => ("100", "1073741824", "50%"),
        _ => return None,
    };
    Some(Preset { weight, memory, quota })
}

fn config_file() -> Option<PathBuf> {
    let location = env::var_os("XDG_CONFIG_HOME").filter(|path| Path::new(path).is_absolute())
        .map(PathBuf::from).or_else(|| env::var_os("HOME").filter(|path| !path.is_empty()).map(|path| Path::new(&path).join(".config")))?;
    Some(location.join("uke-control-qt").join(CONFIG_FILE))
}

fn read_preset(path: &Path) -> Option<String> {
    let mut data = Vec::new();
    File::open(path).ok()?.take(4097).read_to_end(&mut data).ok()?;
    if data.len() > 4096 { return None; }
    let document: Value = serde_json::from_slice(&data).ok()?;
    if document["automatic"] != false { return None; }
    let name = document["preset"].as_str()?;
    preset(name)?;
    Some(name.to_owned())
}

pub fn last_application_preset() -> String {
    config_file().as_deref().and_then(read_preset).unwrap_or_else(|| "normal".into())
}

fn save_preset(path: &Path, name: &str) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".{CONFIG_FILE}.{}.new", std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary)?;
    let bytes = json!({"preset": name, "automatic": false}).to_string();
    let result = file.write_all(bytes.as_bytes()).and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn quota_readback(quota: &str, text: &str) -> bool {
    let mut parts = text.split_whitespace();
    let (Some(amount), Some(period), None) = (parts.next(), parts.next(), parts.next()) else { return false };
    if quota != "50%" {
        return amount == "max";
    }
    let (Ok(amount), Ok(period)) = (amount.parse::<u64>(), period.parse::<u64>()) else { return false };
    period > 0 && amount.checked_mul(2) == Some(period)
}

pub fn apply_application_preset(unit: &str, invocation: &str, expected: &str, name: &str) -> Value {
    let mut result = json!({"schema": SCHEMA, "persistent": false});
    let Some(preset) = preset(name).filter(|_| unsafe { libc::geteuid() } != 0) else {
        result["error"] = "invalid_request".into();
        return result;
    };
    let Some(output) = query(unit, QUERY_TIMEOUT) else {
        result["error"] = "settings_changed".into();
        return result;
    };
    let Some(properties) = parse_properties(&output, unit, unsafe { libc::getuid() })
        .filter(|entry| entry.get("InvocationID") == invocation && entry.fingerprint() == expected) else {
        result["error"] = "settings_changed".into();
        return result;
    };
    let quota = properties.key("cpu.max").exists();
    let weight = format!("CPUWeight={}", preset.weight);
    let memory = format!("MemoryHigh={}", preset.memory);
    let cpu = format!("CPUQuota={}", preset.quota);
    let mut args = vec!["set-property", "--runtime", unit, &weight, &memory];
    if quota {
        args.push(&cpu);
    }
    let applied = manager(&args, MUTATION_TIMEOUT).is_some();
    let after = application_scope(unit);
    let readback = after["invocation"] == invocation && after["weight"] == preset.weight && after["memoryHigh"] == preset.memory
        && (!quota || quota_readback(preset.quota, after["quotaRaw"].as_str().unwrap_or_default()));
    result["after"] = after;
    result["error"] = if !applied { "request_failed" } else if !readback { "readback_differs" } else { "" }.into();
    result["quotaSupported"] = quota.into();
    result["preset"] = name.into();
    // The record is a hint for the next review. It never applies a preset automatically.
    if applied && readback {
        if let Some(path) = config_file() {
            let _ = save_preset(&path, name);
        }
    }
    result
}

mod qt;

#[cfg(test)]
mod tests;
