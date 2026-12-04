// SPDX-License-Identifier: MIT

use super::{dt_strings, effective_status, ufs};
use crate::sysfs::Sysfs;
use serde_json::{json, Value};
use std::path::Path;

const HARDWARE_SKU: &str = "androidboot.product.hardware.sku";
const PANEL_NODE: &str = "soc/display-subsystem@ae00000/dsi@ae94000/panel@0";
const PANEL_BUS: &str = "sys/bus/mipi-dsi";
const PANELS: &[&str] = &["xiaomi,o82-36-02-0a", "xiaomi,o82-42-02-0b"];

fn arguments(mut source: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        source = source.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
        if source.is_empty() { return None; }
        let mut quoted = false;
        let split = source.char_indices().find_map(|(index, ch)| {
            if ch == '"' { quoted = !quoted; }
            (ch.is_ascii_whitespace() && !quoted).then_some(index)
        }).unwrap_or(source.len());
        let (argument, remaining) = source.split_at(split);
        source = if argument == "--" { "" } else { remaining };
        (argument != "--").then_some(argument)
    })
}

fn normalized_sku(value: &str) -> Option<&str> {
    let unquoted = if let Some(quoted) = value.strip_prefix('"') { quoted.strip_suffix('"')? } else { value };
    (!unquoted.is_empty() && unquoted.len() <= 32 && unquoted.bytes().all(|ch|
        ch.is_ascii_alphanumeric() || b"_-".contains(&ch))).then_some(unquoted)
}

fn product(bootconfig: &str, cmdline: &str) -> (Option<&'static str>, &'static str) {
    let config = bootconfig.lines().filter_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == HARDWARE_SKU).then_some(value.trim())
    });
    let cmd = arguments(cmdline).filter_map(|arg| {
        let (key, value) = arg.split_once('=')?;
        (key == HARDWARE_SKU).then_some(value)
    });
    let mut seen = None;
    for value in config.chain(cmd) {
        let Some(value) = normalized_sku(value) else { return (None, "invalid") };
        if seen.replace(value).is_some_and(|previous| previous != value) {
            return (None, "conflicting");
        }
    }
    match seen {
        Some("ukepgl") => (Some("POCO Pad X1"), "bootloader_sku"),
        Some(_) => (None, "unrecognized"),
        None => (None, "unavailable"),
    }
}

fn product_snapshot(sys: &Sysfs) -> (Option<&'static str>, &'static str) {
    let bootconfig = sys.attribute(&sys.root().join("proc/bootconfig"));
    let cmdline = sys.attribute(&sys.root().join("proc/cmdline"));
    match (bootconfig, cmdline) {
        (Ok(bootconfig), Ok(cmdline)) => product(bootconfig.as_deref().unwrap_or(""), cmdline.as_deref().unwrap_or("")),
        _ => (None, "unavailable"),
    }
}

fn bound_panel(sys: &Sysfs, panel: &Path) -> &'static str {
    let Some(node) = sys.resolve(panel) else { return "not_observed" };
    let bus = sys.root().join(PANEL_BUS);
    let Ok(devices) = sys.entries(&bus.join("devices")) else { return "unavailable" };
    let mut devices = devices.into_iter().filter(|device| sys.resolve(&device.join("of_node")).as_ref() == Some(&node));
    let Some(device) = devices.next() else { return "not_observed" };
    if devices.next().is_some() { return "ambiguous"; }
    let Some(driver) = sys.resolve(&device.join("driver")) else { return "unbound" };
    if sys.resolve(&bus.join("drivers/panel-xiaomi-o82")).as_ref() == Some(&driver) {
        "bound"
    } else {
        "different_driver"
    }
}

fn panel(sys: &Sysfs, base: &Path) -> (Option<&'static str>, &'static str) {
    let node = base.join(PANEL_NODE);
    let Ok(Some(raw)) = sys.attribute_bytes(&node.join("compatible")) else { return (None, "not_observed") };
    let Some(compatibles) = dt_strings(&raw) else { return (None, "invalid") };
    let mut matches = PANELS.iter().copied().filter(|name| compatibles.iter().any(|entry| entry == name));
    let Some(panel) = matches.next() else { return (None, "unrecognized") };
    if matches.next().is_some() { return (None, "ambiguous"); }
    let status = match effective_status(sys, &node, base) {
        Ok(Some(true)) => bound_panel(sys, &node),
        Ok(Some(false)) => "disabled",
        _ => "unavailable",
    };
    (Some(panel), status)
}

fn memory_kib(source: &str) -> Option<u64> {
    let mut totals = source.lines().filter_map(|line| line.strip_prefix("MemTotal:"));
    let mut fields = totals.next()?.split_ascii_whitespace();
    let kib = fields.next()?.parse::<u64>().ok()?;
    (fields.next() == Some("kB") && fields.next().is_none() && totals.next().is_none() && kib > 0).then_some(kib)
}

pub fn snapshot(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let base = sys.root().join("sys/firmware/devicetree/base");
    let is_uke = sys.attribute_bytes(&base.join("compatible")).ok().flatten().and_then(|raw| dt_strings(&raw))
        .is_some_and(|names| names.first().is_some_and(|name| name == "xiaomi,uke")
            && names.iter().any(|name| name == "qcom,sm7675"));
    let (product, product_status) = if is_uke { product_snapshot(&sys) } else { (None, "board_unrecognized") };
    let (panel, panel_status) = if is_uke { panel(&sys, &base) } else { (None, "board_unrecognized") };
    let storage = if is_uke { ufs::storage_capacity(&sys) } else {
        json!({"status":"board_unrecognized", "technology":null,
            "kernel_addressable_bytes":null, "logical_units":[]})
    };
    let memory = sys.attribute(&sys.root().join("proc/meminfo")).ok().flatten().as_deref().and_then(memory_kib);
    let kernel_release = sys.attribute(&sys.root().join("proc/sys/kernel/osrelease")).ok().flatten()
        .filter(|release| !release.is_empty() && release.len() <= 255 && release.bytes().all(|byte|
            byte.is_ascii_alphanumeric() || b".-+_".contains(&byte)));
    Ok(json!({
        "schema": "org.uke.control.hardware.variant.v1", "read_only": true,
        "board_family": is_uke.then_some("xiaomi,uke"), "soc": is_uke.then_some("qcom,sm7675"),
        "product": {"model": product, "identification": product_status},
        "panel": {"compatible": panel, "status": panel_status},
        "memory": {"kernel_visible_kib": memory, "retail_capacity_bytes": null},
        "storage": storage,
        "kernel_release": kernel_release, "android_firmware_release": null, "physical_acceptance": null,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    #[test]
    fn only_reports_the_same_known_sku_from_well_formed_boot_fields() {
        let poco = "androidboot.product.hardware.sku = \"ukepgl\"\n";
        assert_eq!(product(poco, "quiet androidboot.product.hardware.sku=\"ukepgl\""), (Some("POCO Pad X1"), "bootloader_sku"));
        assert_eq!(product(poco, "androidboot.product.hardware.sku=other"), (None, "conflicting"));
        assert_eq!(product("", "androidboot.product.hardware.sku=private-test"), (None, "unrecognized"));
        assert_eq!(product("androidboot.product.hardware.sku=\"ukepgl\n", ""), (None, "invalid"));
        assert_eq!(product("", "ignored=\"x androidboot.product.hardware.sku=ukepgl\" -- androidboot.product.hardware.sku=ukepgl"), (None, "unavailable"));
        assert_eq!(memory_kib("MemTotal:       8105000 kB\nMemFree: 1040 kB\n"), Some(8_105_000));
        assert_eq!(memory_kib("MemTotal: 1 kB\nMemTotal: 2 kB\n"), None);
    }

    #[test]
    fn separates_panel_declaration_binding_and_physical_acceptance() {
        let root = std::env::temp_dir().join(format!("ukectl-variant-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _cleanup = Cleanup(root.clone());
        let put = |path: &Path, bytes: &[u8]| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        };
        let base = root.join("sys/firmware/devicetree/base");
        let node = base.join(PANEL_NODE);
        put(&base.join("compatible"), b"xiaomi,uke\0qcom,sm7675\0");
        put(&base.join("model"), b"Xiaomi Pad 7\0");
        put(&base.join("serial-number"), b"PRIVATE_TEST_SERIAL\0");
        put(&node.join("compatible"), b"xiaomi,o82-42-02-0b\0");
        put(&root.join("proc/bootconfig"), b"androidboot.product.hardware.sku = \"ukepgl\"\nandroidboot.serialno = \"PRIVATE_TEST_SERIAL\"\n");
        put(&root.join("proc/meminfo"), b"MemTotal: 8105000 kB\n");
        put(&root.join("proc/sys/kernel/osrelease"), b"7.3.7-13-unstable\n");
        let bus = root.join(PANEL_BUS);
        let device = bus.join("devices/test-device");
        let driver = bus.join("drivers/panel-xiaomi-o82");
        fs::create_dir_all(&device).unwrap();
        fs::create_dir_all(&driver).unwrap();
        symlink(&node, device.join("of_node")).unwrap();
        assert_eq!(snapshot(&root).unwrap()["panel"]["status"], "unbound");
        symlink(&driver, device.join("driver")).unwrap();

        let result = snapshot(&root).unwrap();
        assert_eq!(result["product"]["model"], "POCO Pad X1");
        assert_eq!(result["panel"], json!({"compatible": "xiaomi,o82-42-02-0b", "status": "bound"}));
        assert_eq!(result["memory"]["kernel_visible_kib"], 8_105_000);
        assert_eq!(result["storage"]["status"], "unavailable");
        assert!(result["storage"]["technology"].is_null());
        assert_eq!(result["kernel_release"], "7.3.7-13-unstable");
        assert!(result["physical_acceptance"].is_null() && result["android_firmware_release"].is_null());
        let encoded = result.to_string();
        for withheld in ["PRIVATE_TEST_SERIAL", "test-device", "ukepgl", "Xiaomi Pad 7"] {
            assert!(!encoded.contains(withheld));
        }

        put(&node.parent().unwrap().join("status"), b"disabled\0");
        assert_eq!(snapshot(&root).unwrap()["panel"]["status"], "disabled");
        put(&node.join("compatible"), b"xiaomi,o82-42-02-0b\0xiaomi,o82-36-02-0a\0");
        assert_eq!(snapshot(&root).unwrap()["panel"]["status"], "ambiguous");
        fs::remove_file(root.join("proc/bootconfig")).unwrap();
        assert!(snapshot(&root).unwrap()["product"]["model"].is_null());
        put(&base.join("compatible"), b"xiaomi,foreign\0xiaomi,uke\0qcom,sm7675\0");
        let foreign = snapshot(&root).unwrap();
        assert!(foreign["board_family"].is_null());
        assert_eq!(foreign["panel"]["status"], "board_unrecognized");
        assert_eq!(foreign["storage"]["status"], "board_unrecognized");
    }
}
