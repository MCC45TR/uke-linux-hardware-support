// SPDX-License-Identifier: MIT

use crate::{output, sysfs::Sysfs};
use serde_json::{json, Value};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

pub mod host_policy;

pub fn snapshot(root: &Path) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let started = super::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000_000;
    let policy = sys.root().join("var/lib/uke-control/cdc-on");
    let saved = match fs::symlink_metadata(&policy) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Some("disabled".into()),
        Err(_) => None,
        Ok(kind) if kind.is_file() => sys.attribute(&policy)?,
        Ok(_) => Some("invalid".into()),
    };
    let attribute = |path| sys.attribute(&sys.root().join(path));
    let exists = |path: &Path, name: &str| sys.resolve(&path.join(name)).is_some();
    let driver = |path: &Path, name: &str| sys.driver(path).as_deref() == Some(name);
    let mut result = json!({
        "schema": "org.uke.control.usb.v1",
        "live": sys.root() == Path::new("/"),
        "coherence": "sequential_sysfs_reads",
        "power_supply_reads": false,
        "boot_profile": attribute("sys/firmware/devicetree/base/chosen/senemos,usb-profile")?,
        "cdc_saved_policy": saved,
        "cdc_legacy_policy": attribute("etc/senemos/usb-sharing")?,
        "cdc_manager_state": attribute("run/senemos-uke/usb-auto-state")?,
        "typec": sys.objects("sys/class/typec", &[
            "data_role", "power_role", "port_type", "preferred_role", "orientation",
            "power_operation_mode", "supports_usb_power_delivery", "usb_power_delivery_revision",
        ], |_| true)?,
        "altmodes": sys.objects("sys/bus/typec/devices", &["svid", "mode", "vdo", "active"],
            |path| exists(path, "svid"))?,
        "role_switches": sys.objects("sys/class/usb_role", &["role"], |_| true)?,
        "ucsi_transport": sys.objects("sys/bus/auxiliary/drivers/ucsi_glink.pmic_glink_ucsi",
            &["uke_transport_state"], |path| driver(path, "ucsi_glink.pmic_glink_ucsi"))?,
        "phy_routes": sys.objects("sys/bus/platform/drivers/qcom-qmp-combo-phy",
            &["uke_route_state"], |path| driver(path, "qcom-qmp-combo-phy"))?,
        "aux_routes": sys.objects("sys/bus/i2c/drivers/wcd939x-uke-typec",
            &["route_state"], |path| driver(path, "wcd939x-uke-typec"))?,
        "gadgets": sys.objects("sys/class/udc", &["state", "function", "current_speed", "maximum_speed"], |_| true)?,
        "usb_devices": sys.objects("sys/bus/usb/devices", &[
            "idVendor", "idProduct", "bcdDevice", "bDeviceClass", "busnum", "devnum", "devpath", "speed",
            "version", "bMaxPower", "authorized", "configuration", "power/control", "power/runtime_status",
            "power/autosuspend_delay_ms", "power/wakeup", "power/persist",
        ], |path| exists(path, "idVendor"))?,
        "usb_interfaces": sys.objects("sys/bus/usb/devices", &[
            "bInterfaceClass", "bInterfaceSubClass", "bInterfaceProtocol",
        ], |path| exists(path, "bInterfaceClass"))?,
        "usb_network": sys.objects("sys/class/net", &[
            "operstate", "carrier", "speed", "duplex", "statistics/rx_bytes", "statistics/tx_bytes",
            "statistics/rx_errors", "statistics/tx_errors", "statistics/rx_dropped", "statistics/tx_dropped",
        ], |path| exists(path, "device/bInterfaceClass"))?,
        "displays": sys.objects("sys/class/drm", &["status", "enabled", "modes"], |path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.contains("-DP-") || name.contains("-HDMI-A-")
        })?,
        "routing_observation": "driver_caches_without_firmware_or_bus_reads",
        "link_training_verified": null,
        "physical_image_verified": null,
        "started_monotonic_ms": started,
    });
    result["finished_monotonic_ms"] = json!(super::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000_000);
    if result.to_string().len() > 1024 * 1024 {
        return Err("USB snapshot exceeds 1 MiB".into());
    }
    Ok(result)
}

pub fn watch(seconds: u64, json: bool) -> Result<(), String> {
    if !(1..=300).contains(&seconds) {
        return Err("USB watch duration must be 1..300 seconds".into());
    }
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut stdout = io::stdout().lock();
    loop {
        let rendered = output::result(snapshot(Path::new("/"))?.to_string().as_bytes(), json)?;
        if !json {
            writeln!(stdout, "USB snapshot").map_err(|error| error.to_string())?;
        }
        stdout.write_all(rendered.as_bytes()).and_then(|()| stdout.flush())
            .map_err(|error| error.to_string())?;
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(1)));
        if Instant::now() >= deadline {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn reads_only_the_cached_usb_classes_and_rejects_a_linked_policy() {
        let root = std::env::temp_dir().join(format!("ukectl-usb-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let port = root.join("sys/class/typec/port0");
        fs::create_dir_all(&port).unwrap();
        fs::write(port.join("data_role"), b"host\n").unwrap();
        fs::write(port.join("serial"), b"DO_NOT_COLLECT").unwrap();
        symlink("/sys", root.join("sys/class/typec/escaped")).unwrap();
        let policy = root.join("var/lib/uke-control");
        fs::create_dir_all(&policy).unwrap();
        assert_eq!(snapshot(&root).unwrap()["cdc_saved_policy"], "disabled");
        symlink("/etc/os-release", policy.join("cdc-on")).unwrap();
        let result = snapshot(&root).unwrap();
        assert_eq!(result["typec"].as_array().unwrap().len(), 1);
        assert_eq!(result["typec"][0]["data_role"], "host");
        assert_eq!(result["cdc_saved_policy"], "invalid");
        assert_eq!(result["power_supply_reads"], false);
        assert!(!result.to_string().contains("DO_NOT_COLLECT"));
        fs::remove_dir_all(root).unwrap();
    }
}
