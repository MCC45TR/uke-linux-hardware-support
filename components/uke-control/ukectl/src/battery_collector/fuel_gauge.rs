// SPDX-License-Identifier: MIT

use super::{parse_epoch, sysfs, transport_refusal};
use crate::battery_provider::verified_provider;
use serde_json::{json, Value};
use std::io;
use std::path::Path;

pub(super) fn snapshot(root: &Path) -> io::Result<Value> {
    let root = root.canonicalize()?;
    let began = sysfs::now(libc::CLOCK_BOOTTIME);
    let deadline = sysfs::now(libc::CLOCK_MONOTONIC).saturating_add(5_000_000_000);
    let battery = root.join("class/power_supply/qcom-battmgr-bat");
    let usb = root.join("class/power_supply/qcom-battmgr-usb");
    let compatible = sysfs::read_field(&root.join("firmware/devicetree/base/compatible"), deadline)?;
    let provider = || {
        verified_provider(&battery, &root).filter(|provider| {
            provider.starts_with(&root) && verified_provider(&usb, &root).as_ref() == Some(provider)
        })
    };
    let unavailable = |status, reason| json!({
        "schema": "org.uke.control.battery-gauge.v1", "status": status, "reason": reason,
    });
    let uke = compatible.text.split(|byte| *byte == 0).any(|name| name == b"xiaomi,uke");
    let Some(device) = provider().filter(|_| uke) else {
        return Ok(unavailable("provider_unverified", "compatible_battmgr_required"));
    };

    let state = device.join("uke_battmgr_state");
    let first = parse_epoch(&sysfs::read_field(&state, deadline)?).filter(|epoch| epoch.instance != 0);
    if let Some(reason) = transport_refusal(first) {
        return Ok(unavailable("transport_quiesced", reason));
    }
    let qmax_raw = sysfs::read_field(&device.join("uke_oem_fg1_qmax_raw"), deadline)?;
    let remaining_raw = sysfs::read_field(&device.join("uke_oem_fg1_rm_raw"), deadline)?;
    let full_raw = sysfs::read_field(&device.join("uke_oem_fg1_fcc_raw"), deadline)?;
    let counter_raw = sysfs::read_field(&battery.join("charge_counter"), deadline)?;
    let full_standard_raw = sysfs::read_field(&battery.join("charge_full"), deadline)?;
    let design_raw = sysfs::read_field(&battery.join("charge_full_design"), deadline)?;
    let last = parse_epoch(&sysfs::read_field(&state, deadline)?);
    let end = sysfs::now(libc::CLOCK_BOOTTIME);
    if first != last || provider().as_ref() != Some(&device)
        || end.checked_sub(began).is_none_or(|elapsed| elapsed > 5_000_000_000)
    {
        return Ok(unavailable("snapshot_invalid", "provider_or_transport_changed"));
    }

    let bounded = |reading: &sysfs::Reading| reading.number.filter(|&value| u32::try_from(value).is_ok());
    let field_status = |reading: &sysfs::Reading, value: Option<i64>, zero_valid: bool| match (reading.error, value) {
        (error, _) if error != 0 => reading.validity,
        (_, Some(0)) if !zero_valid => "unavailable",
        (_, Some(_)) => "ok",
        _ => "invalid",
    };
    let raw_qmax = bounded(&qmax_raw);
    let qmax = raw_qmax.filter(|&value| value != 0);
    let remaining = bounded(&remaining_raw).map(|value| value * 1000);
    let full = bounded(&full_raw).filter(|&value| value > 0).map(|value| value * 1000);
    let counter = counter_raw.number.filter(|&value| i32::try_from(value).is_ok());
    let full_standard = bounded(&full_standard_raw).filter(|&value| value > 0);
    let design = bounded(&design_raw).filter(|&value| value > 0);
    let status = match (remaining, full, qmax) {
        (Some(_), Some(_), Some(_)) => "ok",
        (None, None, None) => "unavailable",
        _ => "partial",
    };
    let difference = |a: Option<i64>, b: Option<i64>| a.zip(b).map(|(a, b)| a - b);
    let full_to_design = |charge: Option<i64>| charge.zip(design)
        .map(|(charge, design)| (charge as f64 * 100.0 / design as f64 * 10.0).round() / 10.0);
    Ok(json!({
        "schema": "org.uke.control.battery-gauge.v1", "status": status,
        "receipt_boottime_ns": began, "sample_end_boottime_ns": end,
        "firmware_sample_time_known": false,
        "fg1": {
            "qmax": { "raw": qmax, "status": if qmax.is_some() { "unqualified" }
                else { field_status(&qmax_raw, raw_qmax, false) } },
            "remaining": { "uah": remaining, "status": field_status(&remaining_raw, bounded(&remaining_raw), true) },
            "full": { "uah": full, "status": field_status(&full_raw, bounded(&full_raw), false) },
        },
        "power_supply": {
            "charge_counter": { "uah": counter, "status": field_status(&counter_raw, counter, true) },
            "charge_full": { "uah": full_standard, "status": field_status(&full_standard_raw, bounded(&full_standard_raw), false) },
            "charge_full_design": { "uah": design, "status": field_status(&design_raw, bounded(&design_raw), false) },
        },
        "comparison": {
            "remaining_minus_counter_uah": difference(remaining, counter.filter(|&value| value >= 0)),
            "full_minus_power_supply_uah": difference(full, full_standard),
            "fg1_full_to_design_percent": full_to_design(full),
            "power_supply_full_to_design_percent": full_to_design(full_standard),
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::snapshot;
    use crate::battery_model::checkpoint::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn fixture(scratch: &Scratch) -> (PathBuf, PathBuf, PathBuf) {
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
        fs::write(provider.join("uke_battmgr_state"), b"1 27 4 9 1 0 0 0 0 0 45 51\n").unwrap();
        (root, provider, battery)
    }

    #[test]
    fn reports_qualified_units_and_deltas_without_inventing_qmax() {
        let scratch = Scratch::new();
        let (root, provider, battery) = fixture(&scratch);
        for (name, number) in [("qmax", "0"), ("rm", "7266"), ("fcc", "8038")] {
            fs::write(provider.join(format!("uke_oem_fg1_{name}_raw")), number).unwrap();
        }
        for (name, number) in [
            ("charge_counter", "7266000"),
            ("charge_full", "8039000"),
            ("charge_full_design", "8850000"),
        ] {
            fs::write(battery.join(name), number).unwrap();
        }
        let report = snapshot(&root).unwrap();
        assert_eq!(report["status"], "partial");
        assert_eq!(report["fg1"]["qmax"]["status"], "unavailable");
        assert!(report["fg1"]["qmax"]["raw"].is_null());
        assert_eq!(report["fg1"]["remaining"]["uah"], 7_266_000);
        assert_eq!(report["fg1"]["full"]["uah"], 8_038_000);
        assert_eq!(report["comparison"]["remaining_minus_counter_uah"], 0);
        assert_eq!(report["comparison"]["full_minus_power_supply_uah"], -1000);
    }

    #[test]
    fn rejects_unverified_transports_and_invalid_values() {
        let scratch = Scratch::new();
        let (root, provider, battery) = fixture(&scratch);
        fs::write(provider.join("uke_oem_fg1_qmax_raw"), "9000").unwrap();
        fs::write(provider.join("uke_oem_fg1_rm_raw"), "0").unwrap();
        fs::write(provider.join("uke_oem_fg1_fcc_raw"), "4294967296").unwrap();
        fs::write(battery.join("charge_counter"), "-1000").unwrap();
        let report = snapshot(&root).unwrap();
        assert_eq!(report["fg1"]["qmax"]["status"], "unqualified");
        assert_eq!(report["fg1"]["qmax"]["raw"], 9000);
        assert_eq!(report["fg1"]["remaining"]["uah"], 0);
        assert_eq!(report["fg1"]["full"]["status"], "invalid");
        assert_eq!(report["power_supply"]["charge_counter"]["uah"], -1000);
        assert!(report["comparison"]["remaining_minus_counter_uah"].is_null());

        fs::write(provider.join("uke_battmgr_state"), b"1 27 4 9 1 0 1 0 0 0 45 51\n").unwrap();
        let suspended = snapshot(&root).unwrap();
        assert_eq!(suspended["reason"], "provider_suspended");
        assert!(suspended.get("fg1").is_none());

        let other = root.join("class/power_supply/qcom-battmgr-usb/device");
        fs::remove_file(other).unwrap();
        let unrelated = snapshot(&root).unwrap();
        assert_eq!(unrelated["status"], "provider_unverified");
        assert!(unrelated.get("fg1").is_none());
    }
}
