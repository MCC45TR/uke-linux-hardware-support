// SPDX-License-Identifier: MIT

use super::graphics;
use crate::state;
use serde_json::{json, Value};
use std::ffi::CStr;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const USB_SCHEMA: &str = "org.uke.control.usb.v1";
const COMPRESSION_SCHEMA: &str = "org.uke.control.display.compression.v1";
const MAX_OBJECTS: usize = 256;

struct Report {
    partial: bool,
    graphics: Option<Value>,
    topology: Option<Value>,
    compression: Option<Value>,
}

fn read_member(directory: &File, member: &CStr, limit: u64) -> Option<Value> {
    // O_PATH lets us reject non-regular files before opening them for reading.
    let fd = unsafe {
        libc::openat(directory.as_raw_fd(), member.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC)
    };
    if fd < 0 {
        return None;
    }
    // The descriptor is owned by this function and stays open until the read finishes.
    let member = unsafe { File::from_raw_fd(fd) };
    let metadata = member.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let file = File::open(format!("/proc/self/fd/{}", member.as_raw_fd())).ok()?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    state::strict_json(&bytes, 16).ok()
}

impl Report {
    fn read(path: &Path) -> Result<Self, &'static str> {
        // Normalizing redundant separators keeps O_NOFOLLOW effective on the last component.
        let path: PathBuf = path.components().collect();
        let directory = OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| "cannot open report directory")?;
        let receipt = read_member(&directory, c"collection-state.json", 4096)
            .filter(|value| value["complete"].as_bool() == Some(true))
            .ok_or("report collection is incomplete or its receipt is unreadable")?;
        let partial = receipt["partial"].as_bool().ok_or("report receipt has no partial status")?;
        let graphics = read_member(&directory, c"graphics-stack.json", 64 * 1024)
            .filter(|value| value["available"].as_bool() == Some(true) && value["source"] == graphics::SOURCE);
        let topology = read_member(&directory, c"usb-topology.json", 1024 * 1024)
            .filter(|value| value["schema"] == USB_SCHEMA);
        let compression = read_member(&directory, c"display-compression.json", 64 * 1024)
            .filter(|value| value["schema"] == COMPRESSION_SCHEMA && value["control_available"].as_bool() == Some(true));
        Ok(Self { partial, graphics, topology, compression })
    }

    fn objects(&self, category: &str) -> Option<&[Value]> {
        let entries = self.topology.as_ref()?.get(category)?.as_array()?;
        (entries.len() <= MAX_OBJECTS && entries.iter().all(Value::is_object)).then_some(entries)
    }

    fn observed(&self) -> [(&'static str, Value); 13] {
        let graphic = |field: &str| self.graphics.as_ref().and_then(|value| value.get(field));
        let version = |field| graphic(field).and_then(Value::as_str).and_then(graphics::version);
        let driver = graphic("driver").and_then(Value::as_str)
            .filter(|driver| graphics::DRIVERS.iter().any(|(_, id, _)| id == driver));
        let software = graphic("software_rendering").and_then(Value::as_bool);
        let count = |category| self.objects(category).map(<[Value]>::len);
        let network = self.objects("usb_network");
        let displays = self.objects("displays").and_then(connected_displays);
        let policy = self.compression.as_ref().and_then(|value| value["policy"].as_str())
            .filter(|policy| matches!(*policy, "off" | "on" | "auto"));
        let dsc = self.compression.as_ref().and_then(|value| value["dsc_active"].as_bool());
        [
            ("kwin_version", json!(version("kwin_version"))),
            ("mesa_version", json!(version("mesa_version"))),
            ("graphics_driver", json!(driver)),
            ("software_rendering", json!(software)),
            ("type_c_ports", json!(count("typec"))),
            ("usb_device_entries", json!(count("usb_devices"))),
            ("usb_interface_entries", json!(count("usb_interfaces"))),
            ("usb_network_interfaces", json!(network.map(<[Value]>::len))),
            ("usb_network_rx_errors", json!(network.and_then(|entries| counter_total(entries, "statistics/rx_errors")))),
            ("usb_network_tx_errors", json!(network.and_then(|entries| counter_total(entries, "statistics/tx_errors")))),
            ("connected_external_displays", json!(displays)),
            ("display_compression_policy", json!(policy)),
            ("display_stream_compression_active", json!(dsc)),
        ]
    }
}

fn connected_displays(entries: &[Value]) -> Option<usize> {
    let mut connected = 0;
    for entry in entries {
        match entry["status"].as_str()? {
            "connected" => connected += 1,
            "disconnected" => {}
            _ => return None,
        }
    }
    Some(connected)
}

fn counter_total(entries: &[Value], name: &str) -> Option<u64> {
    if entries.is_empty() {
        return None;
    }
    entries.iter().try_fold(0_u64, |total, entry| {
        let value = entry[name].as_str()?;
        if !(1..=20).contains(&value.len()) || !value.bytes().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        total.checked_add(value.parse().ok()?)
    })
}

pub(super) fn compare(before: &Path, after: &Path) -> Result<Value, String> {
    let before = Report::read(before).map_err(|error| format!("Before report: {error}"))?;
    let after = Report::read(after).map_err(|error| format!("After report: {error}"))?;
    let mut changes = Vec::new();
    let mut unchanged = Vec::new();
    let mut unavailable = Vec::new();
    for ((field, before), (_, after)) in before.observed().into_iter().zip(after.observed()) {
        if before.is_null() || after.is_null() {
            unavailable.push(json!({"field": field, "before": before, "after": after}));
        } else if before != after {
            changes.push(json!({"field": field, "before": before, "after": after}));
        } else {
            unchanged.push(field);
        }
    }
    Ok(json!({"schema":"org.uke.control.report.compare.v1", "before_partial":before.partial,
        "after_partial":after.partial, "changes":changes, "unchanged_fields":unchanged,
        "unavailable_fields":unavailable, "usb_network_counters":"reported snapshot totals"}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_topology_and_declines_unreadable_or_overflowing_counts() {
        assert_eq!(connected_displays(&[json!({"status":"connected"}), json!({"status":"disconnected"})]), Some(1));
        assert_eq!(connected_displays(&[json!({"status":"unknown"})]), None);
        assert_eq!(counter_total(&[], "rx"), None);
        assert_eq!(counter_total(&[json!({"rx":"2"}), json!({"rx":"14"})], "rx"), Some(16));
        assert_eq!(counter_total(&[json!({"rx":"2"}), json!({"rx":"-1"})], "rx"), None);
        assert_eq!(counter_total(&[json!({"rx": u64::MAX.to_string()}), json!({"rx":"1"})], "rx"), None);
        let report = Report { partial: false, graphics: None,
            topology: Some(json!({"usb_devices":vec![json!({}); MAX_OBJECTS + 1]})), compression: None };
        assert!(report.objects("usb_devices").is_none());
    }
}
