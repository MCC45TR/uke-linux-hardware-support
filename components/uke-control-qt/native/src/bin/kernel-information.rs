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

fn helper_output(child: &mut Child, deadline: Instant) -> Result<Value, &'static str> {
    let mut stream = child.stdout.take().ok_or("helper_start_failed")?;
    let descriptor = stream.as_raw_fd();
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err("helper_start_failed");
    }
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

const CHARGE_HELPER_TIMEOUT: Duration = Duration::from_secs(5);

fn charge_helper_before(program: &str, arguments: &[&str], deadline: Instant) -> Value {
    let child = Command::new(program).args(arguments)
        .env_clear().env("PATH", "/usr/sbin:/usr/bin").env("LANG", "C.UTF-8")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).process_group(0).spawn();
    let Ok(mut child) = child else { return json!({"error": "helper_start_failed"}) };
    match helper_output(&mut child, deadline) {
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

fn charge_helper(program: &str, arguments: &[&str]) -> Value {
    charge_helper_before(program, arguments, Instant::now() + CHARGE_HELPER_TIMEOUT)
}

fn charge_settings(program: &str) -> Value {
    let deadline = Instant::now() + CHARGE_HELPER_TIMEOUT;
    let result = charge_helper_before(program, &["settings"], deadline);
    let interval = Duration::from_secs(1);
    // This fixed GET shares the fitted firmware's one-second read limit.
    if result["schema_version"] == 1
        && result["kind"] == "uke_charge_settings"
        && result["exit_status"] == 69
        && result["firmware_get_complete"] == false
        && result["firmware_set_performed"] == false
        && result["reason"] == "control_metadata_read_failed_uke_charge_settings_errno_11"
        && deadline.saturating_duration_since(Instant::now()) > interval
    {
        thread::sleep(interval);
        return charge_helper_before(program, &["settings"], deadline);
    }
    result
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

fn usb_liquid_detection(cache: &Value) -> &'static str {
    if cache["exit_status"] != 0 || cache["schema_version"] != 1
        || cache["kind"] != "uke_charge_protection_cache" || cache["metadata_only"] != true
        || cache["firmware_rpc_performed"] != false
    {
        return "unavailable";
    }
    if cache["wet_latched"] == true {
        return "latched";
    }
    if cache["fresh"] != true || cache["wet_latched"] != false {
        return "unavailable";
    }
    match (cache["reported_moisture_detection_enabled"].as_bool(),
        cache["reported_moisture"].as_bool())
    {
        (_, Some(true)) => "wet",
        (Some(true), Some(false)) => "enabled",
        (Some(false), Some(false)) => "firmware_disabled",
        _ => "unavailable",
    }
}

#[derive(Default)]
struct WiredChargingObservation {
    mode: Option<u32>,
    status: [Option<bool>; 2],
    meters: [Option<i32>; 3],
    hvdcp_type: Option<&'static str>,
    online: bool,
}

fn wired_charging_observation(
    provider: &Path,
    wired_online: impl Fn() -> Option<bool>,
) -> WiredChargingObservation {
    if wired_online() != Some(true) {
        return WiredChargingObservation::default();
    }
    let mode = attribute(&provider.join("uke_oem_charge_pump_mode_raw"))
        .as_str().and_then(|value| value.parse().ok());
    let status = [
        "uke_oem_charge_pump_primary_raw",
        "uke_oem_charge_pump_secondary_raw",
    ].map(|name| firmware_flag(provider, name));
    let meters = [
        "uke_oem_charge_pump_primary_ibus_raw",
        "uke_oem_charge_pump_secondary_ibus_raw",
        "uke_oem_charge_pump_vbus_raw",
    ].map(|name| attribute(&provider.join(name)).as_str()
        .and_then(|value| value.parse::<i32>().ok()).filter(|value| *value >= 0));
    // MiCode Uke USB_REAL_TYPE reports HVDCP and distinguishes its variants.
    // Report the firmware's type without inferring a wire handshake.
    let hvdcp_type = match attribute(&provider.join("uke_oem_usb_real_type_raw")).as_str()
        .and_then(|value| value.parse::<u8>().ok())
    {
        Some(0x80) => Some("hvdcp2"),
        Some(0x81) => Some("hvdcp3"),
        Some(0x82) => Some("hvdcp3p5"),
        Some(0x84) => Some("hvdcp3_class_b"),
        _ => None,
    };
    if wired_online() != Some(true) {
        return WiredChargingObservation::default();
    }
    WiredChargingObservation { mode, status, meters, hvdcp_type, online: true }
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
    let usb = sys.join("class/power_supply/qcom-battmgr-usb");
    let WiredChargingObservation { mode: pump_mode, status: [pump_primary, pump_secondary],
        meters: [pump_primary_ibus, pump_secondary_ibus, pump_vbus], hvdcp_type, online } =
        wired_charging_observation(&provider, || firmware_flag(&usb, "online"));
    let [connector, connector2] = connector_temperatures(sys);
    if charging_epoch(&provider) != Some(epoch)
        || ([short, pack, night, pump_primary, pump_secondary].iter().all(Option::is_none)
            && [pump_primary_ibus, pump_secondary_ibus, pump_vbus, connector, connector2]
                .iter().all(Option::is_none)
            && pump_mode.is_none() && hvdcp_type.is_none())
    {
        return json!({"available": false});
    }
    let wired_source = online.then(|| format!("{}:{}:{}", epoch[0], epoch[2], epoch[3]));
    json!({"available": true, "wired_source": wired_source, "cc_short_latched": short,
        "pack_authenticated": pack, "night_charging_enabled": night,
        "night_mode_available": night_mode_available,
        "charge_pump_mode_raw": pump_mode, "charge_pump_primary": pump_primary,
        "charge_pump_secondary": pump_secondary,
        "charge_pump_primary_ibus_raw": pump_primary_ibus,
        "charge_pump_secondary_ibus_raw": pump_secondary_ibus,
        "charge_pump_vbus_raw": pump_vbus,
        "reported_hvdcp_type": hvdcp_type,
        "connector_temperature_mc": connector, "connector2_temperature_mc": connector2})
}

// Match the one-shot manual ACM owner and UDC used by Uke Control. Never
// treat another gadget or a saved boot preference as an active session.
fn serial_status() -> Value {
    let profile = attribute(Path::new("/sys/firmware/devicetree/base/chosen/senemos,usb-profile"));
    if profile != "typec-v1" { return Value::Null; }
    let roles = directories(Path::new("/sys/class/usb_role"));
    let device = matches!(roles.as_slice(), [(_, path)] if attribute(&path.join("role")) == "device");
    let partner = Path::new("/sys/class/typec/port0-partner").exists();
    let owner = Path::new("/run/senemos-uke/usb-gadget-profile");
    let owned = match bounded(owner, 64) {
        Ok(data) if data == b"manual-acm\n" => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        _ => return Value::Null,
    };
    let bound = attribute(Path::new("/sys/kernel/config/usb_gadget/uke_debug/UDC")).is_string();
    json!({"enabled": owned && bound, "owned": owned, "ready": device && partner && !bound && !owned})
}

// Read counters only. A raw IIO read can power the sensor and stall for seconds.
fn color_status(stats: &str) -> Option<&'static str> {
    let count = |key: &str| stats.split_ascii_whitespace().find_map(|entry| entry.strip_prefix(key))?.parse::<u64>().ok();
    if count("schema=")? != 1 { return None; }
    Some(if count("ready=")? != 1 { "missing" }
         else if count("published=")? > 0 {
             if count("malformed=")? > 0 || count("quality=")? > 0 { "mixed" } else { "observed" }
         }
         else if count("malformed=")? > 0 || count("quality=")? > 0 { "invalid" }
         else { "waiting" })
}

// Give the user an actionable hint after an in-session upgrade. Never
// substitute this advisory for the panel broker's identity checks.
fn stale_panel_session() -> bool {
    let Some(uid) = env::var("PKEXEC_UID").ok().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let scope = format!("/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/session.slice/plasma-kwin_wayland.service/cgroup.procs");
    let Ok(pids) = bounded(Path::new(&scope), 4096) else { return false };
    String::from_utf8_lossy(&pids).lines().take(64).filter_map(|s| s.parse::<u32>().ok()).any(|pid| {
        fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|path| {
            matches!(path.to_str(), Some("/usr/bin/kwin_wayland (deleted)" | "/usr/bin/uke-plasma-keyboard-rs (deleted)"))
        })
    })
}

fn front_color(sys: &Path) -> Option<&'static str> {
    for device in fs::read_dir(sys.join("bus/iio/devices")).ok()?.flatten() {
        if !device.file_name().as_encoded_bytes().starts_with(b"iio:device") { continue; }
        if bounded(&device.path().join("name"), 64).ok().as_deref() == Some(b"uke-ssc-front-color\n") {
            let stats = bounded(&device.path().join("ssc_stream_stats"), 512).ok()?;
            return color_status(std::str::from_utf8(&stats).ok()?);
        }
    }
    Some("missing")
}

#[test]
fn color_status_distinguishes_rejections_from_waiting() {
    assert_eq!(color_status("schema=1 ready=1 published=0 malformed=0 quality=0"), Some("waiting"));
    assert_eq!(color_status("schema=1 ready=1 published=0 malformed=42"), Some("invalid"));
    assert_eq!(color_status("schema=1 ready=1 published=1 malformed=42"), Some("mixed"));
    assert_eq!(color_status("schema=1 ready=1 published=1 quality=0 malformed=0"), Some("observed"));
    assert_eq!(color_status("schema=1 ready=0"), Some("missing"));
    assert_eq!(color_status("schema=2 ready=1 published=1"), None);
    assert_eq!(color_status("schema=1 ready=1"), None);
}

fn main() -> ExitCode {
    unsafe { libc::alarm(18) };
    let args: Vec<_> = env::args_os().skip(1).collect();
    let sys = Path::new("/sys");
    let data = match args.as_slice() {
        [argument] if argument == "quick-status" => {
            if unsafe { libc::geteuid() } != 0 { return ExitCode::from(77); }
            json!({"restartSession": stale_panel_session(), "colorSensor": front_color(sys), "serial": serial_status(), "night": charge_helper("/usr/bin/uke-control",
                &["--json", "charge", "night-status"])})
        }
        [argument] if argument == "dock" => dock(sys),
        [argument] if argument == "tag" => tag(sys, Path::new("/dev/fm-ntag")),
        [argument] if argument == "display-resources" => display_resources(sys),
        [argument] if argument == "charging" => {
            if unsafe { libc::geteuid() } != 0 {
                return ExitCode::from(77);
            }
            let program = "/usr/libexec/uke-charge-control";
            let settings = charge_settings(program);
            json!({"admission": charge_helper(program, &["admission"]), "settings": settings,
                "status": charge_helper(program, &["status"])})
        }
        [argument] if argument == "charging-observations" => {
            if unsafe { libc::geteuid() } != 0 {
                return ExitCode::from(77);
            }
            let mut observed = charging_observations(sys);
            if observed["available"] == true {
                let report = charge_helper("/usr/libexec/uke-charge-control", &["protection-status"]);
                observed["usb_liquid_detection"] = json!(usb_liquid_detection(&report));
            }
            observed
        }
        _ => return ExitCode::from(64),
    };
    println!("{}", json!({"schema": "org.uke.qt.kernel-information.v1", "data": data}));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn reports_only_bound_liquid_protection_cache() {
        let mut cache = json!({"exit_status": 0, "schema_version": 1,
            "kind": "uke_charge_protection_cache", "metadata_only": true,
            "firmware_rpc_performed": false, "fresh": true, "wet_latched": false,
            "reported_moisture_detection_enabled": false, "reported_moisture": false});
        assert_eq!(usb_liquid_detection(&cache), "firmware_disabled");
        cache["reported_moisture"] = json!(true);
        assert_eq!(usb_liquid_detection(&cache), "wet");
        cache["reported_moisture_detection_enabled"] = json!(true);
        cache["reported_moisture"] = json!(false);
        assert_eq!(usb_liquid_detection(&cache), "enabled");
        cache["fresh"] = json!(false);
        assert_eq!(usb_liquid_detection(&cache), "unavailable");
        cache["wet_latched"] = json!(true);
        assert_eq!(usb_liquid_detection(&cache), "latched");
        cache["firmware_rpc_performed"] = json!(true);
        assert_eq!(usb_liquid_detection(&cache), "unavailable");
        cache["firmware_rpc_performed"] = json!(false);
        cache["exit_status"] = json!(69);
        assert_eq!(usb_liquid_detection(&cache), "unavailable");
        assert_eq!(usb_liquid_detection(&json!({})), "unavailable");
    }

    #[test]
    fn retries_only_the_read_only_settings_rate_limit_once() {
        let fixture = env::temp_dir().join(format!("uke-qt-settings-retry-{}", std::process::id()));
        fs::create_dir(&fixture).unwrap();
        let success = json!({"kind":"uke_charge_settings", "firmware_get_complete":true,
            "firmware_set_performed":false, "reported_start_percent":70, "reported_end_percent":90});
        let rate_limit = json!({"schema_version":1, "kind":"uke_charge_settings",
            "firmware_get_complete":false, "firmware_set_performed":false,
            "reason":"control_metadata_read_failed_uke_charge_settings_errno_11"});
        let mut stale = rate_limit.clone();
        stale["reason"] = json!("settings_epoch_or_time_changed");
        let mut write_observed = rate_limit.clone();
        write_observed["firmware_set_performed"] = json!(true);
        let script = r#"#!/bin/sh
set -eu
[ "$#" = 1 ]
[ "$1" = settings ]
if [ -f "$0.calls" ]; then
    printf '.\n' >> "$0.calls"
    cat "$0.second"
    case "$0" in */still-limited) exit 69 ;; *) exit 0 ;; esac
fi
printf '.\n' > "$0.calls"
cat "$0.first"
exit 69
"#;
        for (name, first, second, expected_calls, complete) in [
            ("rate-limit", &rate_limit, &success, 2, true),
            ("still-limited", &rate_limit, &rate_limit, 2, false),
            ("source-changed", &stale, &success, 1, false),
            ("write-observed", &write_observed, &success, 1, false),
        ] {
            let program = fixture.join(name);
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            fs::write(program.with_extension("first"), first.to_string()).unwrap();
            fs::write(program.with_extension("second"), second.to_string()).unwrap();
            let value = charge_settings(program.to_str().unwrap());
            assert_eq!(fs::read_to_string(program.with_extension("calls")).unwrap().lines().count(), expected_calls);
            assert_eq!(value["firmware_get_complete"], complete);
            assert_eq!(value["exit_status"], if complete { 0 } else { 69 });
        }
        fs::remove_dir_all(fixture).unwrap();
    }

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
        assert_eq!(charging_observations(&sys), json!({"available": true, "wired_source": null, "cc_short_latched": false,
            "pack_authenticated": true, "night_charging_enabled": null,
            "night_mode_available": false,
            "charge_pump_mode_raw": null, "charge_pump_primary": null, "charge_pump_secondary": null,
            "charge_pump_primary_ibus_raw": null, "charge_pump_secondary_ibus_raw": null,
            "charge_pump_vbus_raw": null,
            "reported_hvdcp_type": null,
            "connector_temperature_mc": null, "connector2_temperature_mc": 23976}));
        fs::write(provider.join("uke_oem_charge_pump_mode_raw"), "2\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_primary_raw"), "1\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_secondary_raw"), "4294967274\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_primary_ibus_raw"), "724\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_secondary_ibus_raw"), "0\n").unwrap();
        fs::write(provider.join("uke_oem_charge_pump_vbus_raw"), "4294967274\n").unwrap();
        let usb = sys.join("class/power_supply/qcom-battmgr-usb");
        fs::create_dir_all(&usb).unwrap();
        let online = usb.join("online");
        let real_type = provider.join("uke_oem_usb_real_type_raw");
        fs::write(&real_type, "130\n").unwrap();
        fs::write(&online, "0\n").unwrap();
        let offline = charging_observations(&sys);
        assert_eq!(offline["pack_authenticated"], true);
        assert!(offline["wired_source"].is_null());
        assert!(offline["charge_pump_mode_raw"].is_null());
        assert!(offline["charge_pump_primary"].is_null());
        assert!(offline["charge_pump_primary_ibus_raw"].is_null());
        assert!(offline["reported_hvdcp_type"].is_null());
        fs::write(&online, "unknown\n").unwrap();
        assert!(charging_observations(&sys)["charge_pump_primary"].is_null());
        fs::write(&online, "1\n").unwrap();
        let observations = charging_observations(&sys);
        assert_eq!(observations["wired_source"], "1998:1:5");
        assert_eq!(observations["charge_pump_mode_raw"], 2);
        assert_eq!(observations["charge_pump_primary"], true);
        assert!(observations["charge_pump_secondary"].is_null());
        assert_eq!(observations["charge_pump_primary_ibus_raw"], 724);
        assert_eq!(observations["charge_pump_secondary_ibus_raw"], 0);
        assert!(observations["charge_pump_vbus_raw"].is_null());
        assert_eq!(observations["reported_hvdcp_type"], "hvdcp3p5");
        for (code, expected) in [(128, Some("hvdcp2")), (129, Some("hvdcp3")),
            (130, Some("hvdcp3p5")), (132, Some("hvdcp3_class_b")), (131, None),
            (6, None), (u32::MAX, None)]
        {
            fs::write(&real_type, format!("{code}\n")).unwrap();
            assert_eq!(charging_observations(&sys)["reported_hvdcp_type"], json!(expected));
        }
        fs::write(provider.join("uke_oem_charge_pump_vbus_raw"), "5166\n").unwrap();
        assert_eq!(charging_observations(&sys)["charge_pump_vbus_raw"], 5166);
        let reads = std::cell::Cell::new(0);
        let detached = wired_charging_observation(&provider, || {
            reads.set(reads.get() + 1);
            Some(reads.get() == 1)
        });
        assert_eq!(reads.get(), 2);
        assert!(!detached.online);
        assert_eq!(detached.mode, None);
        assert_eq!(detached.status, [None; 2]);
        assert_eq!(detached.meters, [None; 3]);
        assert_eq!(detached.hvdcp_type, None);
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
