// SPDX-License-Identifier: MIT

use super::{board_information, hardware_name, read, text};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::ffi::{c_char, CStr};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_SENSOR_MODELS: usize = 256;
const IIO_ROLES: [(&str, &str); 11] = [
    ("in_accel_", "acceleration"),
    ("in_anglvel_", "angular-velocity"),
    ("in_magn_", "magnetic-field"),
    ("in_proximity", "proximity"),
    ("in_illuminance", "ambient-light"),
    ("in_pressure", "pressure"),
    ("in_temp", "temperature"),
    ("in_gravity_", "gravity"),
    ("in_rot_", "orientation"),
    ("in_voltage", "voltage"),
    ("in_current", "current"),
];

fn directories(path: PathBuf, prefix: &str) -> Vec<PathBuf> {
    let mut result: Vec<_> = fs::read_dir(path).into_iter().flatten().filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with(prefix)))
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    result.sort_unstable();
    result
}

fn attributes(path: &Path) -> Vec<String> {
    fs::read_dir(path).into_iter().flatten().filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

fn panel(tree: &Path) -> Option<(String, String)> {
    for subsystem in directories(tree.join("soc"), "display-subsystem") {
        for dsi in directories(subsystem, "dsi@") {
            let mut selected = None;
            for device in directories(dsi, "panel@") {
                let compatible = hardware_name(&device.join("compatible"));
                if compatible.is_empty() || hardware_name(&device.join("status")) == "disabled" {
                    continue;
                }
                if selected.as_ref().is_some_and(|(model, _)| model != &compatible) {
                    selected = None;
                    break;
                }
                let manufacturer = hardware_name(&device.join("manufacturer"));
                selected = Some((compatible, manufacturer));
            }
            if let Some((model, manufacturer)) = selected {
                let manufacturer = if manufacturer.is_empty() {
                    match model.as_str() {
                        "xiaomi,o82-42-02-0b" => "CSOT".to_owned(),
                        "xiaomi,o82-36-02-0a" => "Tianma".to_owned(),
                        _ => manufacturer,
                    }
                } else {
                    manufacturer
                };
                return Some((model, manufacturer));
            }
        }
    }
    None
}

fn sysfs_number(path: &Path) -> Option<u64> {
    let bytes = read(path, 64);
    let value = std::str::from_utf8(bytes.trim_ascii()).ok()?;
    if let Some(hex) = value.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
}

fn ufs_health(controller: &Path, scsi_errors: &BTreeMap<String, u64>) -> Value {
    let number = |name: &str| sysfs_number(&controller.join(name));
    let wb_flag = read(&controller.join("flags/wb_enable"), 16);
    let write_booster_enabled = match wb_flag.trim_ascii() {
        b"true" => Some(true),
        b"false" => Some(false),
        _ => None,
    };
    json!({
        "life_time_a": number("health_descriptor/life_time_estimation_a").filter(|&x| (1..=11).contains(&x)),
        "life_time_b": number("health_descriptor/life_time_estimation_b").filter(|&x| (1..=11).contains(&x)),
        "pre_eol": number("health_descriptor/eol_info").filter(|&x| (1..=3).contains(&x)),
        "write_booster_enabled": write_booster_enabled,
        "write_booster_life_time": number("attributes/wb_life_time_est").filter(|&x| (1..=10).contains(&x)),
        "write_booster_free_tenths": number("attributes/wb_avail_buf").filter(|&x| x <= 10),
        "critical_health_events": number("critical_health"),
        "uic_link_errors": number("uic_link_error_count"),
        "scsi_io_errors": scsi_errors,
    })
}

struct UfsInventory {
    model: String,
    capacity: Option<u64>,
    health: Option<Value>,
    logical_units: Vec<Value>,
}

fn ufs(sys: &Path) -> UfsInventory {
    let mut model = String::new();
    let mut sectors = Some(0_u64);
    let mut controllers = HashSet::new();
    let mut scsi_errors = BTreeMap::new();
    let mut logical_units = Vec::new();
    for disk in directories(sys.join("class/block"), "") {
        let device = disk.join("device");
        if disk.join("partition").exists() {
            continue;
        }
        let Ok(device) = device.canonicalize() else { continue };
        let Some(controller) = device.ancestors().find(|path| path.file_name().and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".ufshc") || name.ends_with(".ufs"))) else { continue };
        if !controller.starts_with(sys) {
            continue;
        }
        controllers.insert(controller.to_owned());
        if model.is_empty() {
            let vendor = hardware_name(&device.join("vendor"));
            let product = hardware_name(&device.join("model"));
            model = format!("{vendor} {product}").trim().to_owned();
        }
        let size = sysfs_number(&disk.join("size")).filter(|&count| count < (1_u64 << 36));
        if let Some(count) = size {
            sectors = sectors.and_then(|total| total.checked_add(count));
        }
        if let Some(name) = disk.file_name().and_then(|name| name.to_str()) {
            if let Some(errors) = sysfs_number(&device.join("ioerr_cnt")) {
                scsi_errors.insert(name.to_owned(), errors);
            }
            if sysfs_number(&device.join("type")) == Some(0) {
                let logical_block_bytes = sysfs_number(&disk.join("queue/logical_block_size"))
                    .filter(|bytes| (512..=65536).contains(bytes) && bytes.is_power_of_two());
                logical_units.push(json!({
                    "name": name,
                    "capacity_bytes": size.filter(|&sectors| sectors != 0).map(|sectors| sectors * 512),
                    "logical_block_bytes": logical_block_bytes,
                }));
            }
        }
    }
    let capacity = sectors.filter(|&total| total != 0).and_then(|total| total.checked_mul(512))
        .filter(|&total| i64::try_from(total).is_ok());
    let health = controllers.iter().next().filter(|_| controllers.len() == 1)
        .map(|controller| ufs_health(controller, &scsi_errors));
    UfsInventory { model, capacity, health, logical_units }
}

fn wireless(devices: PathBuf, wifi: bool) -> Option<String> {
    for device in directories(devices, if wifi { "" } else { "hci" }) {
        if wifi && !device.join("phy80211").exists() {
            continue;
        }
        let raw = read(&device.join("device/of_node/compatible"), 256);
        let mut identifiers = raw.split(|byte| *byte == 0);
        let first = identifiers.clone().next().unwrap_or_default().trim_ascii();
        if let Some(chip) = identifiers.find(|name| name.starts_with(b"qcom,")) {
            return Some(String::from_utf8_lossy(chip).into_owned());
        }
        if !first.is_empty() {
            return Some(String::from_utf8_lossy(first).into_owned());
        }
    }
    None
}

fn component_inventory(sys: &Path) -> Vec<Value> {
    let mut parts = Vec::new();
    let mut add = |key: &str, model: &str, role: &str, manufacturer: Option<&str>, capacity: Option<u64>| {
        if !model.is_empty() {
            parts.push(json!({"key":key,"model":model,"role":role,"manufacturer":manufacturer,"capacity_bytes":capacity}));
        }
    };
    if let Some((model, manufacturer)) = panel(&sys.join("firmware/devicetree/base")) {
        add("display-panel", &model, "display-panel", Some(&manufacturer), None);
    }
    let touch = directories(sys.join("bus/spi/devices"), "").into_iter()
        .map(|entry| hardware_name(&entry.join("of_node/compatible")))
        .find(|model| model.to_ascii_lowercase().contains("touch")).unwrap_or_default();
    add("touch-controller", &touch, "touch-controller", None, None);
    let storage = ufs(sys);
    add("ufs-storage", &storage.model, "ufs-storage", None, storage.capacity);
    if let Some(model) = wireless(sys.join("class/net"), true) {
        add("wifi", &model, "wifi", None, None);
    }
    if let Some(model) = wireless(sys.join("class/bluetooth"), false) {
        add("bluetooth", &model, "bluetooth", None, None);
    }
    let battery = hardware_name(&sys.join("class/power_supply/qcom-battmgr-bat/model_name"));
    if !battery.eq_ignore_ascii_case("unknown") {
        add("battery-pack", &battery, "battery-pack", None, None);
    }
    let graphics = directories(sys.join("class/drm"), "card").into_iter()
        .filter(|entry| entry.file_name().and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("card"))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())))
        .map(|entry| hardware_name(&entry.join("device/of_node/compatible")))
        .find(|model| model.starts_with("qcom,adreno-")).unwrap_or_default();
    add("graphics", &graphics, "graphics", None, None);

    let mut shown = HashSet::new();
    for device in directories(sys.join("bus/i2c/devices"), "") {
        let model = hardware_name(&device.join("of_node/compatible"));
        let role = match model.as_str() {
            "xiaomi,uke-wcd939x-typec" => "usb-audio",
            "xiaomi,uke-ktz8866-primary" => "backlight-primary",
            "xiaomi,uke-ktz8866-secondary" => "backlight-secondary",
            "foursemi,fs19xx" => "speaker-amplifier",
            "fm,fm19511" => "nfc-tag",
            "ovti,ov13b10" => "camera-sensor",
            _ => continue,
        };
        if shown.insert(model.clone()) {
            add(&format!("i2c-{model}"), &model, role, None, None);
        }
    }
    for device in directories(sys.join("bus/soundwire/devices"), "sdw:") {
        let model = device.join("driver").canonicalize().ok()
            .and_then(|path| path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_default();
        if !model.is_empty() && shown.insert(model.clone()) {
            add(&format!("soundwire-{model}"), &model, "audio-component", None, None);
        }
    }
    if let Some(part) = parts.iter_mut().find(|part| part["key"] == "ufs-storage") {
        if let Some(health) = storage.health {
            part["ufs_health"] = health;
        }
        if !storage.logical_units.is_empty() {
            part["ufs_logical_units"] = json!(storage.logical_units);
        }
    }
    parts
}

fn iio_roles(model: &str, attributes: &[String]) -> Vec<&'static str> {
    let named = match model {
        "uke-ssc-front-color" => Some("ambient-colour"),
        "uke-ssc-flicker" => Some("light-flicker"),
        "uke-ssc-magnetic-heading" => Some("magnetic-heading"),
        _ => None,
    };
    if let Some(role) = named {
        return vec![role];
    }
    let typed: Vec<_> = IIO_ROLES.iter()
        .filter(|(prefix, _)| attributes.iter().any(|field| field.starts_with(*prefix)))
        .map(|(_, role)| *role)
        .collect();
    if !typed.is_empty() {
        return typed;
    }
    vec![if model.contains("thermal-sensor") { "temperature" } else { "sensor-reading" }]
}

fn sensor_inventory(sys: &Path) -> BTreeMap<String, Vec<&'static str>> {
    let mut sensors = BTreeMap::<String, Vec<&str>>::new();
    let mut add = |model: &str, roles: &[&'static str]| {
        if model.is_empty() || roles.is_empty()
            || (sensors.len() >= MAX_SENSOR_MODELS && !sensors.contains_key(model))
        {
            return;
        }
        let functions = sensors.entry(model.to_owned()).or_default();
        for &role in roles {
            if !functions.contains(&role) {
                functions.push(role);
            }
        }
    };
    for device in directories(sys.join("bus/iio/devices"), "iio:device") {
        let model = hardware_name(&device.join("name"));
        add(&model, &iio_roles(&model, &attributes(&device)));
    }
    for device in directories(sys.join("class/hwmon"), "hwmon") {
        let model = hardware_name(&device.join("name"));
        let attributes = attributes(&device);
        for (prefix, role) in [("temp", "temperature"), ("in", "voltage"), ("curr", "current")] {
            if attributes.iter().any(|field| field.starts_with(prefix) && field.ends_with("_input")) {
                add(&model, &[role]);
            }
        }
    }
    for device in directories(sys.join("class/thermal"), "thermal_zone") {
        add(&hardware_name(&device.join("type")), &["temperature"]);
    }
    sensors
}

#[no_mangle]
pub extern "C" fn uke_qt_device_inventory() -> *mut c_char {
    let sys = Path::new("/sys");
    text(json!({
        "board": board_information(&sys.join("firmware/devicetree/base")),
        "components": component_inventory(sys),
        "sensors": sensor_inventory(sys),
    }).to_string())
}

fn safe_label(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\n' | '\t' => output.push(character),
            '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
                let _ = write!(output, "\\u{:04x}", u32::from(character));
            }
            _ => output.push(character),
        }
    }
    output
}

fn label(value: &Value) -> String {
    safe_label(value.as_str().unwrap_or_default())
}

fn runtime_label(value: &Value) -> String {
    // The previous Qt model capped hardware.status labels in QString code units.
    let bounded: Vec<_> = value.as_str().unwrap_or_default().encode_utf16().take(128).collect();
    safe_label(&String::from_utf16_lossy(&bounded))
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn card(key: &str, title: &str, roles: &[&str], rows: Vec<Value>) -> Value {
    json!({"key":key,"title":title,"roles":roles,"rows":rows})
}

fn optional_row(name: &str, value: &str) -> Vec<Value> {
    if value.is_empty() { Vec::new() } else { vec![json!({"title":name,"value":value})] }
}

fn bytes_row(name: &str, bytes: &Value) -> Vec<Value> {
    bytes.as_i64().filter(|&bytes| bytes > 0)
        .map(|bytes| vec![json!({"title":name,"bytes":bytes})]).unwrap_or_default()
}

fn hardware_cards(board: &Value, components: &Value, status: &Value) -> Vec<Value> {
    let identified = |key: &str| {
        board.get(key).map_or_else(|| runtime_label(&status["identity"][key]), label)
    };
    let mut cards = Vec::new();
    let model = board.get("model").map_or_else(|| identified("board"), label);
    if !model.is_empty() {
        cards.push(card("mainboard", &model, &[], optional_row("codename", &label(&board["codename"]))));
    }
    let soc = label(&board["soc"]);
    let processor = identified("processor");
    let processor = if processor.is_empty() { &soc } else { &processor };
    if !processor.is_empty() {
        cards.push(card("soc", processor, &["processor"], optional_row("chipset", &soc)));
    }
    let ram = identified("ram_type");
    if !ram.is_empty() {
        cards.push(card("memory", &ram, &["ram"], bytes_row("board-memory", &board["memory_bytes"])));
    }
    for part in items(components) {
        let title = label(&part["model"]);
        let Some(role) = part["role"].as_str().filter(|_| !title.is_empty()) else { continue };
        let mut rows = optional_row("manufacturer", &label(&part["manufacturer"]));
        rows.extend(bytes_row("capacity", &part["capacity_bytes"]));
        let mut component = card(&label(&part["key"]), &title, &[role], rows);
        if let Some(health) = part.get("ufs_health") {
            component["ufs_health"] = health.clone();
        }
        if let Some(logical_units) = part.get("ufs_logical_units") {
            component["ufs_logical_units"] = logical_units.clone();
        }
        cards.push(component);
    }
    for (category, field, role) in [
        ("soundwire", "driver", "audio-component"), ("video", "driver", "video-codec"), ("media", "name", "camera-device"),
    ] {
        let mut seen = HashSet::new();
        for model in items(&status[category]["devices"]).map(|device| runtime_label(&device[field])) {
            if !model.is_empty() && seen.insert(model.clone()) {
                cards.push(card(&format!("{category}-{model}"), &model, &[role], Vec::new()));
                if seen.len() == 32 {
                    break;
                }
            }
        }
    }
    cards
}

fn presentation(inventory: &Value, status: &Value) -> Value {
    let board = &inventory["board"];
    let hardware = hardware_cards(board, &inventory["components"], status);
    let mut sensor_entries: Vec<_> = inventory["sensors"].as_object().into_iter().flatten().collect();
    sensor_entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    let mut sensors = Vec::new();
    let mut temperatures = Vec::new();
    for (name, roles) in sensor_entries {
        let roles: Vec<_> = items(roles).filter_map(Value::as_str).collect();
        if roles.is_empty() {
            continue;
        }
        let name = safe_label(name);
        let entry = card(&format!("sensor-{name}"), &name, &roles, Vec::new());
        if roles == ["temperature"] {
            temperatures.push(entry);
        } else {
            sensors.push(entry);
        }
    }
    let mut accessories = Vec::new();
    for (key, field, role) in [
        ("pen", "pen_model", "compatible-pen"), ("keyboard", "keyboard_model", "compatible-keyboard"),
    ] {
        let name = board.get(field).map_or_else(|| runtime_label(&status["identity"][field]), label);
        if !name.is_empty() {
            accessories.push(card(key, &name, &[role], Vec::new()));
        }
    }
    let groups: Vec<_> = [("hardware", hardware), ("sensors", sensors),
        ("temperature-sensors", temperatures), ("compatible-accessories", accessories)]
        .into_iter().filter(|(_, cards)| !cards.is_empty())
        .map(|(title, cards)| json!({"title":title,"cards":cards})).collect();
    json!({"groups":groups})
}

/// # Safety
/// Both pointers must be null or point to readable, NUL-terminated UTF-8 JSON.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_device_information(
    inventory: *const c_char,
    status: *const c_char,
) -> *mut c_char {
    let parse = |raw: *const c_char| {
        if raw.is_null() { return Value::Null; }
        serde_json::from_slice(unsafe { CStr::from_ptr(raw) }.to_bytes()).unwrap_or(Value::Null)
    };
    text(presentation(&parse(inventory), &parse(status)).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn groups_hardware_from_the_board_and_limits_runtime_device_duplicates() {
        let inventory = json!({
            "board":{"model":"Uke","soc":"SM7675","processor":"","codename":"uke",
                     "ram_type":"LPDDR5","memory_bytes":8192,"pen_model":"Pen","keyboard_model":""},
            "components":[{"key":"ufs","model":"UFS","role":"ufs-storage","manufacturer":"Vendor",
                           "capacity_bytes":65536,"ufs_logical_units":[{"name":"sda","capacity_bytes":65536,"logical_block_bytes":4096}],
                           "ufs_health":{"pre_eol":1,"uic_link_errors":null}}],
            "sensors":{"ambient":["ambient-light"],"mixed":["temperature","voltage"],"pack":["temperature"]},
        });
        let mut devices = vec![json!({"driver":""}), json!({"driver":"name\u{202e}"}), json!({"driver":"name\\u202e"})];
        devices.extend((0..40).map(|index| json!({"driver":format!("codec-{index}")})));
        let status = json!({"identity":{"board":"fallback","processor":"fallback","keyboard_model":"fallback"},
                           "video":{"devices":devices},"media":{"devices":[{"name":"Camera"}]}});
        let view = presentation(&inventory, &status);
        let groups = view["groups"].as_array().unwrap();
        let cards = groups[0]["cards"].as_array().unwrap();
        assert_eq!(groups.iter().map(|group| group["title"].as_str().unwrap()).collect::<Vec<_>>(),
                   ["hardware", "sensors", "temperature-sensors", "compatible-accessories"]);
        assert_eq!(cards.len(), 37);
        assert_eq!(cards[0]["title"], "Uke");
        assert_eq!(cards[1]["title"], "SM7675");
        assert_eq!(cards[2]["rows"][0]["bytes"], 8192);
        assert_eq!(cards[3]["rows"][1]["bytes"], 65536);
        assert_eq!(cards[3]["ufs_logical_units"], inventory["components"][0]["ufs_logical_units"]);
        assert_eq!(cards[3]["ufs_health"], json!({"pre_eol":1,"uic_link_errors":null}));
        assert!(cards[4].get("ufs_logical_units").is_none());
        assert!(cards[4].get("ufs_health").is_none());
        assert_eq!(cards[4]["title"], "name\\u202e");
        assert_eq!(cards[35]["title"], "codec-30");
        assert_eq!(cards[36]["roles"], json!(["camera-device"]));
        assert_eq!(groups[1]["cards"][1]["roles"], json!(["temperature", "voltage"]));
        assert_eq!(groups[2]["cards"][0]["title"], "pack");
        assert_eq!(groups[3]["cards"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn uses_the_saved_hardware_status_before_inventory_is_available() {
        let name = "x".repeat(129);
        let status = json!({"identity":{"board":name,"processor":"CPU","ram_type":"RAM","keyboard_model":"Keyboard"}});
        let view = presentation(&Value::Null, &status);
        assert_eq!(view["groups"][0]["cards"][0]["title"], "x".repeat(128));
        assert_eq!(view["groups"][0]["cards"][1]["title"], "CPU");
        assert_eq!(view["groups"][0]["cards"][2]["title"], "RAM");
        assert_eq!(view["groups"][1]["cards"][0]["title"], "Keyboard");
        assert_eq!(presentation(&Value::Null, &Value::Null), json!({"groups":[]}));
    }

    #[test]
    fn identifies_fitted_components_and_counts_only_whole_ufs_devices() {
        let sys = std::env::temp_dir().join(format!("uke-qt-component-inventory-{}", std::process::id()));
        fs::create_dir(&sys).unwrap();
        let put = |path: &str, contents: &str| {
            let path = sys.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        };
        let panel = "firmware/devicetree/base/soc/display-subsystem@0/dsi@0";
        put(&format!("{panel}/panel@0/compatible"), "test,disabled\0");
        put(&format!("{panel}/panel@0/status"), "disabled\0");
        put(&format!("{panel}/panel@1/compatible"), "xiaomi,o82-42-02-0b\0");
        put("bus/spi/devices/spi0.0/of_node/compatible", "vendor,touch\0");
        put("devices/1d84000.ufshc/lun0/vendor", " VENDOR \n");
        put("devices/1d84000.ufshc/lun0/model", "UFS\n");
        put("devices/1d84000.ufshc/lun0/type", "0\n");
        put("devices/1d84000.ufshc/lun0/ioerr_cnt","0x3\n");
        put("devices/1d84000.ufshc/health_descriptor/life_time_estimation_a","0x01\n");
        put("devices/1d84000.ufshc/health_descriptor/life_time_estimation_b","0xFF\n");
        put("devices/1d84000.ufshc/health_descriptor/eol_info","0x02\n");
        put("devices/1d84000.ufshc/flags/wb_enable","false\n");
        put("devices/1d84000.ufshc/attributes/wb_avail_buf","0x0000000A\n");
        put("devices/1d84000.ufshc/uic_link_error_count","0\n");
        put("devices/1d84000.ufshc/critical_health","0\n");
        put("class/block/sda/size", "1024\n");
        put("class/block/sda/queue/logical_block_size", "4096\n");
        put("class/block/sda1/size", "768\n");
        put("class/block/sda1/partition", "1\n");
        for disk in ["sda", "sda1"] {
            symlink(sys.join("devices/1d84000.ufshc/lun0"), sys.join("class/block").join(disk).join("device")).unwrap();
        }
        put("devices/1d84000.ufshc/lun1/type", "0\n");
        put("class/block/sdb/size", "0\n");
        put("class/block/sdb/queue/logical_block_size", "3072\n");
        symlink(sys.join("devices/1d84000.ufshc/lun1"), sys.join("class/block/sdb/device")).unwrap();
        put("devices/usb/disk/type", "0\n");
        put("class/block/sdc/size", "8192\n");
        put("class/block/sdc/queue/logical_block_size", "512\n");
        symlink(sys.join("devices/usb/disk"), sys.join("class/block/sdc/device")).unwrap();
        put("class/net/wlan0/device/of_node/compatible", "vendor,board\0qcom,wcn6750\0");
        fs::create_dir(sys.join("class/net/wlan0/phy80211")).unwrap();
        put("class/power_supply/qcom-battmgr-bat/model_name", "Unknown\n");
        put("class/drm/card2/device/of_node/compatible", "qcom,adreno-732\0");
        for address in ["1-0010", "1-0011"] {
            put(&format!("bus/i2c/devices/{address}/of_node/compatible"), "fm,fm19511\0");
        }
        let inventory = component_inventory(&sys);
        assert_eq!(inventory.iter().map(|part| part["key"].as_str().unwrap()).collect::<Vec<_>>(),
            ["display-panel", "touch-controller", "ufs-storage", "wifi", "graphics", "i2c-fm,fm19511"]);
        assert_eq!(inventory[0]["manufacturer"], "CSOT");
        assert_eq!(inventory[2]["model"], "VENDOR UFS");
        assert_eq!(inventory[2]["ufs_health"], json!({
            "life_time_a":1,"life_time_b":null,"pre_eol":2,"write_booster_enabled":false,
            "write_booster_life_time":null,"write_booster_free_tenths":10,"scsi_io_errors":{"sda":3},
            "critical_health_events":0,"uic_link_errors":0,
        }));
        fs::remove_file(sys.join("devices/1d84000.ufshc/uic_link_error_count")).unwrap();
        assert!(component_inventory(&sys)[2]["ufs_health"]["uic_link_errors"].is_null());
        assert_eq!(inventory[2]["capacity_bytes"], 524288_u64);
        assert_eq!(inventory[2]["ufs_logical_units"], json!([
            {"name":"sda","capacity_bytes":524288,"logical_block_bytes":4096},
            {"name":"sdb","capacity_bytes":null,"logical_block_bytes":null},
        ]));
        assert_eq!(inventory[3]["model"], "qcom,wcn6750");
        put(&format!("{panel}/panel@2/compatible"), "test,ambiguous\0");
        assert!(super::panel(&sys.join("firmware/devicetree/base")).is_none());
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn retains_named_and_typed_sensor_roles_across_original_sysfs_providers() {
        let sys = std::env::temp_dir().join(format!("uke-qt-sensor-inventory-{}", std::process::id()));
        fs::create_dir(&sys).unwrap();
        let put = |path: &str, contents: &str| {
            let path = sys.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        };
        put("bus/iio/devices/iio:device0/name", "imu\n");
        put("bus/iio/devices/iio:device0/in_accel_x_raw", "100");
        put("bus/iio/devices/iio:device0/in_anglvel_y_raw", "100");
        put("bus/iio/devices/iio:device1/name", "uke-ssc-front-color\n");
        put("bus/iio/devices/iio:device1/in_illuminance_raw", "100");
        put("bus/iio/devices/iio:device2/name", "thermal-sensor-front\n");
        put("bus/iio/devices/iio:device3/name", "untyped\n");
        put("class/hwmon/hwmon0/name", "imu\n");
        put("class/hwmon/hwmon0/temp1_input", "30000");
        put("class/hwmon/hwmon0/in1_input", "1000");
        put("class/hwmon/hwmon1/name", "single\n");
        put("class/hwmon/hwmon1/curr1_label", "input");
        put("class/thermal/thermal_zone0/type", "imu\n");
        put("class/thermal/thermal_zone1/type", "single\n");
        let inventory = sensor_inventory(&sys);
        assert_eq!(inventory["imu"], ["acceleration", "angular-velocity", "temperature", "voltage"]);
        assert_eq!(inventory["uke-ssc-front-color"], ["ambient-colour"]);
        assert_eq!(inventory["thermal-sensor-front"], ["temperature"]);
        assert_eq!(inventory["untyped"], ["sensor-reading"]);
        assert_eq!(inventory["single"], ["temperature"]);
        fs::remove_dir_all(sys).unwrap();
    }
}
