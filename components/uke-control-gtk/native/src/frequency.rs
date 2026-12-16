// SPDX-License-Identifier: MIT

use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::ffi::CStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

fn bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("frequency observation exceeds its size limit"));
    }
    Ok(bytes)
}

fn read(path: &Path, limit: u64) -> String {
    bounded(path, limit).map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        .unwrap_or_default()
}

fn integer(text: &str) -> Option<u64> {
    let value = text.parse::<u64>().ok()?;
    (value.to_string() == text).then_some(value)
}

fn words(text: &str, numeric: bool) -> Vec<&str> {
    let mut seen = HashSet::new();
    text.split_whitespace().filter(|word| {
        (!numeric || integer(word).is_some_and(|value| value > 0)) && seen.insert(*word)
    }).take(256).collect()
}

fn provider_path(sys: &Path, kind: &str, name: &str) -> Option<PathBuf> {
    match kind {
        "cpu" if name.strip_prefix("policy").is_some_and(|id| {
            (1..=3).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
        }) => Some(sys.join("devices/system/cpu/cpufreq").join(name)),
        "gpu" if (1..=100).contains(&name.len()) && !matches!(name, "." | "..")
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b",._-".contains(&byte)) =>
            Some(sys.join("class/devfreq").join(name)),
        _ => None,
    }
}

fn fitted(sys: &Path) -> bool {
    let Ok(bytes) = bounded(&sys.join("firmware/devicetree/base/compatible"), 4096) else {
        return false;
    };
    [b"xiaomi,uke".as_slice(), b"qcom,sm7675"].into_iter()
        .all(|expected| bytes.split(|byte| *byte == 0).any(|entry| entry == expected))
}

pub fn device(kind: &str, name: &str) -> Value {
    let sys = Path::new("/sys");
    let result = provider_path(sys, kind, name).and_then(|path| describe(sys, kind, name, &path));
    result.unwrap_or_else(|| json!({}))
}

fn describe(sys: &Path, kind: &str, name: &str, path: &Path) -> Option<Value> {
    let canonical = path.canonicalize().ok()?;
    if !canonical.starts_with(sys.join("devices")) {
        return None;
    }
    let cpu = kind == "cpu";
    let attribute = |name| read(&path.join(name), 4096);
    let driver = if cpu {
        attribute("scaling_driver")
    } else {
        let owner = path.join("device/driver").canonicalize().ok()?;
        owner.file_name()?.to_string_lossy().into_owned()
    };
    if !cpu && driver != "adreno" {
        return None;
    }
    let advertised = attribute(if cpu { "scaling_available_frequencies" } else { "available_frequencies" });
    let governors = attribute(if cpu { "scaling_available_governors" } else { "available_governors" });
    let frequencies = words(&advertised, true);
    let writable = !frequencies.is_empty() && (!cpu || driver == "qcom-cpufreq-hw") && fitted(sys);
    Some(json!({
        "id": format!("{kind}:{name}"), "kind": kind, "name": name, "path": canonical, "driver": driver,
        "minimum": attribute(if cpu { "scaling_min_freq" } else { "min_freq" }),
        "maximum": attribute(if cpu { "scaling_max_freq" } else { "max_freq" }),
        "governor": attribute(if cpu { "scaling_governor" } else { "governor" }),
        "frequency": attribute(if cpu { "scaling_cur_freq" } else { "cur_freq" }),
        "frequencies": frequencies, "governors": words(&governors, false),
        "unit": if cpu { "kHz" } else { "Hz" },
        "cpus": if cpu { attribute("related_cpus") } else { String::new() },
        "hardware_minimum": if cpu { attribute("cpuinfo_min_freq") } else { String::new() },
        "hardware_maximum": if cpu { attribute("cpuinfo_max_freq") } else { String::new() },
        "writable": writable
    }))
}

fn directories(path: &Path) -> Vec<String> {
    let mut directories: Vec<_> = fs::read_dir(path).into_iter().flatten().flatten()
        .filter(|entry| entry.path().is_dir()).filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    directories.sort_unstable();
    directories
}

pub fn snapshot() -> Value {
    let cpu_names = directories(Path::new("/sys/devices/system/cpu/cpufreq"));
    let gpu_names = directories(Path::new("/sys/class/devfreq"));
    let observations = |kind, names: Vec<String>| {
        names.into_iter().map(move |name| device(kind, &name))
            .filter(|item| item.get("id").is_some())
    };
    let mut devices: Vec<_> = observations("cpu", cpu_names).take(32).collect();
    let remaining = 40 - devices.len();
    devices.extend(observations("gpu", gpu_names).take(remaining));
    let ticks = read(Path::new("/proc/stat"), 65536);
    let ticks: Map<_, _> = ticks.lines().filter_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let id = fields.next()?;
        let index = id.strip_prefix("cpu")?;
        if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let values = fields.take(8).map(|field| field.parse::<u64>().ok()
            .filter(|field| *field <= 9_007_199_254_740_991)).collect::<Option<Vec<_>>>()?;
        (values.len() == 8).then(|| (id.to_owned(), json!(values)))
    }).collect();
    let thermal = Path::new("/sys/class/thermal");
    let temperatures: Vec<_> = directories(thermal).into_iter().filter(|id| id.starts_with("thermal_zone"))
        .take(128).map(|id| {
            let path = thermal.join(&id);
            let value = read(&path.join("temp"), 4096).parse::<f64>().ok()
                .filter(|value| (-273_150.0..=300_000.0).contains(value))
                .map(|value| value / 1000.0);
            json!({"id": id, "label": read(&path.join("type"), 4096), "value": value})
        }).collect();
    json!({"devices": devices, "ticks": ticks, "temperatures": temperatures})
}

pub fn refusal(device: &Value, field: &str, value: &str) -> &'static str {
    if device["writable"] != true {
        return "provider_not_supported";
    }
    if field == "governor" {
        return if value != "userspace" && advertised(device, "governors", value) {
            ""
        } else {
            "governor_not_supported"
        };
    }
    if !matches!(field, "minimum" | "maximum") {
        return "invalid_field";
    }
    let limit = |key: &str| device[key].as_str().and_then(integer);
    let (Some(number), Some(mut low), Some(mut high)) = (integer(value), limit("minimum"), limit("maximum")) else {
        return "invalid_frequency";
    };
    if number == 0 || !advertised(device, "frequencies", value) {
        return "frequency_not_advertised";
    }
    if field == "minimum" { low = number } else { high = number }
    if device["kind"] == "gpu" {
        let frequencies = || device["frequencies"].as_array().into_iter().flatten()
            .filter_map(|value| value.as_str().and_then(integer));
        if low == 0 { low = frequencies().min().unwrap_or(u64::MAX) }
        if high == 0 { high = frequencies().max().unwrap_or(0) }
    } else if !matches!((limit("hardware_minimum"), limit("hardware_maximum")),
                        (Some(minimum), Some(maximum)) if (minimum..=maximum).contains(&number)) {
        return "outside_hardware_limits";
    }
    if low <= high { "" } else { "minimum_exceeds_maximum" }
}

fn advertised(device: &Value, key: &str, value: &str) -> bool {
    device[key].as_array().is_some_and(|values| values.iter().any(|item| item == value))
}

pub struct Outcome {
    pub applied: bool,
    pub error: &'static str,
    pub after: Value,
}

pub(crate) const CONFIGURATION_FIELDS: [&str; 3] = ["minimum", "maximum", "governor"];

pub(crate) fn configuration_matches(left: &Value, right: &Value) -> bool {
    CONFIGURATION_FIELDS.into_iter().all(|key| left[key] == right[key])
}

pub fn change(
    before: Value,
    field: &str,
    value: &str,
    expected: &Value,
    mut read: impl FnMut() -> Value,
    write: impl FnOnce(&Value, &str, &str) -> bool,
) -> Outcome {
    let mut result = Outcome { applied: false, error: "", after: before };
    if !configuration_matches(&result.after, expected) {
        result.error = "settings_changed";
        return result;
    }
    result.error = refusal(&result.after, field, value);
    if !result.error.is_empty() || result.after[field] == value {
        return result;
    }
    let fresh = read();
    if !configuration_matches(&fresh, &result.after) {
        return Outcome { error: "settings_changed", after: fresh, ..result };
    }
    if ["path", "driver"].into_iter().any(|key| fresh[key] != result.after[key])
        || !refusal(&fresh, field, value).is_empty()
    {
        result.error = "provider_changed";
        return result;
    }
    result.applied = write(&fresh, field, value);
    result.after = read();
    if !result.applied {
        result.error = "write_failed";
    } else if result.after[field] != value {
        result.error = "readback_differs";
    }
    result
}

pub fn write(device: &Value, field: &str, value: &str) -> io::Result<()> {
    let path = Path::new(device["path"].as_str().unwrap_or(""));
    if !path.starts_with("/sys/devices") || path == Path::new("/sys/devices") {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let attribute: &CStr = match (device["kind"].as_str(), field) {
        (Some("cpu"), "minimum") => c"scaling_min_freq",
        (Some("cpu"), "maximum") => c"scaling_max_freq",
        (Some("cpu"), "governor") => c"scaling_governor",
        (Some("gpu"), "minimum") => c"min_freq",
        (Some("gpu"), "maximum") => c"max_freq",
        (Some("gpu"), "governor") => c"governor",
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let directory = OpenOptions::new().read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
    let mut filesystem = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(directory.as_raw_fd(), filesystem.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { filesystem.assume_init() }.f_type != libc::SYSFS_MAGIC {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let descriptor = unsafe { libc::openat(directory.as_raw_fd(), attribute.as_ptr(),
        libc::O_WRONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = format!("{value}\n");
    let mut attribute = unsafe { File::from_raw_fd(descriptor) };
    if attribute.write(bytes.as_bytes())? != bytes.len() {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn writes_once_and_refuses_stale_requests() {
        let original = json!({"kind":"cpu", "path":"/sys/devices/fixture", "driver":"qcom-cpufreq-hw",
            "minimum":"100000", "maximum":"300000", "governor":"schedutil", "writable":true,
            "hardware_minimum":"100000", "hardware_maximum":"300000",
            "frequencies":["100000","200000","300000"], "governors":["schedutil","performance","userspace"]});
        let state = RefCell::new(original.clone());
        let writes = Cell::new(0);
        let read = || state.borrow().clone();
        let write = |_: &Value, key: &str, value: &str| {
            writes.set(writes.get() + 1);
            state.borrow_mut()[key] = value.into();
            true
        };
        let changed = change(original.clone(), "maximum", "200000", &original, read, write);
        assert!(changed.applied);
        assert_eq!(changed.error, "");
        assert_eq!(writes.get(), 1);
        assert!(!change(read(), "maximum", "200000", &read(), read, write).applied);
        assert_eq!(change(read(), "maximum", "300000", &original, read, write).error, "settings_changed");
        let current = read();
        state.borrow_mut()["governor"] = "performance".into();
        assert_eq!(change(current.clone(), "maximum", "300000", &current, read, write).error, "settings_changed");
        assert_eq!(writes.get(), 1);
        assert_eq!(change(read(), "maximum", "300000", &read(), read, |_, _, _| false).error, "write_failed");
        assert_eq!(change(read(), "maximum", "300000", &read(), read, |_, _, _| true).error, "readback_differs");
        assert_eq!(refusal(&original, "governor", "userspace"), "governor_not_supported");
    }
}
