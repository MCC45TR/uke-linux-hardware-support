// SPDX-License-Identifier: MIT

use crate::{boot, state, sysfs::Sysfs};
pub mod plan;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const DRIVER: &str = "msm-dp-display";
const STREAM: &str = "uke_dp_stream_state";
const LANE_LIMIT: &str = "uke_dp_lane_limit";
const COMPRESSION: &str = "uke_dp_dsc";

fn unsigned(value: &str) -> Option<u32> {
    state::decimal(value).ok()?.try_into().ok()
}

fn connector(name: &str) -> Option<(&str, &str)> {
    let (card, connector) = name.strip_prefix("card")?.split_once('-')?;
    if card.is_empty() || !card.bytes().all(|byte| byte.is_ascii_digit())
        || !(connector.starts_with("DSI-") || connector.starts_with("DP-"))
        || connector.len() >= 64
        || !connector.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_-.:".contains(&byte))
    {
        return None;
    }
    Some((card, connector))
}

fn active_bits(snapshot: &str) -> Option<Option<[u32; 3]>> {
    let mut words = snapshot.split_ascii_whitespace();
    let [version, active, component, pixel, wire] = ["version=", "active=", "bpc=", "bpp=", "dsc_bpp_x16="]
        .map(|key| words.next().and_then(|word| word.strip_prefix(key)).and_then(unsigned));
    let (component, pixel, wire) = (component?, pixel?, wire?);
    if words.next().is_some() || version != Some(1) {
        return None;
    }
    match active {
        Some(0) if [component, pixel, wire] == [0; 3] => Some(None),
        Some(1) if matches!(component, 6 | 8 | 10 | 12 | 16)
            && pixel == component * 3 && wire <= pixel * 16 => Some(Some([component, pixel, wire])),
        _ => None,
    }
}

pub fn bits(root: &Path) -> Result<Value, String> {
    let sysfs = Sysfs::new(root)?;
    let mut outputs = Vec::new();
    for path in sysfs.entries(&sysfs.root().join("sys/class/drm"))? {
        let Some((card, connector)) = path.file_name().and_then(|name| name.to_str()).and_then(connector) else {
            continue;
        };
        let (status, enabled) = (path.join("status"), path.join("enabled"));
        let connected = sysfs.attribute(&status)?;
        let enabled_before = sysfs.attribute(&enabled)?;
        let is_connected = connected.as_deref() == Some("connected");
        let mut values = None;
        let (active, reason) = if !is_connected || enabled_before.as_deref() != Some("enabled") {
            (Some(false), "output_inactive")
        } else {
            let snapshot = sysfs.root().join("sys/kernel/debug/dri").join(card).join(connector).join("output_bits");
            let result = if sysfs.resolve(&snapshot).is_some() {
                match sysfs.attribute(&snapshot)?.as_deref().and_then(active_bits) {
                    Some(bits @ Some(_)) => {
                        values = bits;
                        (Some(true), "available")
                    }
                    Some(None) => (Some(false), "output_inactive"),
                    None => (None, "invalid_driver_snapshot"),
                }
            } else {
                (None, "driver_snapshot_unavailable_use_sudo_or_update_kernel")
            };
            if sysfs.attribute(&status)? != connected || sysfs.attribute(&enabled)? != enabled_before {
                values = None;
                (None, "output_changed_during_snapshot")
            } else {
                result
            }
        };
        outputs.push(json!({"connector": connector, "connected": is_connected, "active": active,
            "bits_per_component": values.map(|bits| bits[0]), "bits_per_pixel": values.map(|bits| bits[1]),
            "dsc_bits_per_pixel_x16": values.map(|bits| bits[2]), "reason": reason}));
    }
    Ok(json!({"schema": "org.uke.control.display.bits.v1", "source": "kernel_active_stream", "outputs": outputs}))
}

fn driver_controls(sysfs: &Sysfs, attr: &str) -> Result<Vec<PathBuf>, String> {
    let mut controls = Vec::new();
    for device in sysfs.entries(&sysfs.root().join("sys/bus/platform/drivers").join(DRIVER))? {
        if sysfs.driver(&device).as_deref() != Some(DRIVER) {
            continue;
        }
        if let Some(control) = sysfs.resolve(&device.join(attr)).filter(|path| path.is_file()) {
            controls.push(control);
        }
    }
    Ok(controls)
}

pub(crate) fn pin_controls(sysfs: &Sysfs) -> Result<Vec<PathBuf>, String> {
    let mut controls = Vec::new();
    for path in sysfs.entries(&sysfs.root().join("sys/bus/typec/devices"))? {
        if !path.file_name().is_some_and(|name| name.to_string_lossy().contains("-partner."))
            || !matches!(sysfs.attribute(&path.join("svid"))?.as_deref(), Some("ff01" | "0xff01"))
            || sysfs.attribute(&path.join("active"))?.as_deref() != Some("yes")
        {
            continue;
        }
        if let Some(control) = sysfs.resolve(&path.join("displayport/pin_assignment")).filter(|path| path.is_file()) {
            controls.push(control);
        }
    }
    Ok(controls)
}

pub(crate) fn profile_pin(assignments: &str, profile: &str) -> Result<char, &'static str> {
    let desired = match profile {
        "usb3-display" => [b'D', b'F'],
        "display4" | "dual-display" => [b'C', b'E'],
        _ => return Err("INVALID_DISPLAY_PROFILE"),
    };
    let mut supported = Vec::new();
    let mut selected = None;
    for token in assignments.split_ascii_whitespace() {
        let (pin, current) = match token.as_bytes() {
            [pin @ b'A'..=b'F'] => (*pin, false),
            [b'[', pin @ b'A'..=b'F', b']'] => (*pin, true),
            _ => return Err("INVALID_PIN_ASSIGNMENTS"),
        };
        if supported.contains(&pin) || (current && selected.replace(pin).is_some()) {
            return Err("INVALID_PIN_ASSIGNMENTS");
        }
        supported.push(pin);
    }
    let selected = selected.ok_or("ACTIVE_PIN_ASSIGNMENT_UNAVAILABLE")?;
    if desired.contains(&selected) {
        return Ok(char::from(selected));
    }
    desired.into_iter().find(|candidate| supported.contains(candidate)).map(char::from)
        .ok_or("PROFILE_PIN_ASSIGNMENT_UNSUPPORTED")
}

fn stream_fields<const N: usize>(stream: &str, fields: [&str; N]) -> Result<[Option<u32>; N], ()> {
    let mut value = [None; N];
    for (key, raw) in stream.split_ascii_whitespace().filter_map(|word| word.split_once('=')) {
        if let Some(index) = fields.iter().position(|name| *name == key) {
            if value[index].replace(unsigned(raw).ok_or(())?).is_some() {
                return Err(());
            }
        }
    }
    Ok(value)
}

fn observed_link(sysfs: &Sysfs) -> Result<Value, String> {
    let mut value = Value::Null;
    for file in driver_controls(sysfs, STREAM)? {
        let raw = sysfs.attribute(&file)?.unwrap_or_default();
        let Ok(fields) = stream_fields(&raw, ["version", "active", "lanes", "rate_khz", "bpp", "mst_active"]) else {
            return Ok(Value::Null);
        };
        let [Some(1), Some(active), Some(lanes @ (1 | 2 | 4)), Some(rate @ (162000 | 270000 | 540000 | 810000)),
            Some(bpp), mst_active] = fields else { continue };
        let stream_bpp = match (mst_active, active, bpp) {
            (None | Some(0), 1, 18 | 24 | 30) => Some(bpp),
            // The link is shared in MST. The driver leaves its single-stream bpp field at zero.
            (Some(1), 1..=4, 0) => None,
            _ => continue,
        };
        if !value.is_null() {
            return Ok(Value::Null);
        }
        value = json!({"lanes": lanes, "rate_khz": rate, "bpp": stream_bpp, "active_streams": active,
            "mst_active": mst_active.map(|state| state == 1), "coherence": "sequential_driver_cache"});
    }
    Ok(value)
}

#[derive(Default)]
struct Mst {
    known: bool,
    driver: bool,
    sink: bool,
    active: bool,
    streams: u32,
}

impl Mst {
    fn refusal(&self) -> Option<&'static str> {
        match self {
            Self { known: false, .. } => Some("MST_STATE_UNAVAILABLE"),
            Self { driver: false, .. } => Some("MST_DRIVER_SUPPORT_UNAVAILABLE"),
            Self { streams: 0 | 1, .. } => Some("MST_STREAMS_UNAVAILABLE"),
            Self { sink: false, .. } => Some("SINK_MST_UNAVAILABLE"),
            _ => None,
        }
    }
}

pub(crate) fn mst_refusal(sysfs: &Sysfs) -> Result<Option<&'static str>, String> {
    Ok(mst(sysfs, &driver_controls(sysfs, LANE_LIMIT)?)?.refusal())
}

fn mst(sysfs: &Sysfs, controls: &[PathBuf]) -> Result<Mst, String> {
    let [control] = controls else { return Ok(Mst::default()); };
    let raw = compression_stream(sysfs, control)?;
    let fields = stream_fields(&raw, ["version", "mst_driver", "mst_max_streams", "sink_mst_capable", "mst_active"]);
    Ok(match fields {
        Ok([Some(1), Some(0), ..]) => Mst { known: true, ..Mst::default() },
        Ok([Some(1), Some(1), Some(streams @ 1..=4), Some(sink @ 0..=1), Some(active @ 0..=1)]) if active <= sink => {
            Mst { known: true, driver: true, sink: sink == 1, active: active == 1, streams }
        }
        _ => Mst::default(),
    })
}

pub fn profiles(root: &Path) -> Result<Value, String> {
    let sysfs = Sysfs::new(root)?;
    let pins = pin_controls(&sysfs)?;
    let limits = driver_controls(&sysfs, LANE_LIMIT)?;
    let mst = mst(&sysfs, &limits)?;
    let (interface, assignments) = match pins.as_slice() {
        [] => ("unavailable", None),
        [pin] => ("standard_typec_pin_assignment", sysfs.attribute(pin)?),
        _ => ("ambiguous", None),
    };
    let reason = mst.refusal().or_else(|| match pins.as_slice() {
        [] => Some("DP_ALTMODE_CONTROL_UNAVAILABLE"),
        [_] => profile_pin(assignments.as_deref().unwrap_or(""), "dual-display").err(),
        _ => Some("DP_ALTMODE_CONTROL_AMBIGUOUS"),
    });
    let (limit_available, limit) = match limits.as_slice() {
        [limit] => (true, sysfs.attribute(limit)?),
        _ => (false, None),
    };
    let link = observed_link(&sysfs)?;
    // Existing clients use observed_link as complete single-stream color telemetry.
    let (observed_link, observed_mst_link) = if link["mst_active"] == true {
        (Value::Null, link)
    } else {
        (link, Value::Null)
    };
    Ok(json!({"schema": "org.uke.control.display.profiles.v1", "live": sysfs.root() == Path::new("/"),
        "selection_interface": interface, "pin_assignments": assignments, "observed_link": observed_link,
        "observed_mst_link": observed_mst_link,
        "mst": {"state_available": mst.known, "driver_available": mst.known.then_some(mst.driver),
            "sink_capable": mst.driver.then_some(mst.sink), "active": mst.driver.then_some(mst.active),
            "max_streams": mst.driver.then_some(mst.streams)},
        "training_ceiling": {"available": limit_available, "values": [1, 2, 4], "current": limit,
            "requires_disconnected": true, "changes_typec_pin_assignment": false},
        "physical_validation": "NOT_ESTABLISHED", "persisted": false,
        "profiles": [
            {"id":"usb3-display", "requested_dp_lanes": 2, "usb3_lanes_reserved": true},
            {"id":"display4", "requested_dp_lanes": 4, "usb3_lanes_reserved": false,
                "usb2_fallback_verified": false, "ethernet_fallback_verified": false},
            {"id":"dual-display", "requested_dp_lanes": 4, "requires_mst": true,
                "available": reason.is_none(), "reason": reason}
        ]}))
}

fn compression_stream(sysfs: &Sysfs, control: &Path) -> Result<String, String> {
    let path = control.with_file_name(STREAM);
    Ok(sysfs.attribute(&path)?.unwrap_or_default())
}

fn stream_field(stream: &str, field: &str) -> Option<u32> {
    stream_fields(stream, [field]).ok()?[0]
}

fn compression_interface(stream: &str) -> Option<u32> {
    if !stream.is_empty() && stream_field(stream, "version") != Some(1) {
        return None;
    }
    if !stream.split_ascii_whitespace().any(|token| token.starts_with("dsc_control=")) {
        return Some(1);
    }
    (stream_field(stream, "version") == Some(1) && stream_field(stream, "dsc_control") == Some(2)).then_some(2)
}

pub fn compression_status(root: &Path) -> Result<Value, String> {
    let sysfs = Sysfs::new(root)?;
    let unavailable = |reason: &str| json!({"schema": "org.uke.control.display.compression.v1",
        "control_available": false, "reason": reason});
    let controls = driver_controls(&sysfs, COMPRESSION)?;
    let [control] = controls.as_slice() else {
        return Ok(unavailable(if controls.is_empty() { "kernel_control_unavailable" } else { "ambiguous_kernel_control" }));
    };
    let raw_policy = sysfs.attribute(control)?;
    let stream = compression_stream(&sysfs, control)?;
    let Some(interface) = compression_interface(&stream) else {
        return Ok(unavailable("unsupported_driver_interface"));
    };
    let policy = match raw_policy.as_deref() {
        Some("0") => "off",
        Some("1") => "on",
        Some("auto") if interface == 2 => "auto",
        _ => return Ok(unavailable("invalid_kernel_policy")),
    };
    let active = match (stream_field(&stream, "version"), stream_field(&stream, "active"), stream_field(&stream, "dsc_active")) {
        (Some(1), Some(0), Some(0)) => Some(false),
        (Some(1), Some(1), Some(dsc @ 0..=1)) => Some(dsc == 1),
        _ => None,
    };
    let node = control.parent().ok_or("Display control has no parent")?;
    Ok(json!({"schema":"org.uke.control.display.compression.v1", "control_available": true,
        "driver_interface_version": interface, "policy": policy, "requested": policy != "off",
        "forced": (interface == 2).then_some(policy == "on"), "dsc_active": active,
        "live_change_supported": interface == 2, "requires_disconnected": interface != 2, "persisted": false,
        "cached_driver_state": sysfs.object(node, &[STREAM])?, "physical_validation": "NOT_ESTABLISHED"}))
}

fn compression_value(policy: &str, interface: Option<u32>) -> Result<&'static str, String> {
    match (policy, interface) {
        (_, None) => Err("DP_COMPRESSION_INTERFACE_UNSUPPORTED".into()),
        ("auto", Some(2)) => Ok("auto"),
        ("auto", _) => Err("DP_COMPRESSION_AUTO_REQUIRES_INTERFACE_2".into()),
        ("on", _) => Ok("1"),
        ("off", _) => Ok("0"),
        _ => Err("DP_COMPRESSION_MUST_BE_AUTO_ON_OR_OFF".into()),
    }
}

pub(crate) fn request_receipt(control: &str, requested: &str) -> Value {
    json!({"schema": "org.uke.control.link.request.v1", "control": control, "requested": requested,
        "driver_readback_matched": true, "persisted": false, "physical_validation": "NOT_ESTABLISHED"})
}

pub fn set_link_control(operation: &str, requested: &str) -> Result<Value, String> {
    state::require_root()?;
    boot::require_board()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let (control, label, unavailable) = match operation {
        "lane-limit" => {
            if !matches!(requested, "1" | "2" | "4") {
                return Err("DP_LANE_LIMIT_MUST_BE_1_2_OR_4".into());
            }
            (LANE_LIMIT, "dp_lane_ceiling", "DP_LANE_LIMIT_UNAVAILABLE_OR_AMBIGUOUS")
        }
        "compression" => {
            if !matches!(requested, "auto" | "on" | "off") {
                return Err("DP_COMPRESSION_MUST_BE_AUTO_ON_OR_OFF".into());
            }
            (COMPRESSION, "dp_dsc_request", "DP_COMPRESSION_UNAVAILABLE_OR_AMBIGUOUS")
        }
        _ => return Err("Unknown DP link control".into()),
    };
    let nodes = driver_controls(&sysfs, control)?;
    let [node] = nodes.as_slice() else { return Err(unavailable.into()); };
    let value = if control == COMPRESSION {
        compression_value(requested, compression_interface(&compression_stream(&sysfs, node)?))?
    } else {
        requested
    };
    crate::sysfs::write_control(node, value)?;
    Ok(request_receipt(label, requested))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn rejects_malformed_stream_and_inactive_bandwidth() {
        assert_eq!(active_bits("version=1 active=1 bpc=10 bpp=30 dsc_bpp_x16=160"), Some(Some([10, 30, 160])));
        assert_eq!(active_bits("version=1 active=0 bpc=0 bpp=0 dsc_bpp_x16=0"), Some(None));
        for raw in ["version=1 active=0 bpc=0 bpp=1 dsc_bpp_x16=0",
            "version=1 active=1 bpc=+8 bpp=24 dsc_bpp_x16=0",
            "version=1 active=1 bpc=10 bpp=30 dsc_bpp_x16=481",
            "version=1 active=1 bpc=8 bpp=24 dsc_bpp_x16=0 bpc=8"] {
            assert_eq!(active_bits(raw), None);
        }
        assert_eq!(stream_fields("version=1 version=1", ["version"]), Err(()));
        assert_eq!(connector("card10-DP-4"), Some(("10", "DP-4")));
        assert_eq!(connector("card-HDMI-A-1"), None);
    }

    #[test]
    fn preserves_altmode_preference_and_compression_api_version() {
        assert_eq!(profile_pin("E [D] C F", "dual-display"), Ok('C'));
        assert_eq!(profile_pin("E [D] C F", "usb3-display"), Ok('D'));
        assert_eq!(profile_pin("D [F] C [E]", "usb3-display"), Err("INVALID_PIN_ASSIGNMENTS"));
        assert_eq!(compression_interface(""), Some(1));
        assert_eq!(compression_interface("version=1 dsc_control=2 active=1 dsc_active=0"), Some(2));
        assert_eq!(compression_interface("version=1 dsc_control=2 dsc_control=2"), None);
        assert!(compression_value("auto", Some(1)).is_err());
        assert_eq!(compression_value("auto", Some(2)), Ok("auto"));
    }

    #[test]
    fn reads_only_bound_driver_cache_and_reports_unknown_absent_snapshots() {
        let root = std::env::temp_dir().join(format!("ukectl-display-fixture-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let root = Fixture(root);
        let file = |name: &str, value: &str| {
            let path = root.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        };
        file("sys/class/drm/card0-DSI-1/status", "connected\n");
        file("sys/class/drm/card0-DSI-1/enabled", "enabled\n");
        file("sys/class/drm/card0-DP-1/status", "connected\n");
        file("sys/class/drm/card0-DP-1/enabled", "enabled\n");
        file("sys/kernel/debug/dri/0/DSI-1/output_bits", "version=1 active=1 bpc=10 bpp=30 dsc_bpp_x16=160\n");
        file("sys/bus/typec/devices/port0-partner.0/svid", "ff01\n");
        file("sys/bus/typec/devices/port0-partner.0/active", "yes\n");
        file("sys/bus/typec/devices/port0-partner.0/displayport/pin_assignment", "E [D] C F\n");
        file("sys/devices/true-device/uke_dp_lane_limit", "4\n");
        file("sys/devices/true-device/uke_dp_dsc", "auto\n");
        file("sys/devices/true-device/uke_dp_stream_state",
            "version=1 active=1 lanes=2 rate_khz=540000 bpp=24 mst_driver=1 mst_max_streams=2 sink_mst_capable=1 mst_active=0 dsc_control=2 dsc_active=0\n");
        file("sys/bus/platform/drivers/msm-dp-display/unbound/uke_dp_dsc", "0\n");
        let driver = root.0.join("sys/bus/platform/drivers/msm-dp-display");
        let device = root.0.join("sys/devices/true-device");
        symlink(&driver, device.join("driver")).unwrap();
        symlink(&device, driver.join("bound")).unwrap();
        let bits = bits(&root.0).unwrap();
        assert!(bits["outputs"][0]["active"].is_null());
        assert_eq!(bits["outputs"][1]["dsc_bits_per_pixel_x16"], 160);
        let profiles = profiles(&root.0).unwrap();
        assert_eq!(profiles["profiles"][2]["available"], true);
        assert_eq!(profiles["training_ceiling"]["current"], "4");
        assert_eq!(profiles["observed_link"]["lanes"], 2);
        assert_eq!(profiles["observed_link"]["bpp"], 24);
        let compression = compression_status(&root.0).unwrap();
        assert_eq!(compression["policy"], "auto");
        assert_eq!(compression["forced"], false);
        assert_eq!(compression["dsc_active"], false);
        assert_eq!(crate::sysfs::write_control(&device.join(COMPRESSION), "1").unwrap_err(), "UNTRUSTED_DRIVER_CONTROL");

        let sysfs = Sysfs::new(&root.0).unwrap();
        let stream = "sys/devices/true-device/uke_dp_stream_state";
        file(stream, "version=1 active=1 lanes=2 rate_khz=540000 bpp=24\n");
        assert_eq!(observed_link(&sysfs).unwrap()["bpp"], 24);
        file(stream, "version=1 active=2 lanes=2 rate_khz=810000 bpp=0 mst_active=1\n");
        let mst_profiles = super::profiles(&root.0).unwrap();
        assert!(mst_profiles["observed_link"].is_null());
        let link = &mst_profiles["observed_mst_link"];
        assert_eq!(link["rate_khz"], 810000);
        assert_eq!(link["lanes"], 2);
        assert_eq!(link["mst_active"], true);
        assert_eq!(link["active_streams"], 2);
        assert!(link["bpp"].is_null());
        for invalid in [
            "version=1 active=2 lanes=2 rate_khz=810000 bpp=24\n",
            "version=1 active=0 lanes=2 rate_khz=810000 bpp=0 mst_active=1\n",
            "version=1 active=2 lanes=2 rate_khz=810000 bpp=24 mst_active=1\n",
            "version=1 active=1 lanes=2 rate_khz=810000 bpp=0 mst_active=0\n",
            "version=1 active=2 lanes=2 rate_khz=810000 bpp=0 mst_active=1 mst_active=1\n",
        ] {
            file(stream, invalid);
            assert!(observed_link(&sysfs).unwrap().is_null());
        }
    }
}
