// SPDX-License-Identifier: MIT

use crate::state;
use serde_json::{json, Value};
use std::ffi::OsString;

pub fn modes() -> Value {
    let band = |id, start, end| json!({"id": id, "start_percent": start, "end_percent": end,
        "requires": ["qualified_autonomous_start_threshold", "qualified_autonomous_end_threshold"]});
    json!({"schema_version": 1, "kind": "uke_charge_policy_capabilities",
        "observation": "metadata_only_no_power_supply_get", "actuator_client_implemented": true,
        "qualification_checked": false, "controls_qualified": null, "voltage_control_owner": "firmware",
        "lease_release_restores_settings": false,
        "modes": [
            {"id": "firmware", "target": "existing_firmware_policy", "rate": "firmware_managed",
                "factory_restore_implemented": false},
            {"id": "charge80", "end_percent": 80, "requires": ["qualified_autonomous_end_threshold"]},
            band("hold60-70", 60, 70), band("hold70-80", 70, 80), band("hold80-90", 80, 90), band("hold90-100", 90, 100),
            {"id": "temporary-full", "apply_implemented": false, "duration_minutes_min": 1, "duration_minutes_max": 1440,
                "return_mode": "hold70-80", "requires": ["qualified_device_side_expiry_and_return"]},
            {"id": "slow", "rate": "qualified_pack_slow_current", "requires": ["qualified_battery_current_control",
                "qualified_firmware_cv", "qualified_electrical_profile"]},
            {"id": "automatic", "rate": "qualified_thermal_current_optimizer", "requires": ["qualified_battery_current_control",
                "qualified_firmware_cv", "qualified_electrical_profile", "qualified_source_power_after_load"]}
        ],
        "health_sources": {"reported_health": "reported_health_label",
            "capacity_retention_percent": "qualified_learned_full_over_design",
            "reported_cycles": "reported_counter_semantics_require_qualification",
            "observed_efc": "observed_discharge_only_with_coverage"},
        "physical_charge_stopped": null})
}

pub fn plan(mode: &str, duration: Option<&OsString>) -> Result<Value, String> {
    let (state, reason, ceiling) = match mode {
        "firmware" => ("firmware_managed", "no_ap_control_requested", None),
        "temporary-full" => ("blocked", "temporary_full_window_unbound_or_invalid", None),
        "hold60-70" => ("blocked", "control_backend_unqualified", Some(70)),
        "hold70-80" => ("blocked", "control_backend_unqualified", Some(80)),
        "hold80-90" => ("blocked", "control_backend_unqualified", Some(90)),
        "hold90-100" => ("blocked", "control_backend_unqualified", Some(100)),
        "charge80" | "slow" | "automatic" => ("blocked", "control_backend_unqualified", None),
        _ => return Err("Unknown charge mode. See 'uke-control charge modes'.".into()),
    };
    let mut result = json!({"schema_version": 1, "kind": "uke_charge_policy_plan", "requested": mode,
        "operation": "preview", "state": state, "reason": reason, "qualification_checked": false,
        "effective": null, "applied": false, "hardware_write": false, "persisted": false});
    if let Some(ceiling) = ceiling {
        result["requested_start_percent"] = json!(ceiling - 10);
        result["requested_end_percent"] = json!(ceiling);
    }
    if mode == "temporary-full" {
        let duration = duration.ok_or("Temporary full preview requires a duration of 1..1440 minutes")?;
        let minutes = duration.to_str().and_then(|duration| state::decimal(duration).ok())
            .filter(|minutes| (1..=1440).contains(minutes)).ok_or("Temporary full duration must be 1..1440 minutes")?;
        result["duration_minutes"] = json!(minutes);
        result["armed"] = json!(false);
        result["expires_boottime_ns"] = Value::Null;
        result["return_mode"] = json!("hold70-80");
        result["apply_implemented"] = json!(false);
    } else if duration.is_some() {
        return Err("This charge preview does not accept a duration".into());
    }
    result["physical_charge_stopped"] = Value::Null;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_only_the_existing_policy_and_never_arms_temporary_full() {
        let firmware = plan("firmware", None).unwrap();
        assert_eq!(firmware["state"], "firmware_managed");
        let band = plan("hold90-100", None).unwrap();
        assert_eq!(band["requested_start_percent"], 90);
        assert_eq!(band["requested_end_percent"], 100);
        assert_eq!(band["reason"], "control_backend_unqualified");
        let temporary = plan("temporary-full", Some(&"1440".into())).unwrap();
        assert_eq!(temporary["duration_minutes"], 1440);
        assert_eq!(temporary["armed"], false);
        assert!(temporary["expires_boottime_ns"].is_null());
        assert!(plan("temporary-full", Some(&"1441".into())).is_err());
        assert!(plan("charge80", Some(&"10".into())).is_err());
        assert!(plan("temporary-full", None).is_err());
    }
}
