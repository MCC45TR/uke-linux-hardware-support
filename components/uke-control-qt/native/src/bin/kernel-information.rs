// SPDX-License-Identifier: MIT

use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err(io::Error::other("kernel observation is too large"));
    }
    Ok(data)
}

fn attribute(path: &Path) -> Value {
    let Ok(data) = bounded(path, 4096) else { return Value::Null };
    let text = String::from_utf8_lossy(&data).trim().replace('\0', "");
    if text.is_empty() { Value::Null } else { text.into() }
}

fn fields(path: &Path, names: &[&str]) -> Value {
    Value::Object(names.iter().map(|name| ((*name).into(), attribute(&path.join(name)))).collect())
}

fn driver(path: &Path) -> String {
    path.join("driver").canonicalize().ok()
        .and_then(|driver| driver.file_name().map(|name| name.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn directories(path: &Path) -> Vec<(String, PathBuf)> {
    let mut entries: Vec<_> = fs::read_dir(path).into_iter().flatten().flatten()
        .filter_map(|entry| {
            let path = entry.path();
            path.is_dir().then(|| (entry.file_name().to_string_lossy().into_owned(), path))
        }).collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn dock(sys: &Path) -> Value {
    let usb_name = Regex::new(r"^[0-9]+-[0-9]+(?:\.[0-9]+)*$").unwrap();
    let port_name = Regex::new(r"^port[0-9]+$").unwrap();
    let usb_device_path = Regex::new(r"/usb[0-9]+/").unwrap();
    let devices: Vec<_> = directories(&sys.join("bus/usb/devices")).into_iter()
        .filter(|(name, _)| usb_name.is_match(name)).take(64)
        .map(|(name, path)| {
            let mut item = fields(&path, &["product", "manufacturer", "idVendor", "idProduct",
                "speed", "version", "bDeviceClass", "bMaxPower", "authorized", "power/control",
                "power/runtime_status", "power/autosuspend_delay_ms"]);
            item["name"] = name.into();
            item["driver"] = driver(&path).into();
            item
        }).collect();
    let ports: Vec<_> = directories(&sys.join("class/typec")).into_iter()
        .filter(|(name, _)| port_name.is_match(name)).take(8)
        .map(|(name, path)| {
            let mut item = fields(&path, &["data_role", "power_role", "power_operation_mode",
                "usb_power_delivery_revision", "usb_typec_revision", "preferred_role"]);
            item["partner"] = path.join(format!("{name}-partner")).exists().into();
            item["owner"] = driver(&path.join("device")).into();
            item["name"] = name.into();
            item
        }).collect();
    let roles: Vec<_> = directories(&sys.join("class/usb_role")).into_iter().take(8)
        .map(|(name, path)| {
            let mut item = fields(&path, &["role"]);
            item["name"] = name.into();
            item
        }).collect();
    let networks: Vec<_> = directories(&sys.join("class/net")).into_iter()
        .filter(|(_, path)| path.join("device").canonicalize().is_ok_and(|device| {
            usb_device_path.is_match(&device.to_string_lossy())
        })).take(16)
        .map(|(name, path)| {
            let mut item = fields(&path, &["operstate", "carrier", "speed", "duplex", "mtu",
                "statistics/rx_bytes", "statistics/tx_bytes", "statistics/rx_errors",
                "statistics/tx_errors", "statistics/rx_dropped", "statistics/tx_dropped"]);
            item["name"] = name.into();
            item["driver"] = driver(&path.join("device")).into();
            item
        }).collect();
    let displays: Vec<_> = directories(&sys.join("class/drm")).into_iter()
        .filter(|(name, _)| name.contains("-DP-") || name.contains("-HDMI-A-")).take(16)
        .map(|(name, path)| {
            let mut item = fields(&path, &["status", "enabled", "modes", "dpms"]);
            if let Some(modes) = item["modes"].as_str() {
                let mut seen = HashSet::new();
                item["modes"] = modes.split('\n').filter(|line| !line.is_empty() && seen.insert(*line))
                    .collect::<Vec<_>>().join("\n").into();
            }
            item["name"] = name.into();
            item
        }).collect();
    let profile = attribute(&sys.join("firmware/devicetree/base/chosen/senemos,usb-profile"));
    let kernel_managed = profile == "typec-v1" && ports.len() == 1
        && ports[0]["owner"] == "ucsi_glink.pmic_glink_ucsi";
    json!({"devices": devices, "ports": ports, "networks": networks, "displays": displays,
           "roles": roles, "usb_profile": profile, "kernel_managed": kernel_managed})
}

fn display_resources(sys: &Path) -> Value {
    let internal = Regex::new(r"^card([0-9]+)-DSI-[0-9]+$").unwrap();
    for (name, _) in directories(&sys.join("class/drm")) {
        let Some(matched) = internal.captures(&name) else { continue };
        let path = sys.join("kernel/debug/dri").join(&matched[1]).join("state");
        if let Ok(data) = bounded(&path, 65536) {
            let resources = resource_mapping(&String::from_utf8_lossy(&data));
            if !resources.is_empty() {
                return json!({"available": true, "resources": resources});
            }
        }
    }
    json!({"available": false})
}

fn resource_mapping(state: &str) -> Vec<Value> {
    let crtc_line = Regex::new(r"^crtc\[([0-9]+)\]: (crtc-[0-9]+)$").unwrap();
    let connector_line = Regex::new(r"^connector\[[0-9]+\]: ([\w-]{1,48})$").unwrap();
    let resource_line = Regex::new(r"^\s*(dsc|mixer)=([0-9# \-]+)$").unwrap();
    let mut crtcs = BTreeMap::new();
    let mut outputs = BTreeMap::<&str, Vec<&str>>::new();
    let mut connector = None;
    let mut resources = Vec::new();
    let mut mapping = false;
    for line in state.split('\n') {
        if let Some(matched) = crtc_line.captures(line) {
            if let Ok(id) = matched[1].parse::<i32>() {
                crtcs.insert(id, matched.get(2).unwrap().as_str());
            }
        }
        if let Some(matched) = connector_line.captures(line) {
            connector = Some(matched.get(1).unwrap().as_str());
        }
        if let Some(crtc) = line.trim().strip_prefix("crtc=") {
            if let Some(name) = connector.take().filter(|_| crtc.starts_with("crtc-")) {
                outputs.entry(crtc).or_default().push(name);
            }
        }
        mapping |= line == "resource mapping:";
        if !mapping {
            continue;
        }
        let Some(matched) = resource_line.captures(line) else { continue };
        let slots: Vec<_> = matched[2].split_ascii_whitespace().collect();
        if slots.len() > 32 {
            continue;
        }
        for (index, owner) in slots.into_iter().enumerate() {
            let crtc = match owner {
                "#" => "",
                _ => {
                    let Some(crtc) = owner.parse::<i32>().ok().and_then(|id| crtcs.get(&id)) else { continue };
                    crtc
                }
            };
            resources.push(json!({"type": &matched[1], "index": index, "occupied": owner != "#",
                "crtc": crtc, "outputs": outputs.get(crtc).map(Vec::as_slice).unwrap_or_default()}));
        }
    }
    resources
}

fn tag(sys: &Path, device: &Path) -> Value {
    let parent = sys.join("class/misc/fm-ntag/device").canonicalize().ok();
    let mut result = json!({"present": parent.is_some(),
        "driver": parent.as_deref().map(driver).unwrap_or_default(),
        "wakeup": parent.as_ref().map_or(Value::Null, |path| attribute(&path.join("power/wakeup"))),
        "runtime_status": parent.as_ref().map_or(Value::Null, |path| attribute(&path.join("power/runtime_status")))});
    match tag_info(device) {
        Ok(info) => {
            result["info_errno"] = 0.into();
            if info[0] == 1 && info[2] <= 256 {
                result["abi"] = info[0].into();
                result["memory_read"] = (info[1] & 2 != 0).into();
                result["rf_events"] = (info[1] & 4 != 0).into();
                result["wakeup_capable"] = (info[1] & 8 != 0).into();
            }
        }
        Err(error) => result["info_errno"] = error.raw_os_error().unwrap_or(libc::EIO).into(),
    }
    result
}

fn tag_info(device: &Path) -> io::Result<[u32; 8]> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(device)?;
    if !file.metadata()?.file_type().is_char_device() {
        return Err(io::Error::from_raw_os_error(libc::ENODEV));
    }
    let mut info = [0u32; 8];
    // FM19511 UAPI INFO is _IOR('F', 0x70, 32) on the supported Linux targets.
    if unsafe { libc::ioctl(file.as_raw_fd(), 0x8020_4670, info.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

fn helper_output(child: &mut Child) -> Result<Value, &'static str> {
    let mut stream = child.stdout.take().ok_or("helper_start_failed")?;
    let descriptor = stream.as_raw_fd();
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err("helper_start_failed");
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut data = Vec::new();
    let mut eof = false;
    while Instant::now() < deadline {
        let mut buf = [0u8; 4096];
        if !eof {
            match stream.read(&mut buf) {
                Ok(0) => eof = true,
                Ok(n) => {
                    if n > 65536 - data.len() {
                        return Err("helper_output_too_large");
                    }
                    data.extend_from_slice(&buf[..n]);
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => return Err("helper_invalid_output"),
            }
        }
        if eof {
            if let Some(status) = child.try_wait().map_err(|_| "helper_invalid_output")? {
                let mut value: Value = serde_json::from_slice(&data).map_err(|_| "helper_invalid_output")?;
                let object = value.as_object_mut().filter(|object| !object.is_empty())
                    .ok_or("helper_invalid_output")?;
                object.insert("exit_status".into(), status.code().unwrap_or(1).into());
                return Ok(value);
            }
            thread::sleep(Duration::from_millis(10));
        } else {
            let mut poll = libc::pollfd { fd: descriptor, events: libc::POLLIN, revents: 0 };
            let remaining = deadline.saturating_duration_since(Instant::now()).as_millis() as i32;
            unsafe { libc::poll(&mut poll, 1, remaining) };
        }
    }
    Err("helper_timeout")
}

fn charge_helper(program: &str, arguments: &[&str]) -> Value {
    let child = Command::new(program).args(arguments)
        .env_clear().env("PATH", "/usr/sbin:/usr/bin").env("LANG", "C.UTF-8")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0).spawn();
    let Ok(mut child) = child else { return json!({"error": "helper_start_failed"}) };
    match helper_output(&mut child) {
        Ok(value) => value,
        Err(error) => {
            if child.try_wait().ok().flatten().is_none() {
                // The child has its own process group. Only this request's group is signalled.
                unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
                let _ = child.wait();
            }
            json!({"error": error})
        }
    }
}

fn charging_epoch(provider: &Path) -> Option<[u64; 4]> {
    let state = attribute(&provider.join("uke_usb_source_state"));
    let mut words = state.as_str()?.split_ascii_whitespace();
    let mut record = [0u64; 12];
    for field in &mut record {
        *field = words.next()?.parse().ok()?;
    }
    if words.next().is_some() || record[0] != 1 || record[1] == 0 {
        return None;
    }
    Some([record[1], record[2], record[3], record[4]])
}

fn firmware_flag(provider: &Path, name: &str) -> Option<bool> {
    match attribute(&provider.join(name)).as_str()? {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn connector_temperatures(sys: &Path) -> [Option<i32>; 2] {
    let mut readings = [None; 2];
    for (name, zone) in directories(&sys.join("class/thermal")).into_iter().take(128) {
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let index = match attribute(&zone.join("type")).as_str() {
            Some("conn_therm") => 0,
            Some("conn_therm2") => 1,
            _ => continue,
        };
        readings[index] = attribute(&zone.join("temp")).as_str()
            .and_then(|value| value.parse::<i32>().ok()).filter(|value| *value >= -273_150);
        if readings.iter().all(Option::is_some) {
            break;
        }
    }
    readings
}

fn charging_observations(sys: &Path) -> Value {
    let compatible = bounded(&sys.join("firmware/devicetree/base/compatible"), 4096)
        .unwrap_or_default();
    let names = || compatible.split(|byte| *byte == 0);
    let provider = sys.join("bus/auxiliary/devices/pmic_glink.power-supply.0");
    let bound = provider.join("driver").canonicalize().ok();
    let expected = sys.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
    if !names().any(|name| name == b"xiaomi,uke") || !names().any(|name| name == b"qcom,sm7675")
        || bound.as_deref() != Some(expected.as_path())
    {
        return json!({"available": false});
    }
    let Some(epoch) = charging_epoch(&provider) else { return json!({"available": false}) };
    let short = firmware_flag(&provider, "uke_oem_cc_short_vbus");
    let pack = firmware_flag(&provider, "uke_oem_pack_authentic");
    let night = firmware_flag(&provider, "uke_oem_night_charging_raw");
    let night_mode_available = night.is_some() && provider.join("uke_charge_night_mode").is_file()
        && sys == Path::new("/sys") && {
            let action = charge_helper("/usr/bin/uke-control",
                &["--json", "actions", "describe", "charge.night"]);
            action["id"] == "charge.night" && action["access"] == "root"
                && action["confirmation_required"] == true && action["exit_status"] == 0
        };
    let pump_mode = attribute(&provider.join("uke_oem_charge_pump_mode_raw"))
        .as_str().and_then(|value| value.parse::<u32>().ok());
    let pump_primary = firmware_flag(&provider, "uke_oem_charge_pump_primary_raw");
    let pump_secondary = firmware_flag(&provider, "uke_oem_charge_pump_secondary_raw");
    let [pump_primary_ibus, pump_secondary_ibus, pump_vbus] = [
        "uke_oem_charge_pump_primary_ibus_raw",
        "uke_oem_charge_pump_secondary_ibus_raw",
        "uke_oem_charge_pump_vbus_raw",
    ].map(|name| attribute(&provider.join(name)).as_str()
        .and_then(|value| value.parse::<i32>().ok()).filter(|value| *value >= 0));
    let [connector, connector2] = connector_temperatures(sys);
    if charging_epoch(&provider) != Some(epoch)
        || ([short, pack, night, pump_primary, pump_secondary].iter().all(Option::is_none)
            && [pump_primary_ibus, pump_secondary_ibus, pump_vbus, connector, connector2]
                .iter().all(Option::is_none)
            && pump_mode.is_none())
    {
        return json!({"available": false});
    }
    json!({"available": true, "cc_short_latched": short,
        "pack_authenticated": pack, "night_charging_enabled": night,
        "night_mode_available": night_mode_available,
        "charge_pump_mode_raw": pump_mode, "charge_pump_primary": pump_primary,
        "charge_pump_secondary": pump_secondary,
        "charge_pump_primary_ibus_raw": pump_primary_ibus,
        "charge_pump_secondary_ibus_raw": pump_secondary_ibus,
        "charge_pump_vbus_raw": pump_vbus,
        "connector_temperature_mc": connector, "connector2_temperature_mc": connector2})
}

fn main() -> ExitCode {
    unsafe { libc::alarm(18) };
    let args: Vec<_> = env::args_os().skip(1).collect();
    let sys = Path::new("/sys");
    let data = match args.as_slice() {
        [argument] if argument == "dock" => dock(sys),
        [argument] if argument == "tag" => tag(sys, Path::new("/dev/fm-ntag")),
        [argument] if argument == "display-resources" => display_resources(sys),
        [argument] if argument == "charging" => {
            if unsafe { libc::geteuid() } != 0 {
                return ExitCode::from(77);
            }
            let query = |argument| charge_helper("/usr/libexec/uke-charge-control", &[argument]);
            json!({"admission": query("admission"), "settings": query("settings"),
                "status": query("status")})
        }
        [argument] if argument == "charging-observations" => {
            if unsafe { libc::geteuid() } != 0 {
                return ExitCode::from(77);
            }
            charging_observations(sys)
        }
        _ => return ExitCode::from(64),
    };
    println!("{}", json!({"schema": "org.uke.qt.kernel-information.v1", "data": data}));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn reads_only_known_fitted_charging_flags() {
        let sys = env::temp_dir().join(format!("uke-qt-charging-flags-{}", std::process::id()));
        let dt = sys.join("firmware/devicetree/base");
        let provider = sys.join("bus/auxiliary/devices/pmic_glink.power-supply.0");
        let expected = sys.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        fs::create_dir_all(&dt).unwrap();
        fs::write(dt.join("compatible"), b"xiaomi,uke\0qcom,sm7675\0").unwrap();
        fs::create_dir_all(&provider).unwrap();
        fs::create_dir_all(&expected).unwrap();
        symlink(expected, provider.join("driver")).unwrap();
        let epoch = provider.join("uke_usb_source_state");
        fs::write(&epoch, "1 1998 6 1 5 1 1 1 1138 6 1 5\n").unwrap();
        fs::write(provider.join("uke_oem_cc_short_vbus"), "0\n").unwrap();
        fs::write(provider.join("uke_oem_pack_authentic"), "1\n").unwrap();
        fs::write(provider.join("uke_oem_night_charging_raw"), "4294967274\n").unwrap();
        let sensor = sys.join("class/thermal/thermal_zone0");
        fs::create_dir_all(&sensor).unwrap();
        fs::write(sensor.join("type"), "conn_therm2\n").unwrap();
        fs::write(sensor.join("temp"), "23976\n").unwrap();
        assert_eq!(charging_observations(&sys), json!({"available": true, "cc_short_latched": false,
            "pack_authenticated": true, "night_charging_enabled": null,
            "night_mode_available": false,
            "charge_pump_mode_raw": null, "charge_pump_primary": null, "charge_pump_secondary": null,
            "charge_pump_primary_ibus_raw": null, "charge_pump_secondary_ibus_raw": null,
            "charge_pump_vbus_raw": null,
            "connector_temperature_mc": null, "connector2_temperature_mc": 23976}));
        fs::write(provider.join("uke_oem_charge_pump_mode_raw"), "2\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_primary_raw"), "1\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_secondary_raw"), "4294967274\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_primary_ibus_raw"), "724\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_secondary_ibus_raw"), "0\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_vbus_raw"), "4294967274\n").unwrap();
        let observations = charging_observations(&sys);
        assert_eq!(observations["charge_pump_mode_raw"], 2);
        assert_eq!(observations["charge_pump_primary"], true);
        assert!(observations["charge_pump_secondary"].is_null());
        assert_eq!(observations["charge_pump_primary_ibus_raw"], 724);
        assert_eq!(observations["charge_pump_secondary_ibus_raw"], 0);
        assert!(observations["charge_pump_vbus_raw"].is_null());
        fs::write(provider.join("uke_oem_charge_pump_vbus_raw"), "5166\n").unwrap();
        assert_eq!(charging_observations(&sys)["charge_pump_vbus_raw"], 5166);
        fs::write(&epoch, "2 1998 6 1 5 1 1 1 1138 6 1 5\n").unwrap();
        assert_eq!(charging_observations(&sys), json!({"available": false}));
        fs::remove_dir_all(sys).unwrap();
    }

    #[test]
    fn associates_allocated_resources_with_the_correct_connector() {
        let state = "mixer=41\ncrtc[41]: crtc-0\nconnector[13]: DSI-1\n crtc=crtc-0\nresource mapping:\n mixer=41 - # 9\n";
        assert_eq!(resource_mapping(state), vec![
            json!({"type":"mixer", "index":0, "occupied":true, "crtc":"crtc-0", "outputs":["DSI-1"]}),
            json!({"type":"mixer", "index":2, "occupied":false, "crtc":"", "outputs":[]})
        ]);
    }
}
