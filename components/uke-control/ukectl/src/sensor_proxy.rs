// SPDX-License-Identifier: MIT

use crate::{bus::{Bus, Message}, sensors::{clean, Reading}};
use serde_json::Value;
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

const SERVICE: &CStr = c"net.hadess.SensorProxy";
const MAIN: &CStr = c"/net/hadess/SensorProxy";
const TIMEOUT: Duration = Duration::from_millis(500);

struct Channel {
    path: &'static CStr,
    interface: &'static CStr,
    capability: &'static CStr,
    claim: &'static CStr,
    release: &'static CStr,
}

const CHANNELS: [Channel; 4] = [
    Channel { path: MAIN, interface: SERVICE, capability: c"HasAccelerometer", claim: c"ClaimAccelerometer", release: c"ReleaseAccelerometer" },
    Channel { path: MAIN, interface: SERVICE, capability: c"HasAmbientLight", claim: c"ClaimLight", release: c"ReleaseLight" },
    Channel { path: MAIN, interface: SERVICE, capability: c"HasProximity", claim: c"ClaimProximity", release: c"ReleaseProximity" },
    Channel { path: c"/net/hadess/SensorProxy/Compass", interface: c"net.hadess.SensorProxy.Compass", capability: c"HasCompass",
        claim: c"ClaimCompass", release: c"ReleaseCompass" },
];

pub(crate) struct Proxy {
    bus: Option<Bus>,
    owner: Option<CString>,
    claim_requested: bool,
    claim_count: usize,
    held: [bool; 4],
    retry_after: Instant,
}

impl Proxy {
    pub(crate) fn new(claim_requested: bool) -> Self {
        Self { bus: None, owner: None, claim_requested, claim_count: CHANNELS.len(), held: [false; 4], retry_after: Instant::now() }
    }

    pub(crate) fn for_diagnostics() -> Self {
        let mut proxy = Self::new(true);
        proxy.claim_count = 3;
        proxy
    }

    fn call(&self, channel: &Channel, operation: &CStr, property: Option<&CStr>) -> Option<Message> {
        let bus = self.bus.as_ref()?;
        let owner = self.owner.as_deref()?;
        let deadline = Instant::now() + TIMEOUT;
        match property {
            Some(property) => bus.call_bounded(owner, channel.path, c"org.freedesktop.DBus.Properties", operation,
                &[channel.interface, property], deadline, TIMEOUT),
            None => bus.call_bounded(owner, channel.path, channel.interface, operation, &[], deadline, TIMEOUT),
        }
    }

    fn release(&mut self) {
        for (index, channel) in CHANNELS.iter().enumerate() {
            if self.held[index] { self.call(channel, channel.release, None); }
        }
        self.held = [false; 4];
    }

    fn reconnect(&mut self) {
        let current = Instant::now();
        if current < self.retry_after { return; }
        self.retry_after = current + Duration::from_secs(1);
        if !self.bus.as_ref().is_some_and(Bus::is_open) {
            self.held = [false; 4];
            self.owner = None;
            self.bus = Bus::open(false);
        }
        let next = self.bus.as_ref().and_then(|bus| bus.owner(SERVICE, Instant::now() + TIMEOUT));
        if next == self.owner { return; }
        // Send releases to the old unique name before installing its replacement.
        self.release();
        self.owner = next;
        if self.owner.is_none() || !self.claim_requested { return; }
        for (index, channel) in CHANNELS.iter().take(self.claim_count).enumerate() {
            if self.property(channel, channel.capability) == Value::Bool(true) {
                self.held[index] = self.call(channel, channel.claim, None).is_some();
            }
        }
    }

    pub(crate) fn diagnostics(&mut self) -> Result<[(&'static str, Value); 5], String> {
        self.reconnect();
        if self.bus.is_none() { return Err("System D-Bus unavailable".into()); }
        let properties = [(0, c"AccelerometerOrientation"), (0, c"AccelerometerTilt"), (1, c"LightLevelUnit"),
            (1, c"LightLevel"), (2, c"ProximityNear")];
        Ok(properties.map(|(channel, name)| (name.to_str().expect("static D-Bus property"), self.property(&CHANNELS[channel], name))))
    }

    fn property(&self, channel: &Channel, name: &CStr) -> Value {
        self.call(channel, c"Get", Some(name)).and_then(|mut reply| reply.sensor_variant()).unwrap_or(Value::Null)
    }

    fn reading(&self, channel: &Channel, name: &CStr, unit: &str) -> Reading {
        let value = self.property(channel, name);
        let label = name.to_string_lossy();
        let text = value.as_bool().map(|value| value.to_string())
            .or_else(|| value.as_str().map(clean)).filter(|text| !text.is_empty());
        let value = value.as_f64().filter(|value| value.is_finite());
        Reading { source: format!("SensorProxy/{label}"), label: label.into_owned(), unit: unit.into(),
            status: if value.is_some() || text.is_some() { "cached (sample age unknown)" } else { "unavailable" }.into(),
            value, text }
    }

    pub(crate) fn append(&mut self, readings: &mut Vec<Reading>, list: bool) {
        self.reconnect();
        for (index, channel) in CHANNELS.iter().enumerate() {
            let capability = self.reading(channel, channel.capability, "");
            let available = capability.text.as_deref() == Some("true");
            readings.push(capability);
            if list { continue; }
            let mut add = |name: &CStr, unit: &str| {
                let mut reading = self.reading(channel, name, unit);
                if !available || !self.held[index] {
                    reading.value = None;
                    reading.text = None;
                    reading.status = "unavailable (sensor absent or not claimed)".into();
                }
                readings.push(reading);
            };
            match index {
                0 => {
                    add(c"AccelerometerOrientation", "");
                    add(c"AccelerometerTilt", "");
                }
                1 => {
                    let unit = self.reading(channel, c"LightLevelUnit", "");
                    add(c"LightLevel", unit.text.as_deref().unwrap_or("unverified"));
                }
                2 => add(c"ProximityNear", "near/far; not distance"),
                3 => add(c"CompassHeading", "degrees"),
                _ => unreachable!("all SensorProxy channels are represented"),
            }
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) { self.release(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_proxy_keeps_validated_reading_outputs_unavailable() {
        let mut proxy = Proxy::new(true);
        proxy.retry_after = Instant::now() + Duration::from_secs(1);
        let mut rows = Vec::new();
        proxy.append(&mut rows, false);
        assert_eq!(rows.len(), 9);
        assert!(rows.iter().all(|row| row.value.is_none() && row.text.is_none()));
        assert_eq!(rows[1].status, "unavailable (sensor absent or not claimed)");
        rows.clear();
        proxy.append(&mut rows, true);
        assert_eq!(rows.len(), 4);
    }
}
