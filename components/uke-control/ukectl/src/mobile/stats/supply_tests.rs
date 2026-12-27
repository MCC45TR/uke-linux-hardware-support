// SPDX-License-Identifier: MIT
use super::{charge_counter, external_power};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{symlink, DirBuilderExt};
use std::path::{Path, PathBuf};

struct Supplies {
    root: PathBuf,
    gauge: PathBuf,
    usb: PathBuf,
    driver: PathBuf,
}

impl Supplies {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("uke-mobile-{label}-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let root = dir.canonicalize().unwrap();
        let supplies = root.join("class/power_supply");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let gauge = supplies.join("qcom-battmgr-bat");
        let usb = supplies.join("qcom-battmgr-usb");
        let device = root.join("devices/battmgr");
        for path in [&driver, &gauge, &usb, &device, &supplies.join("battery")] {
            fs::create_dir_all(path).unwrap();
        }
        symlink(&driver, device.join("driver")).unwrap();
        symlink(&device, gauge.join("device")).unwrap();
        symlink(&device, usb.join("device")).unwrap();
        for (name, value) in [
            ("type", "Battery"),
            ("present", "1"),
            ("health", "Good"),
            ("status", "Full"),
            ("charge_counter", "8369000"),
        ] {
            put(&gauge, name, value);
        }
        put(&usb, "online", "1");
        put(&supplies.join("battery"), "charge_counter", "1");
        put(&supplies.join("battery"), "status", "Charging");
        Self {
            root,
            gauge,
            usb,
            driver,
        }
    }
}

fn put(dir: &Path, name: &str, data: &str) {
    fs::write(dir.join(name), format!("{data}\n")).unwrap();
}

impl Drop for Supplies {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn reads_only_the_verified_native_gauge() {
    let s = Supplies::new("gauge");
    assert_eq!(charge_counter(&s.root), Some(8369000));
    for bad in ["", "1234uAh", "9999999999999999999999999"] {
        put(&s.gauge, "charge_counter", bad);
        assert_eq!(charge_counter(&s.root), None);
    }
    put(&s.gauge, "charge_counter", "8000000");
    put(&s.gauge, "present", "0");
    assert_eq!(charge_counter(&s.root), None);
    assert!(!external_power(&s.root));
    put(&s.gauge, "present", "1");
    put(&s.gauge, "type", "USB");
    assert_eq!(charge_counter(&s.root), None);
    put(&s.gauge, "type", "Battery");
    fs::remove_file(s.gauge.join("device")).unwrap();
    assert_eq!(charge_counter(&s.root), None);
    assert!(!external_power(&s.root));
}

#[test]
fn requires_external_power_from_the_same_provider() {
    let s = Supplies::new("power");
    assert!(external_power(&s.root));
    for offline in ["0", "2", ""] {
        put(&s.usb, "online", offline);
        assert!(!external_power(&s.root));
    }
    put(&s.usb, "online", "1");
    put(&s.gauge, "status", "Discharging");
    assert!(!external_power(&s.root));
    put(&s.gauge, "status", "Charging");
    assert!(external_power(&s.root));
    put(&s.gauge, "health", "Overheat");
    assert!(!external_power(&s.root));
    put(&s.gauge, "health", "Good");
    fs::remove_file(s.usb.join("device")).unwrap();
    assert!(!external_power(&s.root));
    let other = s.root.join("devices/another-device");
    fs::create_dir(&other).unwrap();
    symlink(&s.driver, other.join("driver")).unwrap();
    symlink(other, s.usb.join("device")).unwrap();
    assert!(!external_power(&s.root));
}
