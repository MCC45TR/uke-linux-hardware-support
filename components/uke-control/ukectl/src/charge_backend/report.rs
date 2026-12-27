// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

use serde_json::{json, Value};

use crate::battery_pd_contract::PdContract;

use super::platform::read_file;
use super::policy::{Admission, Profile};
use super::pump_observation::PumpObservation;
use super::records::{oem_usb_type_name, Protection, ProtectionCache, MiFc2Observation, ProtocolInspection, ProtocolState, Settings, State};

pub(super) fn identifier(reason: &str) -> String {
    reason.bytes().map(|byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-') { char::from(byte) } else { '_' }
    }).collect()
}

pub(super) fn capabilities() -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_control_capabilities", "moisture_diagnostic_implemented": true,
        "moisture_enable_only_implemented": true, "wet_input_inhibit_implemented": true,
        "external_thermal_guard_implemented": true, "protection_qualification_required": true, "wet_response_qualified": false,
        "threshold_transport_implemented": true, "current_transport_implemented": true, "automatic_policy_implemented": true,
        "admission_preflight_implemented": true, "settings_query_implemented": true, "preconfigured_cap_enable_implemented": true,
        "preconfigured_cap_apply_implemented": true, "preconfigured_cap_online_apply_implemented": true,
        "online_cap_requires_matching_kernel": true, "preconfigured_cap_application_effect_qualified": false,
        "preconfigured_cap_scope": "offline_existing_70_80_only", "qualification_required": true,
        "active_qualification": null, "voltage_writer": false, "physical_charge_stopped": null,
    })
}

pub(super) fn admission(result: Option<&Admission>, reason: &str) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_control_admission", "operation": "metadata_profile_preflight",
        "profile_qualified": result.is_some_and(|value| value.profile_qualified),
        "threshold_admission_ready": result.is_some_and(|value| value.threshold_ready),
        "automatic_admission_ready": result.is_some_and(|value| value.automatic_ready),
        "standard_client_admission_ready": result.is_some_and(|value| value.standard_client_ready),
        "reason": identifier(reason), "lease_acquisition_verified": false, "policy_lock_checked": false,
        "runtime_measurements_checked": false, "firmware_rpc_performed": false, "service_activation_performed": false,
        "applied": false, "physical_charge_stopped": null,
    })
}

pub(super) fn protection(result: &Protection, enable: bool) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_protection", "firmware_get_complete": true,
        "reported_moisture_detection_enabled": result.enabled, "firmware_moisture_status_raw": u8::from(result.moisture_reported),
        "received_boottime_ns": result.received_ns, "enable_request_completed": enable, "firmware_set_may_have_been_performed": enable,
        "moisture_disable_writer": false, "atomic_remote_snapshot": false, "wet_response_qualified": false,
        "physical_charge_stopped": null, "jeita_qualified": false, "autonomous_ovp_ocp_qualified": false,
        "firmware_watchdog_qualified": false,
    })
}

// Compare the visible state before formatting a report. Each observation
// carries a new timestamp, even when all the reported fields stay the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ProtectionStatus {
    fresh: bool,
    enabled: bool,
    moisture: bool,
    wet_latched: bool,
    faults: u32,
    input_suspend_readback: bool,
}

pub(super) fn protection_cache(result: &ProtectionCache, now: u64) -> ProtectionStatus {
    let sample = &result.protection;
    let fresh = result.valid && sample.received_ns != 0 && sample.received_ns <= now
        && now - sample.received_ns <= 5_000_000_000;
    ProtectionStatus {
        fresh, enabled: sample.enabled, moisture: sample.moisture_reported,
        wet_latched: result.wet_latched, faults: result.faults,
        input_suspend_readback: fresh && result.input_suspend_readback,
    }
}

impl ProtectionStatus {
    pub(super) fn json(self) -> Value {
        json!({
            "schema_version": 1, "kind": "uke_charge_protection_cache", "metadata_only": true, "fresh": self.fresh,
            "reported_moisture_detection_enabled": self.enabled, "reported_moisture": self.moisture,
            "wet_latched": self.wet_latched, "faults": self.faults, "input_suspend_readback": self.input_suspend_readback,
            "physical_charge_stopped": null, "firmware_rpc_performed": false,
        })
    }
}

fn pd_contract(root: &Path, now: u64) -> Option<PdContract> {
    let mut result = None;
    for (index, entry) in fs::read_dir(root.join("class/power_supply")).ok()?.enumerate() {
        if index >= 64 { return None; }
        let entry = entry.ok()?;
        if !entry.file_name().as_encoded_bytes().starts_with(b"ucsi-source-psy-") { continue; }
        let device = entry.path().join("device").canonicalize().ok()?;
        if !device.starts_with(root.join("devices")) || device == root.join("devices") { continue; }
        let driver = device.join("driver").canonicalize().ok()?;
        if !driver.file_name().is_some_and(|name| name == "ucsi_glink.pmic_glink_ucsi") { continue; }
        let bytes = read_file(&entry.path().join("uke_pd_contract")).ok()?;
        let candidate = PdContract::parse(&bytes, now).ok()?;
        if result.replace(candidate).is_some() { return None; }
    }
    result
}

pub(super) fn protocols(sample: Option<&ProtocolState>, reason: &str, now: u64) -> Value {
    let observation = sample.filter(|sample| sample.received_ns != 0);
    let age = observation.and_then(|sample| now.checked_sub(sample.received_ns));
    let epochs_match = sample.is_some_and(|sample| sample.cache_matches_epochs);
    let fresh = epochs_match && age.is_some_and(|age| age <= 5_000_000_000);
    let pd = pd_contract(Path::new("/sys"), now).unwrap_or_default();
    let advertised: Vec<_> = ["QC2.0", "QC3.0", "QC3+", "PD2.0", "PD3.0", "MI_FC2.0"].iter()
        .map(|name| json!({"protocol": name, "manufacturer_declared": true, "runtime_qualified": null})).collect();
    json!({
        "schema_version": 1, "kind": "uke_charging_protocol_report", "metadata_available": sample.is_some(),
        "reason": identifier(reason), "firmware_rpc_performed": false, "service_activation_performed": false,
        "helper_protocol_request_api": false, "protocol_qualification_checked": false, "negotiated_protocol": null,
        "negotiated_pd_revision": null, "accepted_pdo": null, "accepted_rdo": null, "measured_input_power_w": null,
        "pd_contract": pd.report(),
        "cached_observation": {
            "property_family": "USB", "wire_id": 6, "adapter_wire7_read": false, "xm_real_type_read": false,
            "driver_instance_boottime_ns": sample.map(|sample| sample.stamp.instance), "cache_matches_epochs": epochs_match,
            "fresh": fresh, "raw_value": observation.map(|sample| sample.raw),
            "normalized_standard_type": sample.filter(|_| fresh).map(|sample| sample.standard_type),
            "received_boottime_ns": observation.map(|sample| sample.received_ns), "age_ns": age,
            "source_event_generation": sample.map(|sample| sample.stamp.source),
        },
        "manufacturer_tablet_protocols": advertised, "manufacturer_excluded_protocols": ["QC4", "QC4+", "PPS", "UFCS"],
        "negotiation_owner": "adsp_firmware", "mi_fc2_native_authentication_backend": false,
        "mi_fc2_authentication_reason": "genuine_native_authentication_and_session_backend_missing",
        "manufacturer_source": "https://www.mi.com/ph/support/faq/details/KA-628084/",
        "manufacturer_list_is_negotiation_evidence": false, "applied": false, "physical_charge_stopped": null,
    })
}

pub(super) fn state(sample: &State, profile: &Profile, operation: &str, applied: bool, checked: bool) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_control", "operation": operation, "backend_compiled": sample.compiled,
        "control_profile_qualified": profile.qualified, "profile_qualification_checked": checked,
        "configuration_readback_verified": sample.verified, "reported_feature_enabled": sample.enabled,
        "reported_start_percent": sample.verified.then_some(sample.start), "reported_end_percent": sample.verified.then_some(sample.end),
        "start_percent": sample.verified.then_some(if sample.enabled { sample.start } else { 0 }),
        "end_percent": sample.verified.then_some(if sample.enabled { sample.end } else { 100 }),
        "verified_boottime_ns": sample.verified_ns, "applied": applied, "protection_backend_compiled": sample.protection_compiled,
        "current_backend_compiled": sample.current_compiled, "current_readback_verified": sample.current_verified,
        "reported_constant_charge_current_ua": sample.current_verified.then_some(sample.current_ua),
        "measurement_valid": sample.measurement_valid, "battery_temperature_deciC": sample.measurement_valid.then_some(sample.temperature_decic),
        "battery_voltage_uv": sample.measurement_valid.then_some(sample.voltage_uv),
        "battery_current_ua": sample.measurement_valid.then_some(sample.measured_current_ua),
        "measurement_boottime_ns": sample.measurement_ns, "control_lease_reported_live": sample.live,
        "lease_release_restores_settings": false, "settings_may_persist_after_release": true,
        "physical_charge_stopped": null, "current_control_qualified": profile.current_control, "voltage_writer": false,
        "cv_owner": "firmware",
    })
}

pub(super) fn release(revoked: bool) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_control_release", "controller_stopped": true,
        "owned_lease_revoke_completed": revoked, "firmware_setting_restore_performed": false,
        "settings_may_persist": true, "physical_charge_stopped": null,
    })
}

pub(super) fn protocol_inspection(result: &ProtocolInspection) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_protocol_inspection", "firmware_get_complete": true,
        "firmware_get_count": 2, "property_family": "USB", "adapter_wire_id": 7, "real_type_wire_id": 11,
        "adapter_type_raw": result.adapter_type, "adapter_type_oem_name": oem_usb_type_name(result.adapter_type),
        "real_type_raw": result.real_type, "real_type_oem_name": oem_usb_type_name(result.real_type),
        "received_boottime_ns": result.received_ns, "source_event_generation": result.stamp.source,
        "atomic_remote_snapshot": false, "xm_properties_read": false, "firmware_set_performed": false,
        "negotiation_requested": false, "authentication_overridden": false, "control_authorization_granted": false,
        "negotiated_protocol": null, "negotiated_pd_revision": null, "electrical_qualification": false, "applied": false,
    })
}

pub(super) fn protocol_mi_fc2(result: &MiFc2Observation) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_mi_fc2_observation",
        "matching_adapter_session_observed": result.verify_cache.is_some(),
        "received_boottime_ns": result.received_ns, "usb_online": result.online,
        "xm_real_type_raw": result.real_type, "second_pdo_reported": result.second_pdo,
        "pd_state_raw": result.pd_state, "uvdm_state_raw": result.uvdm_state,
        "adapter_svid": result.svid, "verify_process_cache_reported": result.verify_cache,
        "firmware_pd_verified_reported": result.firmware_verified,
        "authentication_completed": null, "negotiated_power_uw": null,
        "firmware_set_performed": false, "applied": false,
    })
}

pub(super) fn charge_pumps(sample: PumpObservation) -> Value {
    let [mode, primary, secondary, primary_ibus, secondary_ibus, vbus] = sample.values;
    json!({
        "mode_raw": mode, "primary_status_reported": primary == 1, "secondary_status_reported": secondary == 1,
        "primary_bus_current_raw": primary_ibus, "secondary_bus_current_raw": secondary_ibus,
        "bus_voltage_raw": vbus, "sample_window_ns": sample.window_ns,
        "atomic_remote_snapshot": false, "physical_pump_activity": null,
    })
}

pub(super) fn settings(result: &Settings) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_settings", "operation": "firmware_read_only", "firmware_get_complete": true,
        "reported_enabled": result.enabled, "reported_start_percent": result.start, "reported_end_percent": result.end,
        "received_boottime_ns": result.received_ns, "atomic_remote_snapshot": false, "profile_qualification_checked": false,
        "control_authorization_granted": false, "firmware_set_performed": false, "applied": false, "physical_charge_stopped": null,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_status_tracks_reported_changes_and_freshness() {
        let mut state = ProtectionCache::parse("1 3 5 6 7 2000000000 1 1 1 1 1 0 0").unwrap();
        let status = |cache: &ProtectionCache| protection_cache(cache, 7_000_000_000);
        let fresh = status(&state);
        assert_eq!(fresh.json(), json!({
            "schema_version": 1, "kind": "uke_charge_protection_cache", "metadata_only": true, "fresh": true,
            "reported_moisture_detection_enabled": true, "reported_moisture": true,
            "wet_latched": true, "faults": 0, "input_suspend_readback": true,
            "physical_charge_stopped": null, "firmware_rpc_performed": false,
        }));
        let stale = protection_cache(&state, 7_000_000_001);
        assert_ne!(stale, fresh);
        assert_eq!(stale.json()["input_suspend_readback"], false);
        assert_eq!(stale.json()["wet_latched"], true);
        assert_eq!(protection_cache(&state, 1_999_999_999), stale);
        state.protection.received_ns += 1;
        assert_eq!(status(&state), fresh);
        state.input_suspend_readback = false;
        assert_ne!(status(&state), fresh);
        state.valid = false;
        assert_eq!(status(&state), stale);
        state.faults = 1;
        assert_ne!(status(&state), stale);
    }
}
