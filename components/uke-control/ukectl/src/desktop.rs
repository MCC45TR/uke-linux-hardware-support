// SPDX-License-Identifier: MIT

use crate::bus::{Bus, Message};
use serde_json::{json, Map, Value};
use std::ffi::CStr;
use std::time::{Duration, Instant};

const UPOWER: &CStr = c"org.freedesktop.UPower";
const UPOWER_ROOT: &CStr = c"/org/freedesktop/UPower";
const BATTERY_DEVICE: &CStr = c"org.freedesktop.UPower.Device";
const LOGIN: &CStr = c"org.freedesktop.login1";
const LOGIN_ROOT: &CStr = c"/org/freedesktop/login1";
const LOGIN_MANAGER: &CStr = c"org.freedesktop.login1.Manager";

type Field = (&'static str, u8, &'static str);

const BATTERY_FIELDS: &[Field] = &[
    ("Type", b'u', "UPower device enum"), ("PowerSupply", b'b', ""), ("Percentage", b'd', "percent"),
    ("Temperature", b'd', "C"), ("Voltage", b'd', "V"), ("Capacity", b'd', "reported retention percent"),
    ("ChargeCycles", b'i', "reported hardware cycles"), ("ChargeThresholdSupported", b'b', "interface capability"),
    ("ChargeThresholdEnabled", b'b', "reported setting; physical effect unverified"),
    ("ChargeStartThreshold", b'u', "configured percent; not effective cutoff"),
    ("ChargeEndThreshold", b'u', "configured percent; not effective cutoff"),
];

fn constrain(field: Field, value: Value) -> Value {
    let Some(number) = value.as_f64() else { return value };
    let valid = match field.0 {
        "Temperature" => number >= -273.15,
        "Capacity" | "TimeToFull" | "TimeToEmpty" => number > 0.0,
        "State" => (0.0..=6.0).contains(&number),
        "Percentage" => (0.0..=100.0).contains(&number),
        _ => number >= 0.0,
    };
    if valid { value } else { Value::Null }
}

fn fields(message: &mut Message, wanted: &[Field]) -> Result<Vec<Value>, ()> {
    if !message.enter(b'a', c"{sv}")? { return Err(()); }
    let mut values = vec![Value::Null; wanted.len()];
    let mut count = 0;
    while message.enter(b'e', c"sv")? {
        count += 1;
        if count > 128 { return Err(()); }
        let name = message.string(b's').ok_or(())?;
        if let Some(index) = wanted.iter().position(|field| field.0 == name) {
            values[index] = constrain(wanted[index], message.variant(wanted[index].1)?);
        } else {
            message.skip_variant()?;
        }
        message.exit()?;
    }
    message.exit()?;
    let threshold_supported = wanted.iter().position(|field| field.0 == "ChargeThresholdSupported")
        .is_some_and(|index| values[index] == true);
    for (field, value) in wanted.iter().zip(values.iter_mut()) {
        if !threshold_supported && matches!(field.0, "ChargeStartThreshold" | "ChargeEndThreshold") {
            *value = Value::Null;
        }
    }
    Ok(values)
}

struct Reader {
    deadline: Instant,
    truncated: bool,
    objects: Vec<Value>,
}

impl Reader {
    fn properties(&mut self, bus: Option<&Bus>, service: &CStr, path: &CStr, interface: &CStr, wanted: &[Field]) {
        let owner = bus.and_then(|bus| bus.owner(service, self.deadline));
        let values = owner.as_ref().and_then(|owner| {
            let bus = bus?;
            let mut message = bus.call(owner, path, c"org.freedesktop.DBus.Properties", c"GetAll",
                Some(interface), self.deadline)?;
            let values = fields(&mut message, wanted).ok()?;
            (bus.owner(service, self.deadline).as_ref() == Some(owner)).then_some(values)
        });
        let available = values.is_some();
        let reason = if available { "cached_standard_interface" }
            else if owner.is_none() { "service_not_running" } else { "query_or_owner_unavailable" };
        let mut properties = Map::new();
        for (index, &(name, _, unit)) in wanted.iter().enumerate() {
            let value = values.as_ref().map_or(&Value::Null, |values| &values[index]);
            properties.insert(name.into(), json!({"value": value, "unit": unit,
                "state": if value.is_null() { "unknown_or_unsupported" } else { "reported" }}));
        }
        self.objects.push(json!({"service": service.to_string_lossy(), "path": path.to_string_lossy(),
            "interface": interface.to_string_lossy(), "available": available, "reason": reason, "properties": properties}));
    }

    fn batteries(&mut self, bus: Option<&Bus>) {
        let Some(bus) = bus else { return };
        let Some(owner) = bus.owner(UPOWER, self.deadline) else { return };
        let Some(mut message) = bus.call(&owner, UPOWER_ROOT, UPOWER, c"EnumerateDevices", None, self.deadline) else { return };
        if message.enter(b'a', c"o") != Ok(true) { return; }
        for index in 0..=16 {
            let Some(path) = message.string(b'o') else { break };
            if index == 16 { self.truncated = true; break; }
            if !path.starts_with("/org/freedesktop/UPower/devices/battery_") { continue; }
            if let Ok(path) = std::ffi::CString::new(path) {
                self.properties(Some(bus), UPOWER, &path, BATTERY_DEVICE, BATTERY_FIELDS);
            }
        }
    }

    fn method(&mut self, bus: Option<&Bus>, service: &CStr, path: &CStr, interface: &CStr,
        method: &CStr, kind: u8, unit: &str) {
        let value = bus.and_then(|bus| {
            let owner = bus.owner(service, self.deadline)?;
            let mut reply = bus.call(&owner, path, interface, method, None, self.deadline)?;
            let value = reply.basic(kind)?;
            (bus.owner(service, self.deadline).as_ref() == Some(&owner) && !(kind == b't' && value.as_u64() == Some(0)))
                .then_some(value)
        }).unwrap_or(Value::Null);
        self.objects.push(json!({"service": service.to_string_lossy(), "method": method.to_string_lossy(),
            "value": value, "unit": unit, "available": !value.is_null()}));
    }
}

pub fn status() -> Result<Value, String> {
    let system = Bus::open(false);
    let session = Bus::open(true);
    let system = system.as_ref();
    let session = session.as_ref();
    let start = crate::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000;
    let mut reader = Reader { deadline: Instant::now() + Duration::from_secs(5), truncated: false, objects: Vec::new() };
    reader.properties(system, UPOWER, UPOWER_ROOT, UPOWER, &[
        ("DaemonVersion", b's', ""), ("OnBattery", b'b', ""), ("LidIsClosed", b'b', ""), ("LidIsPresent", b'b', ""),
    ]);
    reader.properties(system, UPOWER, c"/org/freedesktop/UPower/devices/DisplayDevice", BATTERY_DEVICE, &[
        ("State", b'u', "UPower state enum"), ("Percentage", b'd', "percent"), ("Energy", b'd', "Wh"),
        ("EnergyFull", b'd', "Wh"), ("EnergyRate", b'd', "W magnitude; direction is State"),
        ("TimeToFull", b'x', "s"), ("TimeToEmpty", b'x', "s"),
    ]);
    reader.batteries(system);
    reader.method(system, UPOWER, UPOWER_ROOT, UPOWER, c"GetCriticalAction", b's', "action");
    reader.properties(system, c"org.freedesktop.UPower.PowerProfiles", c"/org/freedesktop/UPower/PowerProfiles",
        c"org.freedesktop.UPower.PowerProfiles", &[
            ("ActiveProfile", b's', "profile"), ("PerformanceDegraded", b's', "reason"),
            ("PerformanceInhibited", b's', "reason"), ("BatteryAware", b'b', ""),
        ]);
    reader.properties(system, c"net.hadess.SensorProxy", c"/net/hadess/SensorProxy", c"net.hadess.SensorProxy", &[
        ("HasAccelerometer", b'b', "interface capability"), ("HasAmbientLight", b'b', "interface capability"),
        ("HasProximity", b'b', "interface capability"),
    ]);
    reader.method(system, LOGIN, LOGIN_ROOT, LOGIN_MANAGER, c"CanSuspend", b's', "permission/capability; not a suspend test");
    reader.method(system, LOGIN, LOGIN_ROOT, LOGIN_MANAGER, c"CanHibernate", b's', "permission/capability; not a hibernation test");
    reader.method(session, c"org.kde.Solid.PowerManagement", c"/org/kde/Solid/PowerManagement", c"org.kde.Solid.PowerManagement",
        c"batteryRemainingTime", b't', "ms");
    reader.properties(system, LOGIN, LOGIN_ROOT, LOGIN_MANAGER, &[
        ("LidClosed", b'b', "reported switch state"), ("Docked", b'b', "reported dock state"),
        ("PreparingForSleep", b'b', "reported transition"),
    ]);
    reader.method(session, c"org.freedesktop.ScreenSaver", c"/ScreenSaver", c"org.freedesktop.ScreenSaver",
        c"GetActive", b'b', "screensaver state; not display power or authentication status");
    let finish = crate::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000;
    Ok(json!({"schema": "org.uke.control.desktop.v1", "read_only": true, "service_activation": false,
        "sensor_claims": false, "physical_acceptance": false, "snapshot_atomic": false, "cache_age_ms": null,
        "observed_monotonic_us": start, "collection_span_ms": finish.saturating_sub(start) / 1_000,
        "device_enumeration_truncated": reader.truncated, "interfaces": reader.objects}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_absent_services_and_rejects_out_of_range_properties() {
        let mut reader = Reader { deadline: Instant::now(), truncated: false, objects: Vec::new() };
        reader.properties(None, UPOWER, UPOWER_ROOT, BATTERY_DEVICE, BATTERY_FIELDS);
        assert_eq!(reader.objects[0]["reason"], "service_not_running");
        assert!(reader.objects[0]["properties"]["ChargeEndThreshold"]["value"].is_null());
        assert!(constrain(("Percentage", b'd', "percent"), json!(101)).is_null());
        assert!(constrain(("Capacity", b'd', "percent"), json!(0)).is_null());
        assert_eq!(constrain(("Temperature", b'd', "C"), json!(-10)), json!(-10));
    }
}
