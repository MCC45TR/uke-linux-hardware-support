// SPDX-License-Identifier: MIT
// Boot health observations for the retained DRM and native touchscreen policies.

use std::fs;
use std::path::Path;

use super::device::{board, compatible, text};
use super::transaction::require;

fn value(path: &Path) -> String {
    text(path, 4096).unwrap_or_default()
}

pub(super) fn display_enabled(drm: &Path) -> std::io::Result<bool> {
    for connector in fs::read_dir(drm)? {
        let connector = connector?;
        let name = connector.file_name();
        let name = name.to_string_lossy();
        if ["-DSI-", "-DP-", "-HDMI-A-"].into_iter().any(|kind| name.contains(kind))
            && value(&connector.path().join("status")) == "connected\n"
            && value(&connector.path().join("enabled")) == "enabled\n"
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn display_healthy(drm: &Path, backlight: &Path, lid_closed: impl FnOnce() -> Option<bool>) -> bool {
    match display_enabled(drm) {
        Ok(true) => return true,
        Ok(false) => (),
        Err(_) => return false,
    }
    if lid_closed() != Some(true) {
        return false;
    }
    let Ok(connectors) = fs::read_dir(drm) else { return false };
    let mut panels = 0;
    for connector in connectors {
        let Ok(connector) = connector else { return false };
        let name = connector.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || !name.contains("-DSI-") {
            continue;
        }
        panels += 1;
        let path = connector.path();
        if value(&path.join("status")) != "connected\n" || value(&path.join("enabled")) != "disabled\n"
            || value(&path.join("dpms")) != "Off\n"
        {
            return false;
        }
    }
    panels == 1 && backlight.ends_with("uke-backlight")
        && backlight.join("device/driver").canonicalize().is_ok_and(|path| path.ends_with("ktz8866"))
        && value(&backlight.join("device/of_node/compatible")) == "xiaomi,uke-ktz8866-primary\0"
        && value(&backlight.join("type")) == "raw\n" && value(&backlight.join("bl_power")) == "4\n"
        && value(&backlight.join("actual_brightness")) == "0\n"
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Touch {
    Legacy,
    Native,
    Pending,
}

fn flag(stats: &str, name: &str) -> Result<Option<bool>, &'static str> {
    const INVALID: &str = "Native touchscreen status flag is malformed or duplicated";
    let mut found = None;
    for field in stats.split_ascii_whitespace() {
        let (key, value) = field.split_once('=').unwrap_or((field, ""));
        if key != name { continue }
        require(found.is_none(), INVALID)?;
        found = Some(match value { "0" => false, "1" => true, _ => return Err(INVALID) });
    }
    Ok(found)
}

pub(super) fn touch(root: &Path) -> Result<Touch, &'static str> {
    const INVALID: &str = "Native touchscreen input or firmware is not ready";
    let spi = root.join("sys/bus/spi");
    let mut node = None;
    let mut devices = 0;
    for entry in fs::read_dir(spi.join("devices")).map_err(|_| "Cannot read SPI devices")? {
        let path = entry.map_err(|_| "Cannot read SPI device")?.path();
        let identity = value(&path.join("of_node/compatible"));
        for name in ["novatek,nt36532-uke-touch", "novatek,NVT-ts-spi", "novatek,nt36532-uke-thp"] {
            if compatible(&identity, name) {
                devices += 1;
                if name == "novatek,nt36532-uke-touch" {
                    node = Some(path.clone());
                }
            }
        }
    }
    let Some(node) = node else { return Ok(Touch::Legacy) };
    require(devices == 1 && board(root), "Ambiguous or foreign native touchscreen")?;
    let driver = node.join("driver");
    require(driver.is_symlink() && driver.canonicalize().ok().is_some_and(|actual|
        spi.join("drivers/nt36532-uke-touch").canonicalize().ok().as_ref() == Some(&actual)),
        "Native touchscreen driver is not bound")?;

    let mut inputs = 0;
    for entry in fs::read_dir(node.join("input")).map_err(|_| INVALID)? {
        let path = entry.map_err(|_| INVALID)?.path();
        require(!value(&path.join("name")).is_empty(), "Native touchscreen name is missing")?;
        let bits = value(&path.join("capabilities/abs"));
        let bits = bits.strip_suffix('\n').unwrap_or(&bits);
        require((1..=16).contains(&bits.len()) && bits.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "Native touchscreen capabilities are malformed")?;
        const REQUIRED: u64 = (1 << 47) | (1 << 53) | (1 << 54) | (1 << 57);
        require(u64::from_str_radix(bits, 16).is_ok_and(|bits| bits & REQUIRED == REQUIRED)
            && value(&path.join("properties")) == "2\n", "Native touchscreen multitouch capabilities are missing")?;
        inputs += 1;
    }
    require(inputs == 1, "Native touchscreen input is ambiguous")?;
    let stats = value(&node.join("input_stats"));
    let fault = flag(&stats, "fault")?.unwrap_or(false);
    let ready = flag(&stats, "ready")?.filter(|_| !fault).ok_or("Native touchscreen readiness is missing or faulted")?;
    if ready { return Ok(Touch::Native) }

    let mut panel = None;
    for entry in fs::read_dir(root.join("sys/class/drm")).map_err(|_| INVALID)? {
        let entry = entry.map_err(|_| INVALID)?;
        if !entry.file_name().to_string_lossy().ends_with("-DSI-1") { continue }
        require(panel.is_none() && value(&entry.path().join("status")) == "connected\n", INVALID)?;
        panel = Some(value(&entry.path().join("enabled")));
    }
    match panel.as_deref() {
        Some("enabled\n") => Ok(Touch::Pending),
        Some("disabled\n") => Ok(Touch::Native),
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::os::unix::fs::symlink;

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn accepts_closed_cover_only_with_coherent_physical_panel_and_backlight() {
        let scratch = Scratch::new();
        let drm = scratch.0.join("drm");
        let panel = drm.join("card7-DSI-1");
        let backlight = scratch.0.join("uke-backlight");
        let driver = scratch.0.join("ktz8866");
        fs::create_dir(&driver).unwrap();
        put(&panel.join("status"), "connected\n");
        put(&panel.join("enabled"), "disabled\n");
        put(&panel.join("dpms"), "Off\n");
        put(&backlight.join("device/of_node/compatible"), "xiaomi,uke-ktz8866-primary\0");
        symlink(driver, backlight.join("device/driver")).unwrap();
        put(&backlight.join("type"), "raw\n");
        put(&backlight.join("bl_power"), "4\n");
        put(&backlight.join("actual_brightness"), "0\n");
        assert!(display_healthy(&drm, &backlight, || Some(true)));
        assert!(!display_healthy(&drm, &backlight, || None));
        put(&backlight.join("actual_brightness"), "1\n");
        assert!(!display_healthy(&drm, &backlight, || Some(true)));
        put(&panel.join("enabled"), "enabled\n");
        assert!(display_healthy(&drm, &backlight, || panic!("an enabled display needs no lid query")));
    }

    #[test]
    fn requires_bound_native_touch_with_multitouch_and_distinguishes_panel_handoff() {
        let scratch = Scratch::new();
        let spi = scratch.0.join("sys/bus/spi");
        let touch_device = spi.join("devices/spi12.0");
        let driver = spi.join("drivers/nt36532-uke-touch");
        fs::create_dir_all(&driver).unwrap();
        put(&touch_device.join("of_node/compatible"), "novatek,nt36532-uke-touch\0");
        put(&scratch.0.join("sys/firmware/devicetree/base/compatible"), "xiaomi,uke\0qcom,sm7675\0");
        symlink(driver, touch_device.join("driver")).unwrap();
        let input = touch_device.join("input/input0");
        put(&input.join("name"), "Uke touchscreen\n");
        let required = (1u64 << 47) | (1 << 53) | (1 << 54) | (1 << 57);
        put(&input.join("capabilities/abs"), &format!("{required:x}\n"));
        put(&input.join("properties"), "2\n");
        put(&touch_device.join("input_stats"), "ready=0 fault=0\n");
        let panel = scratch.0.join("sys/class/drm/card7-DSI-1");
        put(&panel.join("status"), "connected\n");
        put(&panel.join("enabled"), "enabled\n");
        assert_eq!(touch(&scratch.0), Ok(Touch::Pending));
        put(&panel.join("enabled"), "disabled\n");
        assert_eq!(touch(&scratch.0), Ok(Touch::Native));
        put(&touch_device.join("input_stats"), "ready=1 fault=0 fault=1\n");
        assert!(touch(&scratch.0).is_err());
        put(&touch_device.join("input_stats"), "ready=1 fault=0\n");
        put(&spi.join("devices/spi12.1/of_node/compatible"), "novatek,nt36532-uke-thp\0");
        assert!(touch(&scratch.0).is_err());
    }
}
