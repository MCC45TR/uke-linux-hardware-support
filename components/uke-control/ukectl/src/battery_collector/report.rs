// SPDX-License-Identifier: MIT

use serde_json::{json, Map, Value};

use super::{in_range, Epoch, FIELDS};
use super::sysfs::Reading;
use crate::battery_model::forecast::Estimate;
use crate::battery_model::profile::ResolvedProfile;
use crate::battery_model::session::ModelResult;
use crate::battery_model::{reported_full_to_design_percent, Observation};
use crate::battery_observer_policy::pack_supplier_hint;

pub(super) struct Measurements {
    pub(super) sample: Observation,
    pub(super) fields: Map<String, Value>,
    pub(super) online: Option<i64>,
    pub(super) current: Option<i64>,
    pub(super) health: Vec<u8>,
    pub(super) status: Vec<u8>,
    pub(super) manufacturer: Vec<u8>,
    pub(super) model: Vec<u8>,
}

fn display_bytes(raw: &[u8]) -> Value {
    // Legacy JSON mapped each sysfs byte to the matching Unicode code point.
    Value::String(raw.iter().copied().map(char::from).collect())
}

pub(super) fn optional_text(raw: &[u8]) -> Value {
    if raw.is_empty() { Value::Null } else { display_bytes(raw) }
}

impl Measurements {
    pub(super) fn project(readings: Vec<Reading>, coherent: bool, last: Option<Epoch>, end: u64, monotonic: u64) -> Self {
        let mut result = Self {
            sample: Observation { valid: coherent, fault: true, boottime_ns: end, monotonic_ns: monotonic, ..Observation::default() },
            fields: Map::new(), online: None, current: None, health: Vec::new(), status: Vec::new(),
            manufacturer: Vec::new(), model: Vec::new(),
        };
        if let Some(epoch) = last {
            result.sample.epoch = format!("{}:{}:{}:{}", epoch.instance, epoch.firmware, epoch.generation, epoch.source);
        }
        for (field, mut reading) in FIELDS.iter().zip(readings) {
            if reading.error == 0 && !in_range(field, &reading) {
                reading.validity = "out_of_range";
                reading.number = None;
            }
            if !coherent && reading.error == 0 && reading.validity == "unqualified" {
                reading.validity = "stale";
            }
            let usable = coherent && reading.validity == "unqualified";
            let reported = if reading.error != 0 {
                Value::Null
            } else {
                reading.number.map_or_else(|| display_bytes(&reading.text), Value::from)
            };
            let value = if !usable {
                Value::Null
            } else if field.numeric {
                json!(reading.number)
            } else {
                display_bytes(&reading.text)
            };
            let receipt = (reading.receipt_ns != 0).then_some(reading.receipt_ns);
            let age_ms = receipt.and_then(|time| end.checked_sub(time)).map(|age| age / 1_000_000);
            result.fields.insert(format!("{}.{}", field.supply, field.name), json!({
                "value": value, "unit": field.unit, "validity": reading.validity, "errno": reading.error,
                "source": "linux_power_supply", "receipt_boottime_ns": receipt,
                "read_duration_ns": reading.receipt_ns.saturating_sub(reading.start_ns),
                "age_at_snapshot_ms": age_ms, "cache_age_ms": null,
                "reported_sysfs_value": reported, "firmware_raw_value": null,
            }));
            if !usable {
                continue;
            }
            if field.supply == "usb" {
                if field.name == "online" { result.online = reading.number; }
                continue;
            }
            let number = reading.number.map(|value| value as f64);
            match field.name {
                "current_now" => {
                    result.current = reading.number;
                    result.sample.current_ua = number;
                }
                "voltage_now" => result.sample.voltage_uv = number,
                "energy_now" => result.sample.energy_uwh = number,
                "capacity" => result.sample.soc = number,
                "charge_full" => result.sample.learned_full_uah = number,
                "charge_full_design" => result.sample.design_full_uah = number,
                "state_of_health" => result.sample.vendor_soh = number,
                "cycle_count" => result.sample.hardware_cycles = number,
                "status" => result.status = reading.text,
                "health" => {
                    result.sample.fault = reading.text != b"Good";
                    result.health = reading.text;
                }
                "manufacturer" => result.manufacturer = reading.text,
                "model_name" => result.model = reading.text,
                _ => (),
            }
        }
        result
    }

    pub(super) fn direction(&self) -> &'static str {
        match self.current {
            Some(current) if current > 0 => "charging_current_observed",
            Some(current) if current < 0 => "discharging_current_observed",
            Some(_) => "zero_current_reported",
            None => "unknown",
        }
    }

    pub(super) fn external_discharge(&self) -> bool {
        self.online == Some(1) && self.current.is_some_and(|current| current < 0)
    }

    pub(super) fn power_path(&self) -> Value {
        let hold_reported = matches!(self.status.as_slice(), b"Full" | b"Not charging");
        let status_known = hold_reported || matches!(self.status.as_slice(), b"Charging" | b"Discharging");
        let path = if !self.sample.valid {
            "unavailable"
        } else {
            match (self.online, self.current) {
                (Some(1), Some(current)) if current < 0 => "external_source_online_battery_discharging",
                (Some(1), Some(current)) if current > 0 => "external_source_online_charging_current",
                (Some(1), Some(_)) if hold_reported => "external_source_online_hold_reported",
                (Some(1), Some(_)) => "external_source_online_zero_current_reported",
                (Some(_), Some(current)) if current < 0 => "battery_discharge_reported",
                (Some(_), Some(current)) if current > 0 => "charging_current_source_unknown",
                (Some(_), Some(_)) => "zero_current_reported",
                _ => "unknown",
            }
        };
        json!({
            "observation": path, "reported_battery_status": optional_text(&self.status),
            "external_source_reported_online": self.online.map(|online| online != 0),
            "charge_hold_reported": status_known.then_some(hold_reported),
            "hold_effect_verified": false, "bypass": null, "electrical_isolation_verified": false,
        })
    }
}

fn estimate(value: &Estimate) -> Value {
    json!({ "seconds": value.seconds, "reason": value.reason, "confidence": value.confidence })
}

pub(super) fn append_observation(
    report: &mut Value, measurements: &Measurements, profile: &ResolvedProfile, derived: &ModelResult, end: u64,
) {
    let qualified = &profile.qualification;
    let sample = &measurements.sample;
    report["pack_variant"] = json!({
        "supplier_hint": pack_supplier_hint(&measurements.manufacturer, &measurements.model),
        "source": "standard_power_supply_identity", "qualified": false, "electrical_profile_applied": false,
    });
    report["battery_flow"] = json!(measurements.direction());
    report["safety"] = json!("unknown_safety_state");
    report["power_path"] = measurements.power_path();
    report["policy"] = json!("unsupported");
    let external_discharge = measurements.external_discharge();
    report["external_power_with_negative_battery_current"] = json!(external_discharge);
    let mut causes = vec!["protocol_unqualified"];
    if !sample.valid { causes.push("telemetry_invalid"); }
    if external_discharge { causes.push("net_discharge_observed"); }
    report["limiting_reasons"] = json!(causes);
    report["qualification"] = json!({
        "profile": qualified.profile, "reason": profile.reason, "assurance": profile.assurance,
        "current": qualified.current, "voltage": qualified.voltage, "energy": qualified.energy,
        "capacity_basis": qualified.capacity_basis, "controls_enabled": false,
    });
    report["health"] = json!({
        "capacity_retention_percent": derived.capacity_retention_percent,
        "reported_full_to_design_percent": reported_full_to_design_percent(sample),
        "learned_capacity_qualified": qualified.learned_capacity,
    });
    report["health_provenance"] = json!({
        "reported_health": { "reported": optional_text(&measurements.health), "source": "linux_power_supply",
            "field": "battery.health", "physical_safety_qualified": false },
        "vendor_soh_percent": { "reported": sample.vendor_soh, "source": "linux_power_supply",
            "field": "battery.state_of_health", "semantics_qualified": false },
        "reported_cycles": { "reported": sample.hardware_cycles, "source": "linux_power_supply",
            "field": "battery.cycle_count", "semantics_qualified": false, "effective_cycles": null },
        "capacity_retention_method": "qualified_learned_full_over_design", "observed_efc_is_lifetime_cycles": false,
    });
    report["observed_efc"] = json!(derived.observed_efc);
    let electrical = &derived.electrical;
    let topology = electrical.pack_basis_qualified;
    report["engineering"] = json!({
        "reported_terminal_power_uw": electrical.reported_terminal_power_uw,
        "power_method": "reported_voltage_times_reported_current", "power_is_adapter_input": false,
        "power_inputs_qualified": topology && qualified.current && qualified.voltage,
        "signed_c_rate_per_hour": electrical.signed_c_rate_per_hour, "usable_energy_uwh": electrical.usable_energy_uwh,
        "nominal_full_energy_uwh": electrical.nominal_full_energy_uwh, "nominal_energy_is_usable_energy": false,
        "cell_topology": {
            "qualified": topology, "series_cells": topology.then_some(qualified.series_cells),
            "parallel_cells": topology.then_some(qualified.parallel_cells),
            "average_series_cell_voltage_uv": electrical.average_series_cell_voltage_uv,
            "equal_share_cell_current_ua": electrical.equal_share_cell_current_ua,
            "equal_share_cell_full_uah": electrical.equal_share_cell_full_uah,
            "individual_cell_measurement": false, "cell_imbalance_uv": null,
        },
        "remaining_life_seconds": null, "remaining_life_reason": "aging_model_unqualified",
    });
    report["efc_coverage"] = json!({
        "covered_seconds": derived.covered_seconds, "uncovered_seconds": derived.uncovered_seconds,
        "scope": "observed_only", "checkpoint": derived.checkpoint,
    });
    report["forecast"] = json!({
        "time_to_target_seconds": derived.to_target.seconds, "time_to_full_seconds": derived.to_full.seconds,
        "time_to_empty_seconds": derived.to_empty.seconds, "confidence": "unknown", "reason": derived.reason,
        "estimates": { "target": estimate(&derived.to_target), "full": estimate(&derived.to_full), "empty": estimate(&derived.to_empty) },
    });
    report["sample_end_boottime_ns"] = json!(end);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<Reading> {
        FIELDS.iter().map(|field| {
            let (value, number): (&[u8], _) = match (field.supply, field.name) {
                ("battery", "manufacturer") => (b"Brand\xff", None),
                ("battery", "status") => (b"Discharging", None),
                ("battery", "health") => (b"Good", None),
                ("battery", "capacity") => (b"101", Some(101)),
                ("battery", "current_now") => (b"-400000", Some(-400_000)),
                ("usb", "online") => (b"1", Some(1)),
                _ => return Reading { error: libc::ENOENT, validity: "unsupported", ..Reading::default() },
            };
            Reading { text: value.to_vec(), number, validity: "unqualified",
                receipt_ns: 20_000_000, start_ns: 15_000_000, ..Reading::default() }
        }).collect()
    }

    #[test]
    fn rejects_invalid_value_domains_and_preserves_stale_raw_telemetry_semantics() {
        let verified = Measurements::project(fixture(), true, None, 25_000_000, 24_000_000);
        assert_eq!(verified.fields["battery.manufacturer"]["value"], "Brandÿ");
        assert_eq!(verified.fields["battery.capacity"]["reported_sysfs_value"], "101");
        assert_eq!(verified.fields["battery.capacity"]["validity"], "out_of_range");
        assert!(verified.fields["battery.capacity"]["value"].is_null());
        assert_eq!(verified.fields["battery.current_now"]["read_duration_ns"], 5_000_000);
        assert_eq!(verified.fields["battery.current_now"]["age_at_snapshot_ms"], 5);
        assert!(verified.external_discharge() && !verified.sample.fault);
        assert_eq!(verified.direction(), "discharging_current_observed");
        assert_eq!(verified.power_path()["observation"], "external_source_online_battery_discharging");
        let stale = Measurements::project(fixture(), false, None, 25_000_000, 24_000_000);
        assert_eq!(stale.fields["battery.current_now"]["reported_sysfs_value"], -400_000);
        assert_eq!(stale.fields["battery.current_now"]["validity"], "stale");
        assert!(stale.fields["battery.current_now"]["value"].is_null());
        assert!(!stale.external_discharge());
        assert_eq!(stale.direction(), "unknown");
        assert_eq!(stale.power_path()["observation"], "unavailable");
    }
}
