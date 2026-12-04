// SPDX-License-Identifier: MIT

use crate::{bus::Bus, drm, monotonic_ns};
use serde_json::{json, Map, Value};
use std::ffi::{CStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const SERVICE: &CStr = c"org.senemos.Uke.USB1";
const OBJECT: &CStr = c"/org/senemos/Uke/USB1";
const INVENTORY_FAILED: &CStr = c"org.senemos.Uke.USB1.InventoryFailed";
const ATTRIBUTE_LIMIT: usize = 4096;
const DIRECTORY_LIMIT: usize = 128;
const INVENTORY_LIMIT: usize = 256 * 1024;
const TOO_LARGE: &str = "Inventory exceeds 256 KiB";
const GROUPS: &[(&str, &[&str])] = &[
    ("typec", &["data_role", "power_role", "vconn_source", "orientation", "power_operation_mode", "accessory_mode"]),
    ("usb_role", &["role"]),
    ("udc", &["state", "current_speed", "maximum_speed", "function"]),
    ("drm", &["status", "enabled", "modes"]),
];

fn read_attribute(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) else { return Ok(None) };
    if !file.metadata().is_ok_and(|info| info.is_file()) { return Ok(None); }
    let mut bytes = Vec::new();
    file.take(ATTRIBUTE_LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(|_| "Cannot read a class attribute")?;
    if bytes.len() > ATTRIBUTE_LIMIT { return Err("Class attribute exceeds 4096 bytes".into()); }
    bytes.truncate(bytes.iter().rposition(|byte| *byte != b'\n' && *byte != 0).map_or(0, |position| position + 1));
    Ok(Some(bytes))
}

fn class_entries(path: &Path) -> Result<Vec<PathBuf>, String> {
    let mut entries = Vec::new();
    if let Ok(iter) = fs::read_dir(path) {
        for entry in iter.map_while(Result::ok) {
            if entries.len() == DIRECTORY_LIMIT { return Err("Class inventory exceeds 128 objects".into()); }
            entries.push(entry.path());
        }
    }
    entries.sort_unstable();
    Ok(entries)
}

// The installed schema maps each non-ASCII input byte to U+00xx.
fn attribute_text(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

fn attribute(path: &Path) -> Result<Option<String>, String> {
    Ok(read_attribute(path)?.map(|bytes| attribute_text(&bytes)))
}

fn attributes(object: &Path, fields: &[&str]) -> Result<Map<String, Value>, String> {
    fields.iter().map(|&field| Ok((field.into(), json!(attribute(&object.join(field))?)))).collect()
}

fn basename(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes().rsplit(|&byte| byte == b'/').next().unwrap_or_default()
}

fn attached_driver(path: &Path) -> Option<String> {
    fs::read_link(path).ok().map(|target| attribute_text(basename(&target)))
}

fn account(size: &mut usize, value: &Value) -> Result<(), String> {
    // Bound accumulated variable records before assembling the entire snapshot.
    *size += serde_json::to_vec(value).map_err(|_| "Cannot encode USB inventory")?.len();
    if *size > INVENTORY_LIMIT { return Err(TOO_LARGE.into()); }
    Ok(())
}

fn inventory(root: &Path) -> Result<String, String> {
    let start = monotonic_ns(libc::CLOCK_BOOTTIME).map_err(|_| "Cannot read boottime")? / 1_000_000;
    let compatible = read_attribute(&root.join("sys/firmware/devicetree/base/compatible"))?.unwrap_or_default();
    let names = || compatible.split(|&byte| byte == 0);
    let uke = names().any(|name| name == b"xiaomi,uke") && names().any(|name| name == b"qcom,sm7675");
    let live = root == Path::new("/");
    let release = attribute(&root.join("proc/sys/kernel/osrelease"))?;
    let reason = attribute(&root.join("run/senemos-uke/usb-auto-state"))?;

    let mut size = 0;
    let mut classes = Map::new();
    for &(group, fields) in GROUPS {
        let mut members = Vec::new();
        for entry in class_entries(&root.join("sys/class").join(group))? {
            let name = basename(&entry);
            if group == "drm" && !name.windows(4).any(|part| part == b"-DP-") { continue; }
            let value = json!({
                "class_name": attribute_text(name), "provider": attached_driver(&entry.join("device/driver")),
                "attributes": attributes(&entry, fields)?,
            });
            account(&mut size, &value)?;
            members.push(value);
        }
        classes.insert(group.into(), Value::Array(members));
    }
    // The charging provider alone observes power-supply getters that can query firmware.
    classes.insert("power_supply".into(), json!([]));
    let mut wcd = Vec::new();
    for entry in class_entries(&root.join("sys/bus/i2c/devices"))? {
        if attached_driver(&entry.join("driver")).as_deref() != Some("wcd939x-usb-uke") { continue; }
        let value = json!({ "driver": "wcd939x-usb-uke", "cached_attributes": attributes(&entry, &["silicon_revision"])? });
        account(&mut size, &value)?;
        wcd.push(value);
    }
    let kms = if live && uke {
        Some(drm::usb_kms_snapshot(Path::new("/dev/dri"), |connector| account(&mut size, connector))?)
    } else {
        None
    };
    let finish = monotonic_ns(libc::CLOCK_BOOTTIME).map_err(|_| "Cannot read boottime")? / 1_000_000;
    let result = json!({
        "schema_id": "org.uke.usb.observation.v1", "record_kind": "class_snapshot",
        "target_identity_matches": uke, "kernel_release": release,
        "coherence": "unproven_sequential_reads", "control_authorized": false,
        "gadget_auto_reason": reason, "is_live_measurement": live,
        "power_supply_units": { "voltage_now": "uV", "current_now": "uA", "temp": "0.1C" },
        "firmware_epoch": null, "attach_generation": null, "contract_generation": null,
        "requested": null, "applied": null, "verified": null, "classes": classes,
        "power_supply_observation": "DELEGATED_TO_CHARGING_PROVIDER", "wcd": wcd, "kms": kms,
        "boottime_start_ms": start, "boottime_end_ms": finish, "dp_link_training": null,
        "allocated_dp_lanes": null, "trained_dp_lanes": null, "source_profile": null, "physical_acceptance": "NOT_RUN",
    }).to_string();
    if result.len() > INVENTORY_LIMIT { return Err(TOO_LARGE.into()); }
    Ok(result)
}

fn serve(bus: &Bus, root: &Path) -> Result<(), String> {
    bus.serve_string(SERVICE, OBJECT, c"GetState", INVENTORY_FAILED, || inventory(root)).map_err(Into::into)
}

pub fn run(args: impl IntoIterator<Item = OsString>) -> Result<(), String> {
    let args: Vec<_> = args.into_iter().collect();
    let root = match args.as_slice() {
        [argument] if argument == "--serve" => {
            let bus = Bus::open(false).ok_or("Cannot open system bus")?;
            return serve(&bus, Path::new("/"));
        }
        [] => Path::new("/"),
        [argument, root] if argument == "--root" => Path::new(root),
        _ => return Err("Usage: uke-usb-port [--root EXTRACTED_ROOT | --serve]".into()),
    };
    if !root.is_dir() { return Err("Inventory root is missing".into()); }
    writeln!(io::stdout().lock(), "{}", inventory(root)?).map_err(|_| "Cannot write USB inventory".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "runs the USB observer on a private D-Bus fixture"]
    fn usb_fixture_service() {
        let root = std::env::var_os("UKE_USB_CLASS_FIXTURE").unwrap();
        let bus = Bus::open(true).unwrap();
        serve(&bus, Path::new(&root)).unwrap();
    }
}
