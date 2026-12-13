// SPDX-License-Identifier: MIT

use crate::sysfs::Sysfs;
use serde_json::{json, Map, Value};
use std::path::Path;

const DEVICES: &[(&str, &str, &str)] = &[
    ("adreno", "3d00000.qcom,kgsl-3d0", "adreno"),
    ("camera", "acb6000.isp", "qcom-camss-sm7675"),
    ("display", "ae00000.display-subsystem", "msm-mdss"),
    ("iris", "aa00000.video-codec", "qcom-iris"),
    ("ufs", "1d84000.ufshc", "ufshcd-qcom"),
    ("usb", "a600000.ssusb", "dwc3-qcom"),
];
const POWER_FIELDS: &[&str] = &[
    "control", "runtime_status", "runtime_usage", "runtime_active_kids",
    "runtime_enabled", "runtime_active_time", "runtime_suspended_time",
    "autosuspend_delay_ms", "wakeup",
];

fn fitted(sysfs: &Sysfs) -> Result<(), String> {
    let compatible = sysfs.root().join("sys/firmware/devicetree/base/compatible");
    if sysfs.attribute_bytes(&compatible)?
        .is_some_and(|bytes| bytes.split(|byte| *byte == 0).any(|name| name == b"xiaomi,uke"))
    {
        return Ok(());
    }
    Err("A fitted Uke device is required for the runtime power audit".into())
}

fn text_fields(sysfs: &Sysfs, path: &Path, fields: &[&str]) -> Result<Map<String, Value>, String> {
    fields.iter().map(|name| {
        Ok((name.to_string(), json!(sysfs.attribute(&path.join(name))?)))
    }).collect()
}

pub fn runtime(root: &Path) -> Result<Value, String> {
    let sysfs = Sysfs::new(root)?;
    fitted(&sysfs)?;
    let platform = sysfs.root().join("sys/bus/platform/devices");
    let mut outputs = Vec::new();
    for &(name, node, driver) in DEVICES {
        let device = platform.join(node);
        let matched = sysfs.driver(&device).as_deref() == Some(driver);
        let mut row = json!({"device": name, "platform": node, "bound": matched});
        if matched {
            let power = device.join("power");
            let status_before = sysfs.attribute(&power.join("runtime_status"))?;
            let values = text_fields(&sysfs, &power, POWER_FIELDS)?;
            let status_after = sysfs.attribute(&power.join("runtime_status"))?;
            row["sample_stable"] = json!(status_before.is_some() && status_before == status_after);
            row["power"] = json!(values);
        }
        outputs.push(row);
    }
    Ok(json!({"schema": "org.uke.control.power.runtime.v1",
              "devices": outputs, "runtime_times_unit": "milliseconds", "read_only": true}))
}

pub fn ufs(root: &Path, query_device: bool) -> Result<Value, String> {
    let sysfs = Sysfs::new(root)?;
    fitted(&sysfs)?;
    let device = sysfs.root().join("sys/bus/platform/devices/1d84000.ufshc");
    if sysfs.driver(&device).as_deref() != Some("ufshcd-qcom") {
        return Err("The fitted Uke UFS host is not bound to its Qualcomm driver".into());
    }
    let status = device.join("power/runtime_status");
    let before = sysfs.attribute(&status)?;
    let controls = text_fields(&sysfs, &device,
        &["wb_on", "enable_wb_buf_flush", "wb_flush_threshold", "capabilities/write_booster"])?;
    let live = if query_device {
        Some(text_fields(&sysfs, &device, &[
            "flags/bkops_enable", "flags/wb_enable", "flags/wb_flush_during_h8",
            "flags/wb_flush_en", "attributes/bkops_status", "attributes/wb_avail_buf",
            "attributes/wb_flush_status", "device_descriptor/wb_presv_us_en",
        ])?)
    } else {
        None
    };
    let after = sysfs.attribute(&status)?;
    Ok(json!({"schema": "org.uke.control.storage.ufs-maintenance.v1",
              "runtime_status_before": before, "runtime_status_after": after,
              "host_controls": controls, "device_attributes": live,
              "query_can_wake_device": query_device, "read_only": true}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, path::PathBuf};

    struct Fixture(PathBuf);

    impl Fixture {
        fn create() -> Self {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
            let path = std::env::temp_dir().join(format!("uke-pm-audit-{}-{}", std::process::id(), now.as_nanos()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn write(&self, name: &str, data: &[u8]) {
            let file = self.0.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn runtime_audit_admits_only_uke_and_the_expected_driver() {
        let fixture = Fixture::create();
        assert!(runtime(&fixture.0).is_err());
        fixture.write("sys/firmware/devicetree/base/compatible", b"xiaomi,uke\0qcom,sm7675\0");
        let node = "sys/bus/platform/devices/aa00000.video-codec";
        let iris = fixture.0.join(node);
        fixture.write(&format!("{node}/power/runtime_status"), b"suspended\n");
        let wrong = fixture.0.join("wrong-driver");
        fs::create_dir(&wrong).unwrap();
        symlink(&wrong, iris.join("driver")).unwrap();

        let sample = runtime(&fixture.0).unwrap();
        assert_eq!(sample["devices"][3]["bound"], false);
        assert!(sample["devices"][3].get("power").is_none());

        fs::remove_file(iris.join("driver")).unwrap();
        let correct = fixture.0.join("qcom-iris");
        fs::create_dir(&correct).unwrap();
        symlink(&correct, iris.join("driver")).unwrap();
        let sample = runtime(&fixture.0).unwrap();
        assert_eq!(sample["devices"][3]["sample_stable"], true);
        assert_eq!(sample["devices"][3]["power"]["runtime_status"], "suspended");
        assert!(sample["devices"][3]["power"]["runtime_usage"].is_null());
    }

    #[test]
    fn ufs_device_attributes_are_only_read_by_explicit_query() {
        let fixture = Fixture::create();
        fixture.write("sys/firmware/devicetree/base/compatible", b"xiaomi,uke\0qcom,sm7675\0");
        let node = "sys/bus/platform/devices/1d84000.ufshc";
        fixture.write(&format!("{node}/wb_on"), b"0\n");
        fixture.write(&format!("{node}/flags/wb_flush_during_h8"), b"true\n");
        assert!(ufs(&fixture.0, false).is_err());

        let correct = fixture.0.join("ufshcd-qcom");
        fs::create_dir(&correct).unwrap();
        symlink(&correct, fixture.0.join(node).join("driver")).unwrap();
        let passive = ufs(&fixture.0, false).unwrap();
        assert!(passive["device_attributes"].is_null());
        assert_eq!(passive["query_can_wake_device"], false);
        assert_eq!(passive["host_controls"]["wb_on"], "0");
        let explicit = ufs(&fixture.0, true).unwrap();
        assert_eq!(explicit["device_attributes"]["flags/wb_flush_during_h8"], "true");
        assert_eq!(explicit["query_can_wake_device"], true);
        assert!(explicit["device_attributes"]["flags/bkops_enable"].is_null());
    }
}
