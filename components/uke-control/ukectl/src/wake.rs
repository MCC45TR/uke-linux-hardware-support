// SPDX-License-Identifier: MIT

use crate::{state, sysfs::Sysfs};
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const UNAVAILABLE: &str = "wake_permission_unavailable";
const SOURCES: &[(&str, &str)] = &[
    ("power-key", UNAVAILABLE), ("volume-up", UNAVAILABLE), ("volume-down", UNAVAILABLE),
    ("usb", "shared_attach_remove_permission_unavailable"), ("bluetooth-uart", UNAVAILABLE),
    ("charge-connect", "independent_firmware_wake_filter_unqualified"),
    ("charge-disconnect", "independent_firmware_wake_filter_unqualified"),
    ("double-tap", "touch_gesture_wake_not_implemented"),
    ("lid-open", "selective_lid_wake_not_implemented"), ("usb-host", UNAVAILABLE),
];

#[derive(Clone)]
struct Source {
    name: String,
    reason: Option<&'static str>,
    path: Option<PathBuf>,
    enabled: bool,
}

impl Source {
    fn new(name: &str, reason: &'static str) -> Self {
        Self { name: name.into(), reason: Some(reason), path: None, enabled: false }
    }

    fn refuse(&mut self, reason: &'static str) {
        self.path = None;
        self.enabled = false;
        self.reason = Some(reason);
    }
}

pub(crate) fn identity(sys: &Sysfs) -> bool {
    let Ok(Some(value)) = sys.attribute_bytes(&sys.root().join("firmware/devicetree/base/compatible")) else {
        return false;
    };
    let Some(value) = value.strip_suffix(b"\0") else { return false };
    let mut tokens = value.split(|byte| *byte == 0);
    tokens.clone().any(|token| token == b"xiaomi,uke") && tokens.any(|token| token == b"qcom,sm7675")
}

pub fn applicable() -> bool {
    Sysfs::new(Path::new("/sys")).is_ok_and(|sys| identity(&sys))
}

fn value(enabled: bool) -> &'static [u8] {
    if enabled { b"enabled\n" } else { b"disabled\n" }
}

fn admit(sys: &Sysfs, devices: &Path, source: &mut Source, path: &Path) -> Result<(), String> {
    let Some(target) = sys.resolve(path).filter(|path| path.starts_with(devices)) else { return Ok(()) };
    let enabled = match sys.attribute(&target)?.as_deref() {
        Some("enabled") => true,
        Some("disabled") => false,
        _ => return Ok(()),
    };
    source.path = Some(target);
    source.enabled = enabled;
    source.reason = None;
    Ok(())
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn inventory(sys: &Sysfs) -> Result<Vec<Source>, String> {
    let mut sources: Vec<_> = SOURCES.iter().map(|(name, reason)| Source::new(name, reason)).collect();
    let root = sys.root();
    let Some(devices) = sys.resolve(&root.join("devices")) else { return Ok(sources) };
    let keys = [("pmic_pwrkey", "10000000000000 0"), ("gpio-keys", "8000000000000 0"), ("pmic_resin", "4000000000000 0")];
    let mut matches = [0u16; 3];
    for input in sys.entries(&root.join("class/input"))? {
        let leaf = input.file_name().unwrap_or_default().to_string_lossy();
        if !leaf.strip_prefix("input").is_some_and(digits) { continue; }
        let name = sys.attribute(&input.join("name"))?;
        for (index, &(driver, mask)) in keys.iter().enumerate() {
            if name.as_deref() != Some(driver) { continue; }
            matches[index] += 1;
            if sys.attribute(&input.join("capabilities/key"))?.as_deref() == Some(mask) {
                admit(sys, &devices, &mut sources[index], &input.join("device/power/wakeup"))?;
            }
        }
    }
    for (source, count) in sources.iter_mut().zip(matches) {
        if count > 1 { source.refuse("ambiguous_input_provider"); }
    }
    let controller = root.join("bus/platform/devices/a600000.ssusb");
    admit(sys, &devices, &mut sources[3], &controller.join("power/wakeup"))?;
    admit(sys, &devices, &mut sources[4], &root.join("bus/platform/devices/888000.qcom,qup_uart/power/wakeup"))?;
    let spi = root.join("bus/spi");
    let native = spi.join("drivers/nt36532-uke-touch");
    let legacy = spi.join("drivers/nt36532-uke-thp");
    let mut found_touch = false;
    for entry in sys.entries(&spi.join("devices"))? {
        let leaf = entry.file_name().unwrap_or_default().to_string_lossy();
        if !leaf.strip_prefix("spi").and_then(|n| n.strip_suffix(".0")).is_some_and(digits) { continue; }
        let Some(touch) = sys.resolve(&entry).filter(|p| p.starts_with(&devices)) else { continue };
        let Some(driver) = sys.resolve(&touch.join("driver")) else { continue };
        if driver != native && driver != legacy { continue; }
        if found_touch {
            sources[7].refuse("ambiguous_input_provider");
            break;
        }
        found_touch = true;
        if driver == native && sys.attribute_bytes(&touch.join("of_node/compatible"))?.as_deref()
            != Some(b"novatek,nt36532-uke-touch\0") { continue; }
        let armed = touch.join("gesture_wake_armed");
        let permission = touch.join("power/wakeup");
        if sys.resolve(&armed).as_ref() == Some(&armed)
            && sys.resolve(&permission).as_ref() == Some(&permission)
            && matches!(sys.attribute(&armed)?.as_deref(), Some("0" | "1")) {
            admit(sys, &devices, &mut sources[7], &permission)?;
        }
    }
    admit(sys, &devices, &mut sources[8], &root.join("bus/platform/devices/hall-lid/power/wakeup"))?;
    let Some(controller) = sys.resolve(&controller).filter(|path| path.starts_with(&devices)) else { return Ok(sources) };
    if let Some(driver) = sys.resolve(&root.join("bus/platform/drivers/xhci-hcd")) {
        let mut hosts = 0;
        for child in sys.entries(&controller)? {
            let leaf = child.file_name().unwrap_or_default().to_string_lossy();
            if !leaf.strip_prefix("xhci-hcd.").and_then(|leaf| leaf.strip_suffix(".auto")).is_some_and(digits) {
                continue;
            }
            if sys.resolve(&child.join("driver")).as_ref() != Some(&driver) { continue; }
            let Some(target) = sys.resolve(&child).filter(|path| path.starts_with(&controller)) else { continue };
            hosts += 1;
            admit(sys, &devices, &mut sources[9], &target.join("power/wakeup"))?;
        }
        if hosts > 1 { sources[9].refuse("ambiguous_usb_host_provider"); }
    }
    for entry in sys.entries(&root.join("bus/usb/devices"))? {
        let leaf = entry.file_name().unwrap_or_default().to_string_lossy();
        if leaf.is_empty() || !leaf.bytes().all(|byte| byte.is_ascii_digit() || b".usb-".contains(&byte)) { continue; }
        let Some(target) = sys.resolve(&entry).filter(|path| path.starts_with(&controller)) else { continue };
        if !target.join("idVendor").is_file() { continue; }
        let mut source = Source::new(&format!("usb-device-{leaf}"), "remote_wakeup_not_advertised");
        admit(sys, &devices, &mut source, &target.join("power/wakeup"))?;
        sources.push(source);
    }
    Ok(sources)
}

fn recovery_key(sources: &[Source]) -> bool {
    sources.iter().any(|source| source.path.is_some() && source.enabled
        && matches!(source.name.as_str(), "power-key" | "volume-up" | "volume-down"))
}

pub fn status(root: &Path, requested: Option<&str>) -> Result<Value, String> {
    let sys = Sysfs::new(root)?;
    let mut result = Vec::new();
    for source in inventory(&sys)? {
        if requested.is_some_and(|name| !name.is_empty() && source.name != name) { continue; }
        let mut entry = json!({"name": source.name, "control_available": source.path.is_some(),
            "enabled": source.path.as_ref().map(|_| source.enabled), "reason": source.reason});
        if source.name == "double-tap" {
            let armed = match source.path.as_deref().and_then(Path::parent).and_then(Path::parent) {
                Some(device) => sys.attribute(&device.join("gesture_wake_armed"))?,
                None => None,
            };
            entry["gesture_armed"] = json!(match armed.as_deref() { Some("1") => Some(true), Some("0") => Some(false), _ => None });
        }
        result.push(entry);
    }
    if result.is_empty() { return Err("Unknown wake source".into()); }
    Ok(json!({"scope": "device_wake_permission", "board_compatible": identity(&sys),
        "physical_acceptance": null, "sources": result}))
}

fn write_wake(source: &Source, enabled: bool) -> Result<(), String> {
    let path = source.path.as_deref().ok_or_else(|| format!("Wake control unavailable: {}: {}",
        source.name, source.reason.unwrap_or(UNAVAILABLE)))?;
    const ATTRIBUTE: &str = "Wake permission is not a sysfs attribute";
    let mut file = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW)
        .open(path).map_err(|_| ATTRIBUTE)?;
    let mut format = MaybeUninit::<libc::statfs>::uninit();
    // fstatfs initializes format on success. SYSFS_MAGIC comes from linux/magic.h.
    if unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
        || unsafe { format.assume_init() }.f_type != 0x6265_6572 {
        return Err(ATTRIBUTE.into());
    }
    file.write_all(value(enabled)).map_err(|_| "Write failed")?;
    if !state::read_bounded(path, 32).is_ok_and(|bytes| bytes == value(enabled)) {
        return Err("Wake permission readback differs".into());
    }
    Ok(())
}

fn device() -> Result<Sysfs, String> {
    state::require_root()?;
    let sys = Sysfs::new(Path::new("/sys"))?;
    if !identity(&sys) { return Err("Wake policy requires exact Uke / SM7675 identity".into()); }
    Ok(sys)
}

pub fn set(name: &str, enabled: bool) -> Result<(), String> {
    let sys = device()?;
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    let mut sources = inventory(&sys)?;
    let selected = sources.iter().position(|source| source.name == name).ok_or("Unknown wake source")?;
    let previous = sources[selected].enabled;
    sources[selected].enabled = enabled;
    if !recovery_key(&sources) { return Err("At least one recovery key must remain enabled".into()); }
    let source = &sources[selected];
    let result = write_wake(source, enabled).and_then(|()| state::atomic_write(&directory.join(format!("wake-{name}")), value(enabled)));
    if result.is_err() && source.path.is_some() && write_wake(source, previous).is_err() {
        return Err("Wake update and rollback failed; inspect wake status before suspending".into());
    }
    result
}

fn apply_changes(previous: &[Source], requested: &[Source], mut write: impl FnMut(&Source, bool) -> Result<(), String>) -> Result<(), String> {
    if !recovery_key(requested) { return Err("Saved policy disables every recovery key".into()); }
    let result = (|| {
        for enabled in [true, false] {
            for (prior, next) in previous.iter().zip(requested) {
                if next.path.is_some() && next.enabled == enabled && prior.enabled != enabled { write(next, enabled)?; }
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let mut restored = true;
        for enabled in [true, false] {
            for source in previous.iter().filter(|source| source.path.is_some() && source.enabled == enabled) {
                if write(source, enabled).is_err() { restored = false; }
            }
        }
        if !restored { return Err("Wake policy and rollback failed; inspect wake status before suspending".into()); }
    }
    result
}

pub fn apply() -> Result<(), String> {
    let sys = device()?;
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    let previous = inventory(&sys)?;
    let mut requested = previous.clone();
    for source in &mut requested {
        let policy = directory.join(format!("wake-{}", source.name));
        if policy.try_exists().map_err(|error| error.to_string())? {
            source.enabled = match state::read_bounded(&policy, 32).ok().as_deref() {
                Some(b"enabled\n") => true,
                Some(b"disabled\n") => false,
                _ => return Err("Invalid saved wake permission".into()),
            };
            if source.path.is_none() { return Err(format!("Saved wake source is no longer available: {}", source.name)); }
        } else if matches!(source.name.as_str(), "bluetooth-uart" | "lid-open" | "usb-host" | "double-tap")
            || source.name.starts_with("usb-device-") {
            source.enabled = true;
        }
    }
    apply_changes(&previous, &requested, write_wake)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_tap_follows_one_bound_touchscreen_across_spi_bus_numbers() {
        use crate::install_profile::stored::tests::Scratch;
        use std::{fs, os::unix::fs::symlink};

        let scratch = Scratch::new();
        let sys = scratch.0.join("sys");
        let bus = sys.join("bus/spi");
        let touch = sys.join("devices/platform/touch");
        let native = bus.join("drivers/nt36532-uke-touch");
        let legacy = bus.join("drivers/nt36532-uke-thp");
        for dir in [&native, &legacy, &bus.join("devices"), &touch.join("power"), &touch.join("of_node"),
            &sys.join("firmware/devicetree/base")] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(sys.join("firmware/devicetree/base/compatible"), b"xiaomi,uke\0qcom,sm7675\0").unwrap();
        let entry = bus.join("devices/spi1.0");
        symlink(&touch, &entry).unwrap();
        symlink(&native, touch.join("driver")).unwrap();
        let armed = touch.join("gesture_wake_armed");
        let permission = touch.join("power/wakeup");
        let compatible = touch.join("of_node/compatible");
        let read = || status(&sys, Some("double-tap")).unwrap()["sources"][0].clone();
        fs::write(&permission, "enabled\n").unwrap();
        fs::write(&armed, "1\n").unwrap();
        assert_eq!(read()["control_available"], false);
        fs::write(&compatible, b"novatek,nt36532-uke-touch\0").unwrap();
        assert_eq!(read(), json!({"name":"double-tap","enabled":true,"control_available":true,
            "gesture_armed":true,"reason":null}));
        fs::write(&permission, "disabled\n").unwrap();
        assert_eq!(read()["enabled"], false);
        assert_eq!(read()["gesture_armed"], true);
        fs::write(&armed, "0\n").unwrap();
        assert_eq!(read()["gesture_armed"], false);
        let other = bus.join("devices/spi12.0");
        symlink(&touch, &other).unwrap();
        assert_eq!(read()["reason"], "ambiguous_input_provider");
        fs::remove_file(&entry).unwrap();
        assert_eq!(read()["control_available"], true);
        fs::write(&armed, "2\n").unwrap();
        assert_eq!(read()["control_available"], false);
        fs::write(&armed, "1\n").unwrap();
        fs::write(&compatible, b"novatek,other\0").unwrap();
        assert_eq!(read()["control_available"], false);
        fs::remove_file(&compatible).unwrap();
        fs::remove_file(touch.join("driver")).unwrap();
        symlink(&legacy, touch.join("driver")).unwrap();
        assert_eq!(read()["control_available"], true);
        fs::remove_file(&permission).unwrap();
        fs::write(sys.join("devices/other"), "enabled\n").unwrap();
        symlink(sys.join("devices/other"), &permission).unwrap();
        assert_eq!(read()["control_available"], false);
    }


    #[test]
    fn keeps_a_recovery_key_enabled_and_replays_original_order_after_failure() {
        let mut power = Source::new("power-key", UNAVAILABLE);
        power.path = Some("power".into());
        power.enabled = true;
        let mut volume = Source::new("volume-up", UNAVAILABLE);
        volume.path = Some("volume".into());
        let prior = [power, volume];
        let mut requested = prior.clone();
        requested[0].enabled = false;
        assert!(apply_changes(&prior, &requested, |_, _| panic!("unadmitted write")).is_err());
        requested[1].enabled = true;
        let mut events = Vec::new();
        assert!(apply_changes(&prior, &requested, |source, enabled| {
            events.push((source.name.clone(), enabled));
            if events.len() == 2 { Err("fixture failure".into()) } else { Ok(()) }
        }).is_err());
        assert_eq!(events, [("volume-up".to_owned(), true), ("power-key".to_owned(), false),
            ("power-key".to_owned(), true), ("volume-up".to_owned(), false)]);
    }
}
