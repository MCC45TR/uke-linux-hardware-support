// SPDX-License-Identifier: MIT

use serde_json::{json, Map, Value};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

mod observe;

pub use observe::snapshot;

#[derive(Clone, Copy)]
pub struct Roots<'a> {
    pub proc: &'a Path,
    pub sys: &'a Path,
}

impl Default for Roots<'static> {
    fn default() -> Self {
        Self { proc: Path::new("/proc"), sys: Path::new("/sys") }
    }
}

pub const SWAPPINESS: &str = "/proc/sys/vm/swappiness";
const VALUE_LIMIT: usize = 65_536;

fn read_bytes(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

fn sample(path: &Path) -> (String, &'static str) {
    sample_with_limit(path, VALUE_LIMIT)
}

fn sample_with_limit(path: &Path, limit: usize) -> (String, &'static str) {
    let mut bytes = Vec::new();
    match File::open(path) {
        Ok(file) => match file.take(limit as u64 + 1).read_to_end(&mut bytes) {
            Ok(0) => (String::new(), "empty"),
            Ok(size) if size > limit => (String::new(), "too-large"),
            Ok(_) => (String::from_utf8_lossy(&bytes).trim().to_owned(), "available"),
            Err(err) if err.raw_os_error() == Some(libc::ENODATA) => (String::new(), "no-data"),
            Err(_) => (String::new(), "read-failed"),
        },
        Err(err) => {
            let status = match err.raw_os_error() {
                Some(libc::ENODATA) => "no-data",
                Some(libc::EACCES | libc::EPERM) => "permission-denied",
                _ if path.exists() => "read-failed",
                _ => "not-exported",
            };
            (String::new(), status)
        }
    }
}

fn root_device(mounts: &str) -> Option<&str> {
    mounts.lines().rev().find_map(|row| {
        let (fields, filesystem) = row.split_once(" - ")?;
        (fields.split_ascii_whitespace().nth(4)? == "/")
            .then(|| filesystem.split_ascii_whitespace().nth(1))?
    })
}

pub fn queue(roots: Roots<'_>) -> Option<PathBuf> {
    let device = if roots.sys == Path::new("/sys") {
        let data = read_bytes(&roots.proc.join("self/mountinfo"), 1024 * 1024).ok()?;
        let source = root_device(std::str::from_utf8(&data).ok()?)?;
        Path::new(source).file_name()?.to_str()?.to_owned()
    } else {
        sample(&roots.proc.join("uke-test-root-device")).0
    };
    if !(1..=80).contains(&device.len()) || !device.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.!-".contains(&b)) {
        return None;
    }
    let devices = roots.sys.canonicalize().ok()?.join("devices");
    let mut path = roots.sys.join("class/block").join(device).canonicalize().ok()?;
    if !path.starts_with(&devices) {
        return None;
    }
    if path.join("partition").exists() {
        path = path.parent()?.to_owned();
    }
    let mut visited = Vec::new();
    for _ in 0..8 {
        if !path.starts_with(&devices) || visited.contains(&path) {
            return None;
        }
        let slaves = match fs::read_dir(path.join("slaves")) {
            Ok(entries) => entries.filter_map(Result::ok).map(|entry| entry.path())
                .filter(|entry| entry.is_dir()).take(2).collect::<Vec<_>>(),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return None,
        };
        match slaves.as_slice() {
            [] => return path.join("queue").exists().then_some(path),
            [slave] => {
                visited.push(path);
                path = slave.canonicalize().ok()?;
            }
            _ => return None,
        }
    }
    None
}

enum Range {
    Choices,
    Number(i64, i64),
}

struct SettingSpec {
    path: PathBuf,
    title: String,
    unit: &'static str,
    range: Range,
}

fn spec(id: &str, roots: Roots<'_>) -> Option<SettingSpec> {
    use Range::{Choices, Number};
    let (path, title, range) = match id {
        "memory.swappiness" => (roots.proc.join("sys/vm/swappiness"), "Swap preference", Number(0, 200)),
        "memory.thp" => (roots.sys.join("kernel/mm/transparent_hugepage/enabled"), "Transparent huge pages", Choices),
        "memory.ksm" => (roots.sys.join("kernel/mm/ksm/run"), "Merge identical pages", Number(0, 1)),
        "memory.mglru" => (roots.sys.join("kernel/mm/lru_gen/enabled"), "Multi-generation LRU", Choices),
        "cpu.idle-governor" => (roots.sys.join("devices/system/cpu/cpuidle/current_governor"), "CPU idle governor", Choices),
        _ => {
            if let Some(id) = id.strip_prefix("cpu.") {
                return cpu_spec(id, roots);
            }
            let (name, title, unit, range) = match id.strip_prefix("storage.")? {
                "scheduler" => ("scheduler", "I/O scheduler", "", Choices),
                "read-ahead" => ("read_ahead_kb", "Read ahead", "KiB", Number(0, 16_384)),
                "requests" => ("nr_requests", "Queue request limit", "", Number(4, 4096)),
                "read-expire" => ("iosched/read_expire", "Read expiry", "ms", Number(1, 60_000)),
                "write-expire" => ("iosched/write_expire", "Write expiry", "ms", Number(1, 60_000)),
                "fifo-batch" => ("iosched/fifo_batch", "FIFO batch", "", Number(1, 128)),
                "writes-starved" => ("iosched/writes_starved", "Writes starved", "", Number(1, 64)),
                _ => return None,
            };
            return Some(SettingSpec { path: queue(roots)?.join("queue").join(name), title: title.into(), unit, range });
        }
    };
    Some(SettingSpec { path, title: title.into(), unit: "", range })
}

fn cpu_spec(id: &str, roots: Roots<'_>) -> Option<SettingSpec> {
    let (policy, key) = id.split_once('.')?;
    let number = policy.strip_prefix("policy")?;
    if !(1..=3).contains(&number.len()) || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let path = roots.sys.join("devices/system/cpu/cpufreq").join(policy);
    let governor = sample(&path.join("scaling_governor")).0;
    let (unit, minimum, maximum) = match (governor.as_str(), key) {
        ("schedutil", "rate_limit_us") | ("ondemand" | "conservative", "sampling_rate") => ("µs", 0, 10_000_000),
        ("ondemand" | "conservative", "sampling_down_factor") => ("", 0, 100_000),
        ("ondemand" | "conservative", "up_threshold") | ("conservative", "freq_step" | "down_threshold") => ("%", 1, 100),
        _ => return None,
    };
    Some(SettingSpec {
        path: path.join(&governor).join(key), title: format!("{policy} / {governor} / {key}"),
        unit, range: Range::Number(minimum, maximum),
    })
}

fn choices(text: &str) -> Vec<String> {
    text.split_whitespace().take(128).map(|word| word.replace(['[', ']'], "")).collect()
}

fn selected(text: &str) -> &str {
    text.match_indices('[').find_map(|(start, _)| {
        let (choice, _) = text[start + 1..].split_once(']')?;
        (!choice.is_empty()).then_some(choice)
    }).unwrap_or(text)
}

fn lru_value(text: &str) -> String {
    let number = if let Some(value) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        u32::from_str_radix(value, 16)
    } else if text.starts_with('0') && text.len() > 1 {
        u32::from_str_radix(text, 8)
    } else {
        text.parse::<u32>()
    };
    number.unwrap_or(0).to_string()
}

pub fn setting(id: &str, roots: Roots<'_>) -> Value {
    let Some(spec) = spec(id, roots) else { return json!({}) };
    let (text, status) = sample(&spec.path);
    let (minimum, maximum, values) = match spec.range {
        Range::Number(minimum, maximum) => (minimum, maximum, Vec::new()),
        Range::Choices if id == "memory.mglru" => (0, 0, ["0", "1", "7"].map(String::from).to_vec()),
        Range::Choices if id == "cpu.idle-governor" => (0, 0, choices(&sample(&roots.sys.join("devices/system/cpu/cpuidle/available_governors")).0)),
        Range::Choices => (0, 0, choices(&text)),
    };
    let value = match (status, id) {
        ("available", "memory.mglru") => lru_value(&text),
        ("available", _) => selected(&text).to_owned(),
        _ => String::new(),
    };
    let writable = status == "available" && fs::metadata(&spec.path).is_ok_and(|entry| entry.mode() & 0o200 != 0);
    let path = spec.path.canonicalize().ok().and_then(|path| path.into_os_string().into_string().ok()).unwrap_or_default();
    json!({
        "id": id, "title": spec.title, "unit": spec.unit, "value": value, "path": path,
        "status": status, "minimum": minimum, "maximum": maximum, "choices": values,
        "writable": writable, "scope": "Runtime only; not saved for the next boot",
    })
}

pub fn refusal(setting: &Value, value: &str) -> &'static str {
    if setting["status"] != "available" {
        return "provider_unavailable";
    }
    if let Some(choices) = setting["choices"].as_array().filter(|values| !values.is_empty()) {
        return if choices.iter().any(|choice| choice == value) { "" } else { "choice_not_advertised" };
    }
    let minimum = setting["minimum"].as_i64().unwrap_or(0);
    let maximum = setting["maximum"].as_i64().unwrap_or(0);
    let Some(number) = value.parse::<i64>().ok().filter(|number| number.to_string() == value && (minimum..=maximum).contains(number)) else {
        return "outside_limits";
    };
    if setting["id"] == "storage.read-ahead" && number % 4 != 0 {
        return "alignment_required";
    }
    ""
}

fn same_value(first: Option<&Value>, second: Option<&Value>) -> bool {
    match (first.and_then(Value::as_f64), second.and_then(Value::as_f64)) {
        (Some(a), Some(b)) => a == b,
        _ => first == second,
    }
}

pub fn rates(before: &Value, after: &Value, seconds: f64) -> Value {
    let mut output = Map::new();
    if let Some(after) = after.as_object() {
        for (key, last) in after {
            let first = &before[key];
            let value = match (first["value"].as_f64(), last["value"].as_f64()) {
                (Some(a), Some(b)) if seconds > 0.0 && seconds <= 30.0 && b >= a
                    && same_value(first.get("scale"), last.get("scale"))
                    && same_value(first.get("generation"), last.get("generation")) => {
                    json!((b - a) * last["scale"].as_f64().unwrap_or(1.0) / seconds)
                }
                _ => Value::Null,
            };
            output.insert(key.clone(), value);
        }
    }
    Value::Object(output)
}

mod qt;

#[cfg(test)]
mod tests;
