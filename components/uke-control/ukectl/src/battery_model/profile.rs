// SPDX-License-Identifier: MIT

use std::path::Path;

use serde_json::Value;

use crate::qualification_record::{
    boolean, digest, field, identifier, integer, object, read, Object, RecordResult as ModelResult,
    ARTIFACTS, IDENTITIES,
};

use super::Qualification;

#[derive(Default)]
pub(crate) struct IdentityContext<'a> {
    pub(crate) provider_verified: bool,
    pub(crate) fixture: bool,
    pub(crate) kernel_release: &'a str,
    pub(crate) boot_id: &'a str,
    pub(crate) driver_instance_ns: u64,
    pub(crate) boottime_ns: u64,
    pub(crate) firmware_generation: u32,
}

pub(crate) struct ResolvedProfile {
    pub(crate) qualification: Qualification,
    pub(crate) battery_id: String,
    pub(crate) reason: &'static str,
    pub(crate) assurance: &'static str,
}

impl ResolvedProfile {
    fn unqualified(reason: &'static str) -> Self {
        Self { qualification: Qualification::default(), battery_id: String::new(), reason, assurance: "none" }
    }
}

fn quantity(value: &Value, zero_allowed: bool) -> ModelResult<Option<f64>> {
    if value.is_null() { return Ok(None); }
    let number = value.as_f64().ok_or("profile_number_required")?;
    if !(0.0..=9_007_199_254_740_991.0).contains(&number) || (!zero_allowed && number == 0.0) {
        return Err("profile_quantity_invalid");
    }
    Ok(Some(number))
}

fn qualifications(profile: &Object, profile_id: &str) -> ModelResult<Qualification> {
    let measurement = object(field(profile, "measurements")?, &[
        "current", "voltage", "energy", "learned_capacity", "capacity_basis", "target_effective",
    ])?;
    let mut qualification = Qualification {
        profile: profile_id.to_owned(),
        current: boolean(measurement, "current")?,
        energy: boolean(measurement, "energy")?,
        voltage: measurement.get("voltage").map_or(Ok(false), |value| value.as_bool().ok_or("profile_boolean_required"))?,
        learned_capacity: boolean(measurement, "learned_capacity")?,
        capacity_basis: boolean(measurement, "capacity_basis")?,
        ..Qualification::default()
    };
    if boolean(measurement, "target_effective")? {
        return Err("effective_target_provider_unavailable");
    }
    qualification.efc_reference_uah = quantity(field(profile, "efc_reference_uah")?, false)?;
    qualification.reserve_uwh = quantity(field(profile, "reserve_uwh")?, true)?;
    if (qualification.energy && (!qualification.current || qualification.reserve_uwh.is_none()))
        || (qualification.learned_capacity && !qualification.capacity_basis)
        || (qualification.efc_reference_uah.is_some() && (!qualification.current || !qualification.capacity_basis))
    {
        return Err("profile_dependency_missing");
    }
    if let Some(electrical) = profile.get("electrical_basis").filter(|value| !value.is_null()) {
        let electrical = object(electrical, &["basis", "series_cells", "parallel_cells", "nominal_pack_voltage_uv"])?;
        if identifier(field(electrical, "basis")?)? != "pack_terminal" {
            return Err("electrical_basis_unqualified");
        }
        let series = integer(electrical, "series_cells")?;
        let parallel = integer(electrical, "parallel_cells")?;
        if !(1..=32).contains(&series) || !(1..=32).contains(&parallel) || series * parallel > 64 {
            return Err("cell_topology_invalid");
        }
        qualification.series_cells = series as u32;
        qualification.parallel_cells = parallel as u32;
        qualification.nominal_pack_voltage_uv = quantity(field(electrical, "nominal_pack_voltage_uv")?, false)?;
    }
    if let Some(curve) = profile.get("charge_curve").filter(|value| !value.is_null()) {
        let curve = object(curve, &["conditions", "net_current_ua_by_soc"])?;
        if !(qualification.current && qualification.learned_capacity && qualification.capacity_basis) {
            return Err("charge_curve_basis_unqualified");
        }
        qualification.charge_curve_conditions = identifier(field(curve, "conditions")?)?.to_owned();
        let bands = field(curve, "net_current_ua_by_soc")?.as_array()
            .filter(|bands| bands.len() == qualification.qualified_charge_curve_ua.len())
            .ok_or("charge_curve_100_bands_required")?;
        for (band, value) in qualification.qualified_charge_curve_ua.iter_mut().zip(bands) {
            *band = quantity(value, false)?;
        }
    }
    Ok(qualification)
}

fn qualify(
    context: &IdentityContext<'_>,
    profile: Value,
    load_identity: impl FnOnce() -> ModelResult<Value>,
) -> ModelResult<ResolvedProfile> {
    let profile = object(&profile, &[
        "schema_version", "kind", "device", "profile_id", "qualification", "enable_control",
        "identities", "measurements", "efc_reference_uah", "reserve_uwh", "evidence_id", "electrical_basis", "charge_curve",
    ])?;
    if integer(profile, "schema_version")? != 1 || identifier(field(profile, "kind")?)? != "model_qualification"
        || identifier(field(profile, "device")?)? != "uke" || boolean(profile, "enable_control")?
    {
        return Err("profile_control_or_schema_rejected");
    }
    match identifier(field(profile, "qualification")?)? {
        "unqualified" => return Err("profile_unqualified"),
        "qualified" => (),
        _ => return Err("profile_qualification_invalid"),
    }
    let profile_id = identifier(field(profile, "profile_id")?)?;
    let evidence_id = digest(field(profile, "evidence_id")?)?;
    let expected = object(field(profile, "identities")?, &IDENTITIES)?;
    let qualification = qualifications(profile, profile_id)?;
    let identity = load_identity()?;
    let identity = object(&identity, &[
        "schema_version", "kind", "provider", "boot_id", "driver_instance_boottime_ns", "firmware_generation",
        "reviewed_at_boottime_ns", "expires_boottime_ns", "identities", "reviewed_identity", "evidence_id",
    ])?;
    if integer(identity, "schema_version")? != 1 || identifier(field(identity, "kind")?)? != "running_identity_attestation"
        || identifier(field(identity, "provider")?)? != "pmic_glink_power_supply"
        || !boolean(identity, "reviewed_identity")? || digest(field(identity, "evidence_id")?)? != evidence_id
    {
        return Err("identity_evidence_missing");
    }
    if identifier(field(identity, "boot_id")?)? != context.boot_id
        || integer(identity, "driver_instance_boottime_ns")? != context.driver_instance_ns
        || integer(identity, "firmware_generation")? != u64::from(context.firmware_generation)
    {
        return Err("identity_runtime_mismatch");
    }
    let reviewed = integer(identity, "reviewed_at_boottime_ns")?;
    let expires = integer(identity, "expires_boottime_ns")?;
    if reviewed > context.boottime_ns || expires <= context.boottime_ns || expires <= reviewed
        || expires - reviewed > 900_000_000_000
    {
        return Err("identity_attestation_expired");
    }
    let running = object(field(identity, "identities")?, &IDENTITIES)?;
    if identifier(field(expected, "kernel_release")?)? != context.kernel_release
        || identifier(field(running, "kernel_release")?)? != context.kernel_release
    {
        return Err("identity_kernel_mismatch");
    }
    for artifact in ARTIFACTS {
        if digest(field(expected, artifact)?)? != digest(field(running, artifact)?)? {
            return Err("identity_artifact_mismatch");
        }
    }
    Ok(ResolvedProfile {
        qualification,
        battery_id: digest(field(running, "pack_identity_sha256")?)?.to_owned(),
        reason: "model_inputs_qualified",
        assurance: "operator_attested_this_boot_not_hardware_authentication",
    })
}

pub(crate) fn resolve_profile(
    context: &IdentityContext<'_>,
    profile: &Path,
    identity: &Path,
    trusted_uid: libc::uid_t,
) -> ResolvedProfile {
    if context.fixture || !context.provider_verified || context.boot_id.is_empty() || context.kernel_release.is_empty()
        || context.driver_instance_ns == 0 || context.boottime_ns == 0
    {
        return ResolvedProfile::unqualified("identity_unqualified");
    }
    read(profile, trusted_uid).and_then(|profile| qualify(context, profile, || read(identity, trusted_uid)))
        .unwrap_or_else(ResolvedProfile::unqualified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_provider::verified_provider;
    use crate::qualification_record::parse;
    use crate::battery_model::checkpoint::tests::Scratch;
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn fixture() -> (IdentityContext<'static>, Value, Value, String) {
        let digest = "a".repeat(64);
        let ids = json!({
            "kernel_release": "fixture-1", "firmware_sha256": digest, "pack_identity_sha256": digest,
            "dt_sha256": digest, "module_manifest_sha256": digest,
        });
        let profile = json!({
            "schema_version": 1, "kind": "model_qualification", "device": "uke", "profile_id": "fixture-profile",
            "qualification": "qualified", "enable_control": false, "identities": ids,
            "measurements": {
                "current": true, "energy": true, "learned_capacity": true, "capacity_basis": true, "target_effective": false,
            },
            "efc_reference_uah": 1_000_000, "reserve_uwh": 100_000, "evidence_id": digest,
        });
        let attestation = json!({
            "schema_version": 1, "kind": "running_identity_attestation", "provider": "pmic_glink_power_supply",
            "boot_id": "b1", "driver_instance_boottime_ns": 1, "firmware_generation": 2,
            "reviewed_at_boottime_ns": 3, "expires_boottime_ns": 100_000_000_000u64,
            "identities": ids, "reviewed_identity": true, "evidence_id": digest,
        });
        let context = IdentityContext {
            provider_verified: true, fixture: false, kernel_release: "fixture-1", boot_id: "b1",
            driver_instance_ns: 1, boottime_ns: 4, firmware_generation: 2,
        };
        (context, profile, attestation, digest)
    }

    #[test]
    fn requires_reviewed_model_inputs_for_the_exact_runtime_identity() {
        let (context, mut profile, attestation, digest) = fixture();
        profile["electrical_basis"] = json!({
            "basis": "pack_terminal", "series_cells": 2, "parallel_cells": 1, "nominal_pack_voltage_uv": 7_400_000,
        });
        let mut bands = vec![json!(1_000_000); 80];
        bands.resize(100, Value::Null);
        profile["charge_curve"] = json!({
            "conditions": "profile:contract:thermal:load", "net_current_ua_by_soc": bands,
        });
        let result = qualify(&context, profile.clone(), || Ok(attestation.clone())).unwrap();
        assert_eq!(result.battery_id, digest);
        assert_eq!(result.assurance, "operator_attested_this_boot_not_hardware_authentication");
        assert!(result.qualification.current && !result.qualification.target_effective);
        assert_eq!(result.qualification.nominal_pack_voltage_uv, Some(7_400_000.0));
        assert_eq!(result.qualification.qualified_charge_curve_ua[79], Some(1_000_000.0));
        assert_eq!(result.qualification.qualified_charge_curve_ua[80], None);
        let mut stale = attestation.clone();
        stale["expires_boottime_ns"] = json!(4);
        assert_eq!(qualify(&context, profile.clone(), || Ok(stale)).err(), Some("identity_attestation_expired"));
        let mut different = attestation.clone();
        different["identities"]["dt_sha256"] = json!("b".repeat(64));
        assert_eq!(qualify(&context, profile.clone(), || Ok(different)).err(), Some("identity_artifact_mismatch"));
        profile["measurements"]["target_effective"] = json!(true);
        assert_eq!(qualify(&context, profile, || Ok(attestation)).err(), Some("effective_target_provider_unavailable"));
    }

    #[test]
    fn requires_private_record_integrity_and_a_verified_live_provider() {
        let (mut context, profile, attestation, _) = fixture();
        let root = Scratch::new();
        let file = root.0.join("profile.json");
        let identity = root.0.join("identity.json");
        let uid = unsafe { libc::geteuid() };
        assert_eq!(resolve_profile(&context, &file, &identity, uid).reason, "qualification_record_absent");
        fs::write(&file, profile.to_string()).unwrap();
        fs::write(&identity, attestation.to_string()).unwrap();
        assert_eq!(resolve_profile(&context, &file, &identity, uid).reason, "model_inputs_qualified");
        assert_eq!(parse(br#"{"schema_version":1,"schema_version":1}"#).err(), Some("profile_duplicate_key"));
        assert_eq!(parse(b"{\"data\":null}\0").err(), Some("profile_embedded_nul"));
        fs::set_permissions(&identity, fs::Permissions::from_mode(0o620)).unwrap();
        assert_eq!(resolve_profile(&context, &file, &identity, uid).reason, "qualification_record_untrusted");
        context.fixture = true;
        assert_eq!(resolve_profile(&context, &file, &identity, uid).reason, "identity_unqualified");
        context.fixture = false;
        fs::remove_file(&file).unwrap();
        symlink(&identity, &file).unwrap();
        assert_eq!(resolve_profile(&context, &file, &identity, uid).reason, "qualification_record_unreadable");
    }

    #[test]
    fn matches_bound_auxiliary_provider_identity_with_a_bounded_ancestor_search() {
        let root = Scratch::new();
        let sysfs = root.0.join("sys");
        let supply = sysfs.join("class/power_supply/battery");
        let provider = sysfs.join("devices/provider");
        let leaf = provider.join("bus0/bus1/power");
        let driver = sysfs.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let foreign = sysfs.join("foreign/qcom_battmgr.pmic_glink_power_supply");
        for directory in [&supply, &leaf, &driver, &foreign] {
            fs::create_dir_all(directory).unwrap();
        }
        symlink(&leaf, supply.join("device")).unwrap();
        symlink(&driver, provider.join("driver")).unwrap();
        assert_eq!(verified_provider(&supply, &sysfs), Some(provider.clone()));
        fs::remove_file(provider.join("driver")).unwrap();
        symlink(&foreign, provider.join("driver")).unwrap();
        assert_eq!(verified_provider(&supply, &sysfs), None);
        fs::remove_file(provider.join("driver")).unwrap();
        symlink(&driver, provider.join("driver")).unwrap();
        let distant = provider.join("bus0/bus1/bus2/bus3/bus4/power");
        fs::create_dir_all(&distant).unwrap();
        fs::remove_file(supply.join("device")).unwrap();
        symlink(&distant, supply.join("device")).unwrap();
        assert_eq!(verified_provider(&supply, &sysfs), None);
    }
}
