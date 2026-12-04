// SPDX-License-Identifier: MIT

use crate::sysfs::Sysfs;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DRIVER: &str = "sys/bus/platform/drivers/ufshcd-qcom";
const BINDING_CHANGED: &str = "UFS controller binding changed during sampling";
const KERNEL_SECTOR_BYTES: u64 = 512;
pub(crate) const HEALTH_SCHEMA: &str = "org.uke.control.hardware.ufs-health.v1";
pub(crate) const DRIVER_EVENT_UNIT: &str = "events_since_driver_initialization";

pub(crate) const COUNTERS: &[(&str, &str)] = &[
    ("PHY Adapter Layer errors (except LINERESET)", "phy_adapter"),
    ("Data Link Layer errors", "data_link"),
    ("Network Layer errors", "network"),
    ("Transport Layer errors", "transport"),
    ("Generic DME errors", "dme"),
    ("Auto-hibernate errors", "auto_hibernate"),
    ("IS Fatal errors (CEFES, SBFES, HCFES, DFES)", "fatal"),
    ("DME Link Startup errors", "link_startup"),
    ("PM Resume errors", "resume"),
    ("PM Suspend errors", "suspend"),
    ("Logical Unit Resets", "logical_unit_resets"),
    ("Host Resets", "host_resets"),
    ("SCSI command aborts", "scsi_command_aborts"),
];

fn number(text: &str) -> Option<u64> {
    let text = text.trim_ascii();
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn flag(text: &str) -> Option<bool> {
    match text.trim_ascii() {
        "true" => Some(true),
        "false" => Some(false),
        text => match number(text) {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        },
    }
}

fn maintenance(sys: &Sysfs, controller: &Path) -> Result<Value, String> {
    let read = |name: &str| sys.attribute(&controller.join(name));
    let value = |name| read(name).map(|value| value.as_deref().and_then(number));
    let boolean = |name| read(name).map(|value| value.as_deref().and_then(flag));

    let buffer_type_code = value("device_descriptor/wb_type")?;
    let buffer_type = match buffer_type_code {
        Some(0) => "dedicated",
        Some(1) => "shared",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let flush_code = value("attributes/wb_flush_status")?;
    let flush_status = match flush_code {
        Some(0) => "idle",
        Some(1) => "in_progress",
        Some(2) => "stopped_prematurely",
        Some(3) => "completed",
        Some(4) => "failed",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let background_code = value("attributes/bkops_status")?;
    let background_status = match background_code {
        Some(0) => "no_operation_required",
        Some(1) => "non_critical",
        Some(2) => "performance_impact",
        Some(3) => "critical",
        Some(_) => "reserved_code",
        None => "unavailable",
    };
    let deciles_as_percent = |value: u64| (value <= 10).then(|| value * 10);

    Ok(json!({
        "write_booster": {
            "supported_by_host_device_pair": boolean("capabilities/write_booster")?,
            "kernel_enabled": boolean("wb_on")?,
            "device_enabled": boolean("flags/wb_enable")?,
            "buffer_type_code": buffer_type_code,
            "buffer_type": buffer_type,
            "shared_buffer_allocation_units": value("device_descriptor/wb_shared_alloc_units")?,
            "current_buffer_allocation_units": value("attributes/wb_cur_buf")?,
            "available_buffer_percent": value("attributes/wb_avail_buf")?.and_then(deciles_as_percent),
            "flush_threshold_percent": value("wb_flush_threshold")?.and_then(deciles_as_percent),
            "kernel_flush_enabled": boolean("enable_wb_buf_flush")?,
            "device_flush_enabled": boolean("flags/wb_flush_en")?,
            "device_flush_during_hibern8": boolean("flags/wb_flush_during_h8")?,
            "flush_status_code": flush_code,
            "flush_status": flush_status,
        },
        "background_operations": {
            "device_enabled": boolean("flags/bkops_enable")?,
            "status_code": background_code,
            "status": background_status,
        },
        "auto_hibern8_us": value("auto_hibern8")?,
    }))
}

pub(crate) fn wear(code: Option<u64>) -> Value {
    let used_percent_range = match code {
        Some(value @ 1..=10) => Some([(value - 1) * 10, value * 10]),
        _ => None,
    };
    let status = match code {
        None | Some(0) => "unavailable",
        Some(1..=10) => "estimated_range",
        Some(11) => "exceeded_estimated_lifetime",
        Some(_) => "reserved_code",
    };
    json!({"code":code, "status":status, "used_percent_range":used_percent_range})
}

pub(crate) fn pre_eol(code: Option<u64>) -> Value {
    let status = match code {
        None | Some(0) => "unavailable",
        Some(1) => "normal",
        Some(2) => "warning",
        Some(3) => "urgent",
        Some(_) => "reserved_code",
    };
    json!({"code":code, "status":status})
}

fn counters(stats: Option<&str>) -> Map<String, Value> {
    let values = stats.unwrap_or_default().lines();
    COUNTERS.iter().map(|(label, key)| {
        let mut matched = values.clone().filter_map(|line| {
            let (name, count) = line.split_once(':')?;
            (name.trim_ascii() == *label).then_some(count)
        });
        let value = matched.next().and_then(|count| count.trim_ascii().parse::<u64>().ok());
        let value = match matched.next() {
            Some(_) => None,
            None => value,
        };
        ((*key).into(), json!(value))
    }).collect()
}

struct Controller {
    name: String,
    binding: PathBuf,
    path: PathBuf,
}

pub(crate) fn controller_name(name: &str) -> bool {
    name.split_once('.').is_some_and(|(address, suffix)| {
        matches!(suffix, "ufs" | "ufshc") && !address.is_empty()
            && address.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

fn controllers(sys: &Sysfs) -> Result<Vec<Controller>, String> {
    let devices = sys.root().join("sys/devices");
    let mut controllers = Vec::new();
    for binding in sys.entries(&sys.root().join(DRIVER))? {
        let Some(name) = binding.file_name().and_then(|name| name.to_str()) else { continue };
        if !controller_name(name) { continue; }
        let Some(path) = sys.resolve(&binding).filter(|path| path.starts_with(&devices)) else {
            continue;
        };
        controllers.push(Controller { name: name.to_owned(), binding, path });
    }
    Ok(controllers)
}

fn driver_events(sys: &Sysfs, name: &str) -> Result<Map<String, Value>, String> {
    let stats_path = sys.root().join("sys/kernel/debug/ufshcd").join(name).join("stats");
    let stats = match sys.resolve(&stats_path).filter(|resolved| resolved == &stats_path) {
        Some(path) => sys.attribute(&path)?,
        None => None,
    };
    Ok(counters(stats.as_deref()))
}

pub fn health(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let mut result = Vec::new();
    for Controller { name, path, .. } in controllers(&sys)? {
        let field = |name| sys.attribute(&path.join(name)).map(|value| value.as_deref().and_then(number));
        let eol = field("health_descriptor/eol_info")?;
        let events = driver_events(&sys, &name)?;
        let availability = if events.values().all(Value::is_null) {
            "unavailable"
        } else if events.values().any(Value::is_null) {
            "partial"
        } else {
            "available"
        };
        result.push(json!({
            "controller":name,
            "pre_eol":pre_eol(eol),
            "device_type_a":wear(field("health_descriptor/life_time_estimation_a")?),
            "device_type_b":wear(field("health_descriptor/life_time_estimation_b")?),
            "write_booster":wear(field("attributes/wb_life_time_est")?),
            "maintenance":maintenance(&sys, &path)?,
            "critical_health_events":field("critical_health")?,
            "uic_link_error_count":field("uic_link_error_count")?,
            "driver_events":{"availability":availability,"unit":DRIVER_EVENT_UNIT,"counts":events},
        }));
    }
    Ok(json!({"schema":HEALTH_SCHEMA,"read_only":true,"controllers":result}))
}

struct PinnedController {
    controller: Controller,
    binding: File,
    device: File,
}

fn same_entry(held: &File, path: &Path) -> bool {
    matches!((held.metadata(), fs::symlink_metadata(path)),
        (Ok(held), Ok(current)) if (held.dev(), held.ino()) == (current.dev(), current.ino()))
}

impl PinnedController {
    fn open(controller: Controller) -> Result<Self, String> {
        // Keep the driver link as well as the device. A driver rebind can reuse the device name.
        let binding = OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&controller.binding).map_err(|_| BINDING_CHANGED)?;
        if !binding.metadata().is_ok_and(|metadata| metadata.is_symlink()) {
            return Err(BINDING_CHANGED.into());
        }
        let device = OpenOptions::new().read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&controller.path).map_err(|_| BINDING_CHANGED)?;
        Ok(Self { controller, binding, device })
    }

    fn stable(&self, sys: &Sysfs) -> bool {
        same_entry(&self.binding, &self.controller.binding)
            && same_entry(&self.device, &self.controller.path)
            && sys.resolve(&self.controller.binding).as_deref() == Some(self.controller.path.as_path())
    }

    fn cached_events(&self, sys: &Sysfs) -> Result<Map<String, Value>, String> {
        if !self.stable(sys) {
            return Err(BINDING_CHANGED.into());
        }
        // These readers return cached event counts. Health descriptors, UPIU attributes,
        // and power policy files belong to the separate on-demand health snapshot.
        let mut events = driver_events(sys, &self.controller.name)?;
        for (attribute, key) in [
            ("critical_health", "critical_health_events"),
            ("uic_link_error_count", "uic_link_error_count"),
        ] {
            let path = self.controller.path.join(attribute);
            let value = if sys.resolve(&path).as_deref() == Some(path.as_path()) {
                sys.attribute(&path)?.as_deref().and_then(number)
            } else {
                None
            };
            events.insert(key.into(), json!(value));
        }
        if !self.stable(sys) {
            return Err(BINDING_CHANGED.into());
        }
        Ok(events)
    }
}

#[derive(Serialize)]
struct LogicalUnit {
    capacity_bytes: Option<u64>,
    logical_block_bytes: Option<u64>,
}

fn storage_attribute(sys: &Sysfs, parent: &Path, name: &str) -> Option<u64> {
    let attribute = parent.join(name);
    if sys.resolve(&attribute).as_ref() != Some(&attribute) { return None; }
    sys.attribute(&attribute).ok().flatten().as_deref().and_then(number)
}

fn logical_unit(sys: &Sysfs, disk: &Path) -> Option<LogicalUnit> {
    let block = disk.parent()?;
    if block.file_name()? != "block" { return None; }
    let scsi = block.parent()?;
    let device_type = sys.resolve(&disk.join("device")).filter(|parent| parent == scsi)
        .and_then(|device| storage_attribute(sys, &device, "type"));
    match device_type {
        Some(0) => (),
        // A block node that cannot be classified leaves the aggregate unknown.
        None => return Some(LogicalUnit { capacity_bytes: None, logical_block_bytes: None }),
        Some(_) => return None,
    }
    let logical_block_bytes = storage_attribute(sys, disk, "queue/logical_block_size")
        .filter(|size| *size >= KERNEL_SECTOR_BYTES && size.is_power_of_two());
    // The size attribute counts 512-byte kernel sectors regardless of logical block size.
    let capacity_bytes = storage_attribute(sys, disk, "size").filter(|size| *size != 0)
        .and_then(|size| size.checked_mul(KERNEL_SECTOR_BYTES))
        .filter(|&bytes| logical_block_bytes.is_none_or(|block| bytes % block == 0));
    Some(LogicalUnit { capacity_bytes, logical_block_bytes })
}

fn storage_snapshot(sys: &Sysfs) -> Result<(Vec<LogicalUnit>, Option<u64>), &'static str> {
    let mut controllers = controllers(sys).map_err(|_| "unavailable")?;
    let controller = match controllers.len() {
        0 => return Err("unavailable"),
        1 => PinnedController::open(controllers.remove(0)).map_err(|_| "unavailable")?,
        _ => return Err("ambiguous_controller"),
    };
    let disks: BTreeSet<_> = sys.entries(&sys.root().join("sys/block")).map_err(|_| "unavailable")?
        .iter().filter_map(|entry| sys.resolve(entry))
        .filter(|target| target.starts_with(&controller.controller.path)).collect();
    let mut units: Vec<_> = disks.iter().filter_map(|disk| logical_unit(sys, disk)).collect();
    if units.is_empty() || !controller.stable(sys) { return Err("unavailable"); }
    units.sort_unstable_by_key(|unit| std::cmp::Reverse((unit.capacity_bytes, unit.logical_block_bytes)));
    let total = units.iter().try_fold(0_u64, |sum, unit| sum.checked_add(unit.capacity_bytes?));
    Ok((units, total))
}

pub(crate) fn storage_capacity(sys: &Sysfs) -> Value {
    match storage_snapshot(sys) {
        Ok((units, total)) => {
            let complete = total.is_some() && units.iter().all(|unit| unit.logical_block_bytes.is_some());
            json!({"status":if complete { "available" } else { "partial" }, "technology":"ufs",
                "kernel_addressable_bytes":total, "logical_units":units})
        }
        Err(status) => json!({"status":status, "technology":(status == "ambiguous_controller").then_some("ufs"),
            "kernel_addressable_bytes":null, "logical_units":[]}),
    }
}

fn event_delta(name: &str, before: Map<String, Value>, after: &Map<String, Value>) -> Value {
    let mut deltas = Map::new();
    let mut unavailable = Vec::new();
    let mut decreased = Vec::new();
    for (counter, before) in before {
        let delta = match (before.as_u64(), after.get(&counter).and_then(Value::as_u64)) {
            (Some(previous), Some(current)) => {
                let delta = current.checked_sub(previous);
                if delta.is_none() {
                    decreased.push(counter.clone());
                }
                delta
            }
            _ => {
                unavailable.push(counter.clone());
                None
            }
        };
        deltas.insert(counter, json!(delta));
    }
    json!({"controller":name, "delta_events":deltas,
        "unavailable_counters":unavailable, "decreased_counters":decreased})
}

fn sample_with(root: &Path, interval: u32, wait: impl FnOnce(Duration)) -> Result<Value, String> {
    if !(100..=5000).contains(&interval) {
        return Err("Choose a UFS sampling interval of 100 through 5000 milliseconds".into());
    }
    let sys = Sysfs::new(root)?;
    let controllers = controllers(&sys)?.into_iter().map(PinnedController::open)
        .collect::<Result<Vec<_>, _>>()?;
    if controllers.is_empty() {
        return Err("No Qualcomm UFS controllers are available for sampling".into());
    }
    let started = Instant::now();
    let before = controllers.iter().map(|controller| controller.cached_events(&sys))
        .collect::<Result<Vec<_>, _>>()?;
    wait(Duration::from_millis(interval.into()));
    let comparisons = controllers.iter().zip(before).map(|(controller, before)| {
        controller.cached_events(&sys).map(|after| event_delta(&controller.controller.name, before, &after))
    }).collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"schema":"org.uke.control.hardware.ufs-events.sample.v1", "read_only":true,
        "requested_interval_ms":interval, "elapsed_ms":started.elapsed().as_millis(),
        "controllers":comparisons}))
}

pub fn sample(root: &Path, interval: u32) -> Result<Value, String> {
    sample_with(root, interval, std::thread::sleep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Fixture {
        root: PathBuf,
        controller: PathBuf,
        binding: PathBuf,
        stats: PathBuf,
    }

    impl Fixture {
        fn new(case: &str) -> Self {
            let root = std::env::temp_dir().join(format!("uke-ufs-counter-{}-{case}", std::process::id()));
            let name = "1d84000.ufshc";
            let controller = root.join("sys/devices/platform").join(name);
            let binding = root.join(DRIVER).join(name);
            let stats = root.join("sys/kernel/debug/ufshcd").join(name).join("stats");
            fs::create_dir(&root).unwrap();
            fs::create_dir_all(&controller).unwrap();
            fs::create_dir_all(binding.parent().unwrap()).unwrap();
            fs::create_dir_all(stats.parent().unwrap()).unwrap();
            symlink(&controller, &binding).unwrap();
            Self { root, controller, binding, stats }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
    }

    #[test]
    fn storage_capacity_counts_only_verified_ufs_disks_in_kernel_sector_units() {
        let f = Fixture::new("storage-capacity");
        let inventory = f.root.join("sys/block");
        fs::create_dir_all(&inventory).unwrap();
        let add_disk = |parent: &Path, unit: u32, name: &str, sectors: &str| {
            let scsi = parent.join(format!("host1/target1:0:0/1:0:0:{unit}"));
            let disk = scsi.join("block").join(name);
            fs::create_dir_all(disk.join("queue")).unwrap();
            fs::write(scsi.join("type"), "0\n").unwrap();
            fs::write(disk.join("size"), sectors).unwrap();
            fs::write(disk.join("queue/logical_block_size"), "4096\n").unwrap();
            symlink(scsi, disk.join("device")).unwrap();
            symlink(&disk, inventory.join(name)).unwrap();
            disk
        };
        let disk = add_disk(&f.controller, 0, "sda", "8192\n");
        let small = add_disk(&f.controller, 1, "sdb", "2048\n");
        let external = f.root.join("sys/devices/platform/removable-usb");
        add_disk(&external, 2, "sdc", "16384\n");
        symlink(&disk, inventory.join("duplicate")).unwrap();
        fs::create_dir(disk.join("sda1")).unwrap();
        fs::write(disk.join("sda1/size"), "4096\n").unwrap();
        symlink(disk.join("sda1"), inventory.join("sda1")).unwrap();

        let sys = Sysfs::new(&f.root).unwrap();
        let available = storage_capacity(&sys);
        assert_eq!(available, json!({"status":"available", "technology":"ufs",
            "kernel_addressable_bytes":5_242_880_u64, "logical_units":[
                {"capacity_bytes":4_194_304_u64,"logical_block_bytes":4096},
                {"capacity_bytes":1_048_576_u64,"logical_block_bytes":4096},
            ]}));
        assert!(!available.to_string().contains("sda"));
        assert!(!available.to_string().contains("1d84000"));

        fs::write(small.join("size"), "18446744073709551615\n").unwrap();
        let partial = storage_capacity(&sys);
        assert_eq!(partial["status"], "partial");
        assert!(partial["kernel_addressable_bytes"].is_null());
        assert!(partial["logical_units"][1]["capacity_bytes"].is_null());

        let other = f.root.join("sys/devices/platform/2d84000.ufshc");
        fs::create_dir(&other).unwrap();
        symlink(&other, f.root.join(DRIVER).join("2d84000.ufshc")).unwrap();
        assert_eq!(storage_capacity(&sys)["status"], "ambiguous_controller");
    }

    #[test]
    fn ufs_distinguishes_wear_ranges_missing_values_and_zero_errors() {
        assert_eq!(wear(number("0x00000001"))["used_percent_range"], json!([0, 10]));
        assert_eq!(wear(number("0x0a"))["used_percent_range"], json!([90, 100]));
        assert_eq!(wear(number("0x0b"))["status"], "exceeded_estimated_lifetime");
        assert_eq!(wear(Some(0))["status"], "unavailable");
        assert_eq!(wear(Some(255))["status"], "reserved_code");
        let events = counters(Some("Data Link Layer errors: 0\nPM Suspend errors : 3\nHost Resets: 2\nHost Resets: 8\n"));
        assert_eq!(events["data_link"], 0);
        assert_eq!(events["suspend"], 3);
        assert!(events["host_resets"].is_null());
        assert!(events["transport"].is_null());
    }

    #[test]
    fn sample_keeps_zero_unavailable_and_decreased_counters_distinct() {
        let f = Fixture::new("deltas");
        let uic = f.controller.join("uic_link_error_count");
        let critical = f.controller.join("critical_health");
        fs::write(&uic, "6\n").unwrap();
        fs::write(&critical, "0\n").unwrap();
        fs::write(&f.stats, "Data Link Layer errors: 1\nHost Resets: 9\nNetwork Layer errors: 5\n").unwrap();
        let observed = sample_with(&f.root, 100, |duration| {
            assert_eq!(duration, Duration::from_millis(100));
            fs::write(&uic, "8\n").unwrap();
            fs::write(&f.stats, "Data Link Layer errors: 3\nHost Resets: 0\n").unwrap();
        }).unwrap();
        let sample = &observed["controllers"][0];
        assert_eq!(observed["schema"], "org.uke.control.hardware.ufs-events.sample.v1");
        assert_eq!(sample["controller"], "1d84000.ufshc");
        assert_eq!(sample["delta_events"]["data_link"], 2);
        assert_eq!(sample["delta_events"]["uic_link_error_count"], 2);
        assert_eq!(sample["delta_events"]["critical_health_events"], 0);
        assert!(sample["delta_events"]["host_resets"].is_null());
        assert!(sample["delta_events"]["network"].is_null());
        assert_eq!(sample["decreased_counters"], json!(["host_resets"]));
        assert!(sample["unavailable_counters"].as_array().unwrap().contains(&json!("network")));
        assert!(sample.get("maintenance").is_none());
    }

    #[test]
    fn sample_refuses_binding_replacement_and_invalid_intervals() {
        let f = Fixture::new("rebind");
        assert!(sample_with(&f.root, 99, |_| panic!("invalid interval must not wait")).is_err());
        assert!(sample_with(&f.root, 5001, |_| panic!("invalid interval must not wait")).is_err());
        let error = sample_with(&f.root, 100, |_| {
            fs::remove_file(&f.binding).unwrap();
            symlink(&f.controller, &f.binding).unwrap();
        }).unwrap_err();
        assert_eq!(error, BINDING_CHANGED);
    }

    #[test]
    fn sample_refuses_counter_symlinks_and_reports_missing_sources() {
        let f = Fixture::new("sources");
        let descriptor = f.controller.join("health_descriptor");
        fs::create_dir(&descriptor).unwrap();
        fs::write(descriptor.join("eol_info"), "1\n").unwrap();
        symlink(descriptor.join("eol_info"), f.controller.join("critical_health")).unwrap();
        let observed = sample_with(&f.root, 100, |_| {}).unwrap();
        let readings = &observed["controllers"][0];
        assert!(readings["delta_events"]["critical_health_events"].is_null());
        assert_eq!(readings["unavailable_counters"].as_array().unwrap().len(), COUNTERS.len() + 2);
        fs::remove_file(&f.binding).unwrap();
        assert!(sample_with(&f.root, 100, |_| panic!("no controller must not wait")).is_err());
    }
}
