// SPDX-License-Identifier: MIT

use crate::{bus::Bus, charge, overview, signals};
use std::ffi::CStr;
use std::path::Path;
use std::time::{Duration, Instant};

mod devices;

pub fn device_status() -> serde_json::Value {
    let mut report = devices::status(Path::new("/sys"));
    report["protection_cache"] = charge::query("protection-status").ok()
        .filter(|(status, _)| *status == 0)
        .and_then(|(_, bytes)| observation(&bytes).ok())
        .map(|o| serde_json::json!({
            "fresh":o.fresh, "wet_latched":o.latched, "faults":o.faults,
            "detection_enabled":o.fresh.then_some(o.enabled),
            "reported_moisture":o.fresh.then_some(o.wet),
            "input_suspend_readback":o.fresh.then_some(o.inhibited)
        })).unwrap_or_default();
    report
}

pub fn pen_snapshot() -> Result<serde_json::Value, String> {
    Ok(devices::with_pen(crate::battery::pen::snapshot()?, Path::new("/sys")))
}

#[derive(Default)]
struct Observation {
    fresh: bool,
    enabled: bool,
    wet: bool,
    latched: bool,
    inhibited: bool,
    faults: u64,
}

fn observation(bytes: &[u8]) -> Result<Observation, &'static str> {
    if bytes.len() > 65_536 || bytes.contains(&0) {
        return Err("Invalid protection report");
    }
    let report = overview::parse(bytes).map_err(|_| "Invalid protection JSON")?;
    if report["kind"] != "uke_charge_protection_cache" {
        return Err("Unexpected protection report");
    }
    let flag = |name| report[name].as_bool().ok_or("Protection boolean required");
    let result = Observation {
        fresh: flag("fresh")?, enabled: flag("reported_moisture_detection_enabled")?,
        wet: flag("reported_moisture")?, latched: flag("wet_latched")?, inhibited: flag("input_suspend_readback")?,
        faults: report["faults"].as_u64().filter(|&faults| faults <= 15).ok_or("Invalid charging fault flags")?,
    };
    if result.inhibited && (!result.fresh || (!result.latched && result.faults == 0)) {
        return Err("Inconsistent inhibition report");
    }
    Ok(result)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Notice {
    WetUnverified,
    WetInhibited,
    SafetyUnverified,
    SafetyInhibited,
    Cleared,
}

impl Notice {
    fn message(self) -> (&'static CStr, &'static CStr) {
        let wet = c"USB-C moisture detected";
        let safety = c"Charging safety warning";
        match self {
            Self::Cleared => (c"Charging protection warning cleared", c"The charging protection warning has cleared. Normal charging policy may resume."),
            Self::SafetyInhibited => (safety, c"A charging temperature, electrical or measurement fault is latched. The firmware reports that charging input is paused. Disconnect the cable and check the device."),
            Self::SafetyUnverified => (safety, c"A charging safety fault is latched. Charging suspension could not be verified. Disconnect the cable now."),
            Self::WetInhibited => (wet, c"USB-C moisture detected. The firmware reports that charging input is paused. Disconnect the cable and let the port dry."),
            Self::WetUnverified => (wet, c"USB-C moisture reported. Charging suspension could not be verified. Disconnect the cable now and let the port dry."),
        }
    }
}

#[derive(Default)]
struct Notices {
    seen_warning: bool,
    last: Option<Notice>,
}

impl Notices {
    fn observe(&mut self, observation: &Observation) -> Option<Notice> {
        let confirmed = observation.fresh && observation.inhibited;
        let next = if observation.latched || (observation.fresh && observation.wet) {
            self.seen_warning = true;
            if confirmed { Notice::WetInhibited } else { Notice::WetUnverified }
        } else if observation.faults != 0 {
            self.seen_warning = true;
            if confirmed { Notice::SafetyInhibited } else { Notice::SafetyUnverified }
        } else if observation.fresh && observation.enabled && !observation.wet && self.seen_warning {
            Notice::Cleared
        } else if !observation.fresh && self.seen_warning {
            if matches!(self.last, Some(Notice::SafetyInhibited | Notice::SafetyUnverified)) {
                Notice::SafetyUnverified
            } else { Notice::WetUnverified }
        } else {
            return None;
        };
        if Some(next) == self.last {
            return None;
        }
        self.last = Some(next);
        if next == Notice::Cleared {
            self.seen_warning = false;
        }
        Some(next)
    }
}

pub fn run() -> Result<(), String> {
    if unsafe { libc::geteuid() } == 0 {
        return Err("Run moisture notifications in the desktop user session".into());
    }
    let bus = Bus::open(true).ok_or("Desktop session bus unavailable")?;
    let _signals = signals::RestoreSignals::install("Cannot install the charging notification signal handler")?;
    let mut notices = Notices::default();
    let mut pending = None;
    let mut id = 0;
    let mut devices = devices::Devices::default();
    while !signals::stopped() {
        let report = charge::query("protection-status").ok().filter(|(status, _)| *status == 0)
            .and_then(|(_, bytes)| observation(&bytes).ok()).unwrap_or_default();
        if let Some(event) = notices.observe(&report) {
            pending = Some(event);
        }
        if let Some(next) = pending {
            let (title, body) = next.message();
            if let Some(notification) = bus.charging_notification(id, title, body, next == Notice::Cleared) {
                id = notification;
                pending = None;
            }
        }
        if !signals::stopped() {
            devices.wait(&bus, Instant::now() + Duration::from_secs(2));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_telemetry_cannot_clear_a_previously_verified_warning() {
        let mut state = Notices::default();
        let wet = br#"{"kind":"uke_charge_protection_cache","fresh":true,"reported_moisture_detection_enabled":true,"reported_moisture":true,"wet_latched":true,"input_suspend_readback":true,"faults":0}"#;
        assert_eq!(state.observe(&observation(wet).unwrap()), Some(Notice::WetInhibited));
        assert_eq!(state.observe(&Observation::default()), Some(Notice::WetUnverified));
        assert_eq!(state.observe(&Observation::default()), None);
        assert_eq!(state.observe(&Observation { fresh: true, ..Observation::default() }), None);
        assert_eq!(state.observe(&Observation { fresh: true, enabled: true, ..Observation::default() }), Some(Notice::Cleared));
        assert_eq!(state.observe(&Observation::default()), None);

        let inconsistent = String::from_utf8_lossy(wet).replace("\"fresh\":true", "\"fresh\":false");
        assert!(observation(inconsistent.as_bytes()).is_err());
        let duplicate = String::from_utf8_lossy(wet).replace("\"faults\":0", "\"faults\":0,\"faults\":0");
        assert!(observation(duplicate.as_bytes()).is_err());
    }
}
