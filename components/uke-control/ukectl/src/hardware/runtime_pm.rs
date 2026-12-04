// SPDX-License-Identifier: MIT

use crate::sysfs::Sysfs;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BUSES: &[&str] = &["platform", "pci", "usb", "i2c", "spi", "mipi-dsi", "soundwire", "auxiliary",
    "mmc", "sdio", "scsi", "spmi", "rpmsg"];
const CHANGED: &str = "Runtime PM device or driver changed during sampling";

fn device_name(name: &str) -> bool {
    name.len() <= 128 && name.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.,+:@".contains(&byte))
}

#[derive(PartialEq, Eq)]
struct Device {
    path: PathBuf,
    filesystem: u64,
    inode: u64,
    driver: Option<PathBuf>,
}

fn device(sys: &Sysfs, bus: &Path, name: &str) -> Option<Device> {
    let path = sys.resolve(&bus.join("devices").join(name))?;
    if !path.starts_with(sys.root().join("sys/devices"))
        || sys.resolve(&path.join("subsystem")).as_deref() != Some(bus)
    {
        return None;
    }
    let attrs = fs::metadata(&path).ok()?;
    attrs.is_dir().then(|| Device { driver: sys.resolve(&path.join("driver")),
        path, filesystem: attrs.dev(), inode: attrs.ino() })
}

#[derive(Serialize)]
struct Power {
    control: Option<&'static str>,
    runtime_status: Option<&'static str>,
    runtime_enabled: Option<&'static str>,
    runtime_usage: Option<i32>,
    runtime_active_children: Option<i32>,
    autosuspend_delay_ms: Option<i32>,
    runtime_active_time_ms: Option<u64>,
    runtime_suspended_time_ms: Option<u64>,
}

fn power(sys: &Sysfs, path: &Path) -> Power {
    let read = |name: &str| {
        let attribute = path.join("power").join(name);
        if sys.resolve(&attribute).as_deref() != Some(attribute.as_path()) { return None; }
        sys.attribute(&attribute).ok().flatten()
    };
    let choice = |name: &str, known: &'static [&'static str]| {
        let value = read(name)?;
        known.iter().copied().find(|&candidate| candidate == value)
    };
    let number = |name| read(name).and_then(|value| value.parse::<i32>().ok());
    let time = |name| read(name).and_then(|value| value.parse::<u64>().ok());
    Power {
        control: choice("control", &["auto", "on"]),
        runtime_status: choice("runtime_status", &["active", "suspended", "suspending", "resuming", "unsupported", "error"]),
        runtime_enabled: choice("runtime_enabled", &["enabled", "disabled", "forbidden", "disabled & forbidden"]),
        runtime_usage: number("runtime_usage"),
        runtime_active_children: number("runtime_active_kids"),
        autosuspend_delay_ms: number("autosuspend_delay_ms"),
        runtime_active_time_ms: time("runtime_active_time"),
        runtime_suspended_time_ms: time("runtime_suspended_time"),
    }
}

#[derive(Serialize)]
struct Residency {
    active_ms: Option<u64>,
    suspended_ms: Option<u64>,
    counters_decreased: bool,
}

fn difference(before: &Power, after: &Power) -> Residency {
    let delta = |before, after: Option<u64>| after?.checked_sub(before?);
    let active_ms = delta(before.runtime_active_time_ms, after.runtime_active_time_ms);
    let suspended_ms = delta(before.runtime_suspended_time_ms, after.runtime_suspended_time_ms);
    let decreased = |before, after| matches!((before, after), (Some(a), Some(b)) if b < a);
    let counters_decreased = decreased(before.runtime_active_time_ms, after.runtime_active_time_ms)
        || decreased(before.runtime_suspended_time_ms, after.runtime_suspended_time_ms);
    Residency {
        active_ms: if counters_decreased { None } else { active_ms },
        suspended_ms: if counters_decreased { None } else { suspended_ms },
        counters_decreased,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum TransitionEvidence {
    EndpointsChanged,
    InProgress,
    OppositeResidency,
    NoneObserved,
    Inconclusive,
}

fn transition_evidence(before: &Power, after: &Power, residency: &Residency) -> TransitionEvidence {
    use TransitionEvidence::*;

    if residency.counters_decreased {
        return Inconclusive;
    }
    let (current_ms, opposite_ms) = match (before.runtime_status, after.runtime_status) {
        (Some("suspending" | "resuming"), _) | (_, Some("suspending" | "resuming")) => {
            return InProgress;
        }
        (Some("active"), Some("suspended")) | (Some("suspended"), Some("active")) => {
            return EndpointsChanged;
        }
        (Some("active"), Some("active")) => (residency.active_ms, residency.suspended_ms),
        (Some("suspended"), Some("suspended")) => (residency.suspended_ms, residency.active_ms),
        _ => return Inconclusive,
    };
    match (current_ms, opposite_ms) {
        (_, Some(1..)) => OppositeResidency,
        (Some(1..), Some(0)) => NoneObserved,
        _ => Inconclusive,
    }
}

fn collect(root: &Path, bus: &str, name: &str, interval: Option<u32>, wait: impl FnOnce(Duration)) -> Result<Value, String> {
    if !BUSES.contains(&bus) || !device_name(name) {
        return Err("Choose a supported runtime PM bus and a device name from its sysfs devices directory".into());
    }
    if interval.is_some_and(|value| !(100..=5000).contains(&value)) {
        return Err("Choose a runtime PM sampling interval of 100 through 5000 milliseconds".into());
    }
    let sys = Sysfs::new(root)?;
    let bus_path = sys.root().join("sys/bus").join(bus);
    let first_device = device(&sys, &bus_path, name).ok_or("Runtime PM device is unavailable")?;
    // Retain the directory identity across the sample so its inode cannot be recycled.
    let held = OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&first_device.path).map_err(|_| CHANGED)?;
    if !held.metadata().is_ok_and(|attrs| attrs.is_dir()
        && (attrs.dev(), attrs.ino()) == (first_device.filesystem, first_device.inode))
    {
        return Err(CHANGED.into());
    }
    let observed = || device(&sys, &bus_path, name).as_ref() == Some(&first_device);
    let started = Instant::now();
    let before = power(&sys, &first_device.path);
    if !observed() { return Err(CHANGED.into()); }
    let driver = first_device.driver.as_ref().and_then(|path| path.file_name()?.to_str()).filter(|name| device_name(name));
    let mut result = json!({"schema": "org.uke.control.hardware.runtime-pm.v1", "read_only": true,
        "bus": bus, "device": name, "driver": driver, "state": before, "sample": null, "physical_acceptance": null});
    if let Some(interval) = interval {
        wait(Duration::from_millis(interval.into()));
        if !observed() { return Err(CHANGED.into()); }
        let after = power(&sys, &first_device.path);
        if !observed() { return Err(CHANGED.into()); }
        let residency = difference(&before, &after);
        let evidence = transition_evidence(&before, &after, &residency);
        result["sample"] = json!({"requested_interval_ms": interval, "elapsed_ms": started.elapsed().as_millis(),
            "final_state": after, "residency": residency, "transition_evidence": evidence});
    }
    Ok(result)
}

pub fn snapshot(root: &Path, bus: &str, name: &str, interval: Option<u32>) -> Result<Value, String> {
    collect(root, bus, name, interval, std::thread::sleep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Fixture {
        root: PathBuf,
        bus: PathBuf,
        device: PathBuf,
    }

    impl Fixture {
        fn new(test: &str) -> Self {
            let root = std::env::temp_dir().join(format!("ukectl-runtime-pm-{}-{test}", std::process::id()));
            fs::create_dir(&root).unwrap();
            let device = root.join("sys/devices/test-bridge/test-device");
            let bus = root.join("sys/bus/platform");
            let driver = bus.join("drivers/test-driver");
            fs::create_dir_all(&driver).unwrap();
            fs::create_dir_all(bus.join("devices")).unwrap();
            fs::create_dir_all(device.join("power")).unwrap();
            symlink(&bus, device.join("subsystem")).unwrap();
            symlink(&driver, device.join("driver")).unwrap();
            symlink(&device, bus.join("devices/test-device")).unwrap();
            Self { root, bus, device }
        }

        fn put(&self, name: &str, value: &str) {
            fs::write(self.device.join("power").join(name), value).unwrap();
        }

        fn observe(&self, interval: Option<u32>, wait: impl FnOnce(Duration)) -> Result<Value, String> {
            collect(&self.root, "platform", "test-device", interval, wait)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
    }

    #[test]
    fn reports_kernel_policy_references_and_active_suspended_deltas() {
        let f = Fixture::new("residency");
        f.put("control", "auto\n");
        f.put("runtime_status", "active\n");
        f.put("runtime_enabled", "enabled\n");
        f.put("runtime_usage", "1\n");
        f.put("runtime_active_kids", "2\n");
        f.put("autosuspend_delay_ms", "-1\n");
        f.put("runtime_active_time", "200\n");
        f.put("runtime_suspended_time", "300\n");
        let reading = f.observe(Some(100), |interval| {
            assert_eq!(interval, Duration::from_millis(100));
            f.put("runtime_status", "suspended\n");
            f.put("runtime_usage", "0\n");
            f.put("runtime_active_time", "230\n");
            f.put("runtime_suspended_time", "370\n");
        }).unwrap();
        assert_eq!(reading["driver"], "test-driver");
        assert_eq!(reading["state"]["runtime_active_children"], 2);
        assert_eq!(reading["state"]["runtime_usage"], 1);
        assert_eq!(reading["state"]["autosuspend_delay_ms"], -1);
        assert_eq!(reading["sample"]["final_state"]["runtime_status"], "suspended");
        assert_eq!(reading["sample"]["residency"], json!({"active_ms": 30, "suspended_ms": 70, "counters_decreased": false}));
        assert_eq!(reading["sample"]["transition_evidence"], "endpoints_changed");
        assert_eq!(fs::read_to_string(f.device.join("power/control")).unwrap(), "auto\n");
    }

    #[test]
    fn keeps_missing_counters_and_reset_distinct_from_zero() {
        let f = Fixture::new("missing");
        f.put("runtime_status", "unsupported\n");
        f.put("runtime_active_time", "500\n");
        f.put("runtime_suspended_time", "0\n");
        symlink(f.device.join("power/runtime_active_time"), f.device.join("power/runtime_usage")).unwrap();
        let once = f.observe(None, |_| panic!("single samples do not wait")).unwrap();
        assert!(once["state"]["runtime_usage"].is_null() && once["sample"].is_null());
        assert_eq!(once["state"]["runtime_status"], "unsupported");
        let reset = f.observe(Some(100), |_| {
            f.put("runtime_active_time", "1\n");
            f.put("runtime_suspended_time", "25\n");
        }).unwrap();
        assert_eq!(reset["sample"]["residency"], json!({"active_ms": null, "suspended_ms": null, "counters_decreased": true}));
        assert_eq!(reset["sample"]["transition_evidence"], "inconclusive");
    }

    #[test]
    fn distinguishes_opposite_residency_from_steady_and_unavailable_samples() {
        let f = Fixture::new("transitions");
        f.put("runtime_status", "suspended\n");
        f.put("runtime_active_time", "200\n");
        f.put("runtime_suspended_time", "300\n");
        let steady = f.observe(Some(100), |_| {
            f.put("runtime_suspended_time", "400\n");
        }).unwrap();
        assert_eq!(steady["sample"]["transition_evidence"], "none_observed");

        let wake_and_idle = f.observe(Some(100), |_| {
            f.put("runtime_active_time", "215\n");
            f.put("runtime_suspended_time", "485\n");
        }).unwrap();
        assert_eq!(wake_and_idle["state"]["runtime_status"], "suspended");
        assert_eq!(wake_and_idle["sample"]["final_state"]["runtime_status"], "suspended");
        assert_eq!(wake_and_idle["sample"]["transition_evidence"], "opposite_residency");

        let no_elapsed = f.observe(Some(100), |_| {}).unwrap();
        assert_eq!(no_elapsed["sample"]["transition_evidence"], "inconclusive");
        fs::remove_file(f.device.join("power/runtime_active_time")).unwrap();
        let missing = f.observe(Some(100), |_| {
            f.put("runtime_suspended_time", "585\n");
        }).unwrap();
        assert_eq!(missing["sample"]["transition_evidence"], "inconclusive");
    }

    #[test]
    fn uses_endpoint_status_without_duration_counters() {
        let f = Fixture::new("endpoint-status");
        f.put("runtime_status", "suspended\n");
        let waking = f.observe(Some(100), |_| {
            f.put("runtime_status", "resuming\n");
        }).unwrap();
        assert_eq!(waking["sample"]["transition_evidence"], "in_progress");
        f.put("runtime_status", "suspended\n");
        let resumed = f.observe(Some(100), |_| {
            f.put("runtime_status", "active\n");
        }).unwrap();
        assert_eq!(resumed["sample"]["transition_evidence"], "endpoints_changed");
        let unsupported = f.observe(Some(100), |_| {
            f.put("runtime_status", "unsupported\n");
        }).unwrap();
        assert_eq!(unsupported["sample"]["transition_evidence"], "inconclusive");
    }

    #[test]
    fn reads_platform_names_from_device_tree() {
        let f = Fixture::new("device-tree-name");
        let name = "3d00000.qcom,kgsl-3d0";
        f.put("runtime_status", "suspended\n");
        let renamed = f.device.with_file_name(name);
        fs::rename(&f.device, &renamed).unwrap();
        symlink(&renamed, f.bus.join("devices").join(name)).unwrap();
        let reading = snapshot(&f.root, "platform", name, None).unwrap();
        assert_eq!(reading["device"], name);
        assert_eq!(reading["state"]["runtime_status"], "suspended");
        assert!(snapshot(&f.root, "platform", "3d00000.qcom,kgsl-3d0 ../sys", None).is_err());
    }

    #[test]
    fn refuses_non_bus_paths_and_same_name_replacement() {
        let f = Fixture::new("replacement");
        assert!(snapshot(&f.root, "..", "test-device", None).is_err());
        assert!(snapshot(&f.root, "platform", "../test-device", None).is_err());
        assert!(f.observe(Some(1), |_| panic!("invalid intervals do not wait")).is_err());
        let error = f.observe(Some(100), |_| {
            fs::rename(&f.device, f.device.with_extension("unplugged")).unwrap();
            fs::create_dir_all(f.device.join("power")).unwrap();
            symlink(&f.bus, f.device.join("subsystem")).unwrap();
            symlink(f.bus.join("drivers/test-driver"), f.device.join("driver")).unwrap();
        }).unwrap_err();
        assert_eq!(error, CHANGED);
        let error = f.observe(Some(100), |_| {
            fs::remove_file(f.device.join("driver")).unwrap();
        }).unwrap_err();
        assert_eq!(error, CHANGED);
    }
}
