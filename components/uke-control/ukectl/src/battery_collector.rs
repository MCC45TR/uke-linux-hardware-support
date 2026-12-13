// SPDX-License-Identifier: MIT

mod entry;
mod fuel_gauge;
mod report;
mod service;
mod sysfs;

pub use entry::run;

use self::sysfs::Reading;
use crate::battery_model::profile::{resolve_profile, IdentityContext};
use crate::battery_provider::verified_provider;
use crate::battery_model::session::ModelSession;
use crate::battery_model::{Observation, Qualification};
use serde_json::{json, Value};
use std::ffi::CStr;
use std::io;
use std::path::Path;

pub fn read_fuel_gauge() -> io::Result<Value> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "battery gauge requires root"));
    }
    fuel_gauge::snapshot(Path::new("/sys"))
}

#[derive(Clone, Copy)]
pub(crate) struct Field {
    pub(crate) supply: &'static str,
    pub(crate) name: &'static str,
    pub(crate) unit: &'static str,
    pub(crate) numeric: bool,
}

macro_rules! field {
    ($supply:literal, $name:literal, $unit:literal, $numeric:literal) => {
        Field { supply: $supply, name: $name, unit: $unit, numeric: $numeric }
    };
}

pub(crate) const FIELDS: &[Field] = &[
    field!("battery", "manufacturer", "text", false),
    field!("battery", "model_name", "text", false),
    field!("battery", "status", "enum", false),
    field!("battery", "health", "enum", false),
    field!("battery", "present", "boolean", true),
    field!("battery", "capacity", "percent", true),
    field!("battery", "voltage_now", "uV", true),
    field!("battery", "voltage_ocv", "uV", true),
    field!("battery", "current_now", "uA_positive_into_battery", true),
    field!("battery", "power_now", "uW_positive_into_battery", true),
    field!("battery", "current_avg", "uA_basis_unqualified", true),
    field!("battery", "power_avg", "uW_basis_unqualified", true),
    field!("battery", "energy_now", "uWh_basis_unqualified", true),
    field!("battery", "temp", "deciC", true),
    field!("battery", "charge_counter", "uAh_relative_semantics_unqualified", true),
    field!("battery", "charge_full", "uAh_basis_unqualified", true),
    field!("battery", "charge_full_design", "uAh_basis_unqualified", true),
    field!("battery", "cycle_count", "cycles_semantics_unqualified", true),
    field!("battery", "state_of_health", "percent_vendor", true),
    field!("battery", "internal_resistance", "uOhm_basis_unqualified", true),
    field!("battery", "time_to_full_avg", "s_firmware_unqualified", true),
    field!("battery", "time_to_empty_avg", "s_firmware_unqualified", true),
    field!("usb", "online", "boolean", true),
    field!("usb", "usb_type", "enum", false),
    field!("usb", "voltage_now", "uV", true),
    field!("usb", "current_now", "uA", true),
    field!("usb", "current_max", "uA_advertised", true),
    field!("usb", "input_current_limit", "uA_reported_limit", true),
    field!("usb", "temp", "deciC_sensor_location_unqualified", true),
];

fn in_range(field: &Field, reading: &Reading) -> bool {
    if !field.numeric {
        return (1..=128).contains(&reading.text.len());
    }
    let Some(value) = reading.number else { return false; };
    let fits_i32 = i32::try_from(value).is_ok();
    match field.name {
        "capacity" | "state_of_health" => (0..=100).contains(&value),
        "present" | "online" => matches!(value, 0 | 1),
        "current_now" | "current_avg" | "charge_counter" | "power_now" | "power_avg" => fits_i32,
        "input_current_limit" | "cycle_count" => value >= 0 && fits_i32,
        "temp" => value > i64::from(i32::MIN) && value < i64::from(i32::MAX),
        _ => value > 0 && fits_i32,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Epoch {
    pub(crate) generation: u32,
    pub(crate) firmware: u32,
    pub(crate) source: u32,
    pub(crate) instance: u64,
    pub(crate) up: bool,
    pub(crate) desynced: bool,
    pub(crate) suspended: bool,
    pub(crate) removing: bool,
}

impl Epoch {
    pub(crate) fn parse(text: &[u8]) -> Option<Self> {
        let mut fields = std::str::from_utf8(text).ok()?.split_ascii_whitespace();
        if fields.next()?.parse::<u32>().ok()? != 1 {
            return None;
        }
        let generation = fields.next()?.parse().ok()?;
        let firmware = fields.next()?.parse().ok()?;
        let source = fields.next()?.parse().ok()?;
        let flag = |value: &str| match value.parse::<u32>().ok()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        let up = flag(fields.next()?)?;
        let desynced = flag(fields.next()?)?;
        let suspended = flag(fields.next()?)?;
        let removing = flag(fields.next()?)?;
        let _: i32 = fields.next()?.parse().ok()?;
        let _: u32 = fields.next()?.parse().ok()?;
        let _: u64 = fields.next()?.parse().ok()?;
        let instance = fields.next()?.parse().ok()?;
        if fields.next().is_some() {
            return None;
        }
        Some(Epoch { generation, firmware, source, instance, up, desynced, suspended, removing })
    }
}

fn parse_epoch(reading: &Reading) -> Option<Epoch> {
    if reading.error == 0 { Epoch::parse(&reading.text) } else { None }
}

pub(crate) fn capabilities() -> Value {
    json!({
        "schema_version": 1, "read_only": true, "physical_qualification": false,
        "battery_setters": false, "high_power_control": false, "pd_negotiator": false,
        "pps": false, "epr": false, "hold": false, "charge_threshold": false,
        "factory_writes": false, "raw_property_api": false, "model_qualification_in_snapshot": true,
        "model_identity_assurance": "operator_attestation_required", "automatic_transport_recovery": false,
    })
}

fn wall_time_utc() -> String {
    let mut calendar = std::mem::MaybeUninit::<libc::tm>::zeroed();
    let timestamp = unsafe { libc::time(std::ptr::null_mut()) };
    let calendar = unsafe { libc::gmtime_r(&timestamp, calendar.as_mut_ptr()) };
    if calendar.is_null() { return String::new(); }
    let mut output = [0u8; 32];
    let length = unsafe { libc::strftime(output.as_mut_ptr().cast(), output.len(), c"%Y-%m-%dT%H:%M:%SZ".as_ptr(), calendar) };
    String::from_utf8_lossy(&output[..length]).into_owned()
}

fn kernel_release() -> Option<String> {
    let mut kernel = std::mem::MaybeUninit::<libc::utsname>::zeroed();
    if unsafe { libc::uname(kernel.as_mut_ptr()) } != 0 {
        return None;
    }
    let kernel = unsafe { kernel.assume_init() };
    Some(unsafe { CStr::from_ptr(kernel.release.as_ptr()) }.to_string_lossy().into_owned())
}

fn transport_refusal(epoch: Option<Epoch>) -> Option<&'static str> {
    match epoch {
        None => Some("diagnostics_unavailable"),
        Some(epoch) if epoch.desynced => Some("cold_boot_required"),
        Some(epoch) if epoch.removing => Some("provider_removing"),
        Some(epoch) if epoch.suspended => Some("provider_suspended"),
        Some(epoch) if !epoch.up => Some("service_down"),
        _ => None,
    }
}

pub(crate) fn collect(sysfs_root: &Path, models: &mut ModelSession, inventory_only: bool) -> io::Result<Value> {
    let start = sysfs::now(libc::CLOCK_BOOTTIME);
    let deadline = sysfs::now(libc::CLOCK_MONOTONIC).saturating_add(30_000_000_000);
    let wall = wall_time_utc();
    let root = sysfs_root.canonicalize()?;
    let battery = root.join("class/power_supply/qcom-battmgr-bat");
    let usb = root.join("class/power_supply/qcom-battmgr-usb");
    let battery_provider = verified_provider(&battery, &root);
    let usb_provider = verified_provider(&usb, &root);
    let compatible = sysfs::read_field(&root.join("firmware/devicetree/base/compatible"), deadline)?;
    let uke = compatible.text.split(|byte| *byte == 0).any(|name| name == b"xiaomi,uke");
    let fixture = root != Path::new("/sys");
    let provider = battery_provider.as_ref().filter(|provider| {
        uke && usb_provider.as_ref() == Some(*provider) && provider.starts_with(&root)
    });
    let verified = provider.is_some();
    let kernel_release = kernel_release();
    let mut report = json!({
        "schema_version": 1, "kind": "uke_battery_snapshot", "origin": if fixture { "fixture" } else { "linux_power_supply" },
        "receipt_boottime_ns": start, "wall_time_utc": wall, "firmware_sample_time_known": false, "cache_age_ms": null,
        "provider_verified": verified, "capabilities": capabilities(), "kernel_release": kernel_release,
    });
    let Some(provider) = provider.filter(|_| !inventory_only) else {
        models.observe(&Observation::default(), &Qualification::default());
        report["status"] = json!(if verified { "inventory_only" } else { "provider_unverified" });
        return Ok(report);
    };
    let epoch_path = provider.join("uke_battmgr_state");
    let first = parse_epoch(&sysfs::read_field(&epoch_path, deadline)?);
    if let Some(reason) = transport_refusal(first) {
        models.observe(&Observation::default(), &Qualification::default());
        report["status"] = json!("transport_quiesced");
        report["snapshot_coherent"] = json!(false);
        report["fields"] = json!({});
        report["recovery"] = json!(reason);
        report["automatic_reset"] = json!(false);
        report["physical_charge_stopped"] = Value::Null;
        return Ok(report);
    }
    let readings = FIELDS.iter().map(|field| {
        let supply = if field.supply == "battery" { &battery } else { &usb };
        sysfs::read_field(&supply.join(field.name), deadline)
    }).collect::<io::Result<Vec<_>>>()?;
    let last = parse_epoch(&sysfs::read_field(&epoch_path, deadline)?);
    let end = sysfs::now(libc::CLOCK_BOOTTIME);
    let coherent = first == last && last.is_some_and(|epoch| epoch.instance != 0)
        && verified_provider(&battery, &root).as_ref() == Some(provider)
        && verified_provider(&usb, &root) == usb_provider
        && end.checked_sub(start).is_some_and(|elapsed| elapsed <= 5_000_000_000);
    report["status"] = json!(if coherent { "source_unqualified" } else { "snapshot_invalid" });
    report["snapshot_coherent"] = json!(coherent);
    report["generation"] = json!(last.map(|epoch| epoch.generation));
    report["firmware_generation"] = json!(last.map(|epoch| epoch.firmware));
    report["source_event_generation"] = json!(last.map(|epoch| epoch.source));
    report["driver_instance_boottime_ns"] = json!(last.map(|epoch| epoch.instance));
    for name in ["attach_generation", "protocol", "contract", "cable_identity"] {
        report[name] = Value::Null;
    }
    let mut measurements = report::Measurements::project(readings, coherent, last, end, sysfs::now(libc::CLOCK_MONOTONIC));
    let identity_time = sysfs::now(libc::CLOCK_BOOTTIME);
    let boot = if fixture {
        String::new()
    } else {
        let boot = sysfs::read_field(Path::new("/proc/sys/kernel/random/boot_id"), deadline)?;
        if boot.error == 0 { String::from_utf8(boot.text).unwrap_or_default() } else { String::new() }
    };
    let identity = IdentityContext {
        fixture, provider_verified: coherent, kernel_release: kernel_release.as_deref().unwrap_or_default(),
        boot_id: &boot, driver_instance_ns: last.map_or(0, |epoch| epoch.instance),
        firmware_generation: last.map_or(0, |epoch| epoch.firmware), boottime_ns: identity_time,
    };
    let profile = resolve_profile(&identity, Path::new("/usr/share/uke-battery/model-profile.json"),
        Path::new("/run/uke-battery/identity.json"), 0);
    measurements.sample.battery_id.clone_from(&profile.battery_id);
    measurements.sample.boot_id = boot;
    let derived = models.observe(&measurements.sample, &profile.qualification);
    report["fields"] = Value::Object(std::mem::take(&mut measurements.fields));
    report::append_observation(&mut report, &measurements, &profile, &derived, end);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_model::checkpoint::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn preserves_reported_field_order_units_and_range_boundaries() {
        let field = |supply, name| FIELDS.iter().find(|field| field.supply == supply && field.name == name).unwrap();
        let check = |name, number| in_range(field("battery", name), &Reading { number: Some(number), ..Reading::default() });
        assert_eq!(FIELDS.len(), 29);
        assert_eq!(FIELDS[0].name, "manufacturer");
        assert_eq!(FIELDS[28].unit, "deciC_sensor_location_unqualified");
        assert!(check("capacity", 0) && check("capacity", 100) && !check("capacity", 101));
        assert!(check("present", 1) && !check("present", 2));
        assert!(check("current_now", i32::MIN.into()) && !check("current_now", i64::from(i32::MAX) + 1));
        assert!(check("temp", -500) && !check("temp", i32::MIN.into()));
        assert!(check("cycle_count", 0) && !check("cycle_count", -1));
        assert!(!check("charge_full", 0));
        let text = Reading { text: vec![b'x'; 128], ..Reading::default() };
        assert!(in_range(field("battery", "model_name"), &text));
    }

    #[test]
    fn decodes_only_complete_valid_kernel_epoch_rows() {
        let parse = |text: &[u8]| parse_epoch(&Reading { text: text.to_vec(), ..Reading::default() });
        let epoch = parse(b"1 27 4 9 1 0 0 0 -5 0 45 51").unwrap();
        assert_eq!((epoch.generation, epoch.firmware, epoch.source, epoch.instance), (27, 4, 9, 51));
        assert!(epoch.up && !epoch.desynced && !epoch.suspended && !epoch.removing);
        assert!(parse(b"1 27 4 9 2 0 0 0 -5 0 45 51").is_none());
        assert!(parse(b"1 27 4 9 1 0 0 0 -5 0 45").is_none());
        assert!(parse(b"1 27 4 9 1 0 0 0 -5 0 45 51 52").is_none());
        assert!(parse(b"2 27 4 9 1 0 0 0 -5 0 45 51").is_none());
    }

    #[test]
    fn coherent_fixture_preserves_inventory_transport_and_read_only_report_contracts() {
        let scratch = Scratch::new();
        let root = scratch.0.join("sys");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let provider = root.join("devices/platform/pmic-glink/pmic_glink.power-supply.0");
        let battery = root.join("class/power_supply/qcom-battmgr-bat");
        let usb = root.join("class/power_supply/qcom-battmgr-usb");
        let compatible = root.join("firmware/devicetree/base");
        for path in [&driver, &provider, &battery, &usb, &compatible] {
            fs::create_dir_all(path).unwrap();
        }
        symlink(&driver, provider.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        fs::write(compatible.join("compatible"), b"xiaomi,uke\0qcom,sm7675\0").unwrap();
        let epoch = provider.join("uke_battmgr_state");
        fs::write(&epoch, b"1 27 4 9 1 0 0 0 0 0 45 51\n").unwrap();
        for (key, value) in [("status", "Discharging"), ("health", "Good"), ("manufacturer", "NVT"),
            ("present", "1"), ("capacity", "85"), ("voltage_now", "8000000"), ("current_now", "-400000"),
            ("charge_full", "8000000"), ("charge_full_design", "10000000")]
        {
            fs::write(battery.join(key), format!("{value}\n")).unwrap();
        }
        fs::write(usb.join("online"), b"1\n").unwrap();
        let mut models = ModelSession::new(None);
        let inventory = collect(&root, &mut models, true).unwrap();
        assert_eq!(inventory["status"], "inventory_only");
        assert!(inventory.get("fields").is_none());
        let report = collect(&root, &mut models, false).unwrap();
        assert_eq!(report["kind"], "uke_battery_snapshot");
        assert_eq!(report["origin"], "fixture");
        assert_eq!(report["provider_verified"], true);
        assert_eq!(report["snapshot_coherent"], true);
        assert_eq!(report["generation"], 27);
        assert_eq!(report["fields"]["battery.capacity"]["value"], 85);
        assert_eq!(report["fields"]["battery.power_avg"]["validity"], "unsupported");
        assert_eq!(report["pack_variant"]["supplier_hint"], "nvt");
        assert_eq!(report["external_power_with_negative_battery_current"], true);
        assert_eq!(report["qualification"]["controls_enabled"], false);
        assert!(report["health"]["capacity_retention_percent"].is_null());
        assert_eq!(report["health"]["reported_full_to_design_percent"].as_f64(), Some(80.0));
        assert_eq!(report["engineering"]["reported_terminal_power_uw"].as_f64(), Some(-3_200_000.0));
        fs::write(&epoch, b"1 27 4 9 1 1 0 0 0 0 45 51\n").unwrap();
        let quiesced = collect(&root, &mut models, false).unwrap();
        assert_eq!(quiesced["status"], "transport_quiesced");
        assert_eq!(quiesced["recovery"], "cold_boot_required");
        assert_eq!(quiesced["automatic_reset"], false);
        assert!(quiesced["physical_charge_stopped"].is_null());
    }
}
