// SPDX-License-Identifier: MIT

use std::path::Path;

use serde_json::{json, Value};

use crate::qualification_record::{
    self as record, boolean, digest, field, identifier, integer, object, Object, ARTIFACTS,
    IDENTITIES,
};
use crate::sha256::sha256;

use super::policy::{Band, Profile, LEASE_RANGE};
use super::records::Context;
use super::Result;

const REVIEW_MAX_NS: u64 = 900_000_000_000;
const PROVIDER: &str = "pmic_glink_power_supply";
const REQUIRED_PROOFS: &[&str] = &[
    "firmware_abi", "ack_envelope", "threshold_readback", "autonomous_protection",
    "integrated_protection_inventory", "measurements", "source_lifecycle", "protocol_property_abi",
    "source_contract", "cable_contract", "usb_moisture_abi", "usb_moisture_response",
    "external_thermal_path", "input_suspend_abi", "input_suspend_effect", "input_suspend_restore",
    "periodic_charge_guard",
];
const CURRENT_PROOFS: &[&str] = &["current_abi", "current_readback", "firmware_cv", "current_restore"];

fn unsigned(input: &Object, key: &str) -> Result<u32> {
    let value = i32::try_from(integer(input, key)?).map_err(|_| "control_integer_out_of_range")?;
    Ok(value as u32)
}

fn signed(input: &Object, key: &str) -> Result<i32> {
    let value = field(input, key)?;
    if value.is_u64() {
        return unsigned(input, key).map(|number| number as i32);
    }
    let value = value.as_i64().ok_or("control_signed_integer_required")?;
    i32::try_from(value).map_err(|_| "control_integer_out_of_range")
}

fn load_limits(profile: &mut Profile, value: &Value) -> Result<()> {
    let limits = object(value, &[
        "temperature_min_deciC", "temperature_max_deciC", "battery_voltage_min_uv", "battery_voltage_max_uv",
        "battery_current_abs_max_ua", "lease_ns", "ack_bytes",
    ])?;
    profile.temperature_min = signed(limits, "temperature_min_deciC")?;
    profile.temperature_max = signed(limits, "temperature_max_deciC")?;
    profile.voltage_min_uv = unsigned(limits, "battery_voltage_min_uv")?;
    profile.voltage_max_uv = unsigned(limits, "battery_voltage_max_uv")?;
    profile.current_abs_max_ua = unsigned(limits, "battery_current_abs_max_ua")?;
    profile.lease_ns = integer(limits, "lease_ns")?;
    profile.ack_bytes = unsigned(limits, "ack_bytes")?;
    Ok(())
}

fn load_current(profile: &mut Profile, context: &Context, value: &Value) -> Result<()> {
    if !profile.current_control {
        return if value.is_null() { Ok(()) } else { Err("control_unused_current_limits") };
    }
    if !context.state.current_compiled {
        return Err("control_current_not_compiled");
    }
    let limits = object(value, &[
        "minimum_ua", "maximum_ua", "slow_ua", "restore_ua", "source_budget_battery_ua",
        "increase_step_ua", "increase_dwell_ns", "measurement_max_age_ns", "thermal_bands",
    ])?;
    profile.minimum_ua = unsigned(limits, "minimum_ua")?;
    profile.maximum_ua = unsigned(limits, "maximum_ua")?;
    profile.slow_ua = unsigned(limits, "slow_ua")?;
    profile.restore_ua = unsigned(limits, "restore_ua")?;
    profile.source_budget_ua = unsigned(limits, "source_budget_battery_ua")?;
    profile.increase_step_ua = unsigned(limits, "increase_step_ua")?;
    profile.increase_dwell_ns = integer(limits, "increase_dwell_ns")?;
    profile.measurement_max_age_ns = integer(limits, "measurement_max_age_ns")?;
    if profile.minimum_ua == 0 || profile.minimum_ua > profile.maximum_ua
        || profile.maximum_ua > profile.current_abs_max_ua
        || !(profile.minimum_ua..=profile.maximum_ua).contains(&profile.source_budget_ua)
        || !(profile.minimum_ua..=profile.source_budget_ua).contains(&profile.slow_ua)
        || !(profile.minimum_ua..=profile.source_budget_ua).contains(&profile.restore_ua)
        || !(1..=profile.maximum_ua).contains(&profile.increase_step_ua)
        || !(5_000_000_000..=300_000_000_000).contains(&profile.increase_dwell_ns)
        || !(1..=5_000_000_000).contains(&profile.measurement_max_age_ns)
    {
        return Err("control_current_limits_invalid");
    }
    let bands = field(limits, "thermal_bands")?.as_array()
        .filter(|bands| (1..=8).contains(&bands.len())).ok_or("control_current_bands_invalid")?;
    for value in bands {
        let entry = object(value, &["minimum_deciC", "maximum_deciC", "maximum_ua", "maximum_uv"])?;
        let band = Band {
            minimum_decic: signed(entry, "minimum_deciC")?,
            maximum_decic: signed(entry, "maximum_deciC")?,
            maximum_ua: unsigned(entry, "maximum_ua")?,
            maximum_uv: unsigned(entry, "maximum_uv")?,
        };
        if band.minimum_decic < profile.temperature_min || band.maximum_decic > profile.temperature_max
            || band.minimum_decic >= band.maximum_decic
            || profile.bands.last().is_some_and(|last| band.minimum_decic < last.maximum_decic)
            || band.maximum_ua > profile.maximum_ua || (band.maximum_ua != 0 && band.maximum_ua < profile.minimum_ua)
            || band.maximum_uv <= profile.voltage_min_uv || band.maximum_uv > profile.voltage_max_uv
        {
            return Err("control_current_band_invalid");
        }
        profile.bands.push(band);
    }
    Ok(())
}

fn verify_epoch(context: &Context, input: &Object, reason: &'static str) -> Result<()> {
    let stamp = context.state.stamp;
    if identifier(field(input, "boot_id")?)? != context.boot_id
        || integer(input, "driver_instance_boottime_ns")? != stamp.instance
        || integer(input, "firmware_generation")? != u64::from(stamp.firmware)
        || integer(input, "source_event_generation")? != u64::from(stamp.source)
    {
        return Err(reason);
    }
    Ok(())
}

fn qualify(
    context: &Context,
    path: &Path,
    uid: libc::uid_t,
    load_identity: impl FnOnce() -> Result<Value>,
) -> Result<Profile> {
    if !context.provider_verified || !context.state.compiled || context.state.stamp.instance == 0
        || context.boottime_ns == 0 || context.boot_id.is_empty() || context.kernel_release.is_empty()
    {
        return Err("control_provider_unqualified");
    }
    if !context.state.protection_compiled {
        return Err("control_protection_backend_unavailable");
    }
    let (input, bytes) = record::read_with_bytes(path, uid)?;
    let input = object(&input, &[
        "schema_version", "kind", "device", "qualification", "enable_control", "backend", "identities", "evidence_id",
        "proofs", "limits", "source_type", "cap_resume_percent", "may_change_feature", "standard_clients", "current_control",
        "current_limits", "external_thermal_limits", "safety_backend",
    ])?;
    if integer(input, "schema_version")? != 1 || identifier(field(input, "kind")?)? != "control_qualification"
        || identifier(field(input, "device")?)? != "uke"
    {
        return Err("control_profile_schema_invalid");
    }
    if identifier(field(input, "qualification")?)? != "qualified" || !boolean(input, "enable_control")? {
        return Err("control_profile_unqualified");
    }
    if identifier(field(input, "backend")?)? != "qti_uke_charge_control_v1" {
        return Err("control_backend_unknown");
    }
    if identifier(field(input, "safety_backend")?)? != "uke_os3_0_304_input_suspend53_v1" {
        return Err("control_safety_backend_unknown");
    }
    let evidence_id = digest(field(input, "evidence_id")?)?;
    let mut profile = Profile {
        may_enable: boolean(input, "may_change_feature")?,
        standard_clients: boolean(input, "standard_clients")?,
        current_control: boolean(input, "current_control")?,
        ..Profile::default()
    };
    let proof_keys: Vec<_> = REQUIRED_PROOFS.iter().chain(CURRENT_PROOFS).copied()
        .chain(["enable_feature"]).collect();
    let proof = object(field(input, "proofs")?, &proof_keys)?;
    for key in REQUIRED_PROOFS {
        digest(field(proof, key)?)?;
    }
    let sensors = ["charger", "connector", "connector2"];
    let external = object(field(input, "external_thermal_limits")?, &sensors)?;
    for (range, name) in profile.external_thermal.iter_mut().zip(sensors) {
        let sensor = object(field(external, name)?, &["minimum_mC", "maximum_mC"])?;
        range.minimum_mc = signed(sensor, "minimum_mC")?;
        range.maximum_mc = signed(sensor, "maximum_mC")?;
        if range.minimum_mc >= range.maximum_mc {
            return Err("control_external_thermal_limits_invalid");
        }
    }
    let enable = field(proof, "enable_feature")?;
    if profile.may_enable || !enable.is_null() {
        digest(enable)?;
    }
    for key in CURRENT_PROOFS {
        let value = field(proof, key)?;
        if profile.current_control || !value.is_null() {
            digest(value)?;
        }
    }
    load_limits(&mut profile, field(input, "limits")?)?;
    profile.usb_type = unsigned(input, "source_type")?;
    profile.cap_resume_percent = unsigned(input, "cap_resume_percent")?;
    if profile.temperature_min >= profile.temperature_max || profile.voltage_min_uv == 0
        || profile.voltage_min_uv >= profile.voltage_max_uv || profile.current_abs_max_ua == 0
        || !LEASE_RANGE.contains(&profile.lease_ns) || !(12..=4096).contains(&profile.ack_bytes)
        || !(1..=64).contains(&profile.usb_type) || !(50..80).contains(&profile.cap_resume_percent)
    {
        return Err("control_limits_invalid");
    }
    load_current(&mut profile, context, field(input, "current_limits")?)?;
    let expected = object(field(input, "identities")?, &IDENTITIES)?;
    if identifier(field(expected, "kernel_release")?)? != context.kernel_release {
        return Err("control_kernel_mismatch");
    }
    let identity = load_identity()?;
    let identity = object(&identity, &[
        "schema_version", "kind", "provider", "boot_id", "driver_instance_boottime_ns", "firmware_generation",
        "source_event_generation", "reviewed_at_boottime_ns", "expires_boottime_ns", "identities", "reviewed_control",
        "evidence_id", "control_profile_sha256",
    ])?;
    profile.evidence = sha256(&bytes).map_err(|_| "control_profile_digest_failed")?;
    if integer(identity, "schema_version")? != 1 || identifier(field(identity, "kind")?)? != "control_identity_attestation"
        || identifier(field(identity, "provider")?)? != PROVIDER || !boolean(identity, "reviewed_control")?
        || digest(field(identity, "evidence_id")?)? != evidence_id
        || digest(field(identity, "control_profile_sha256")?)? != profile.evidence
    {
        return Err("control_attestation_invalid");
    }
    verify_epoch(context, identity, "control_running_identity_mismatch")?;
    profile.reviewed_ns = integer(identity, "reviewed_at_boottime_ns")?;
    profile.expires_ns = integer(identity, "expires_boottime_ns")?;
    if profile.reviewed_ns == 0 || profile.reviewed_ns <= context.state.invalidation_ns
        || profile.reviewed_ns > context.boottime_ns || profile.expires_ns <= context.boottime_ns
        || profile.expires_ns <= profile.reviewed_ns || profile.expires_ns - profile.reviewed_ns > REVIEW_MAX_NS
    {
        return Err("control_attestation_expired");
    }
    let running = object(field(identity, "identities")?, &IDENTITIES)?;
    if identifier(field(running, "kernel_release")?)? != context.kernel_release {
        return Err("control_attested_kernel_mismatch");
    }
    for key in ARTIFACTS {
        if digest(field(expected, key)?)? != digest(field(running, key)?)? {
            return Err("control_artifact_mismatch");
        }
    }
    profile.qualified = true;
    profile.reason = "operator_attested_control_evidence_not_hardware_authentication";
    Ok(profile)
}

pub(super) fn resolve(context: &Context, path: &Path, identity: &Path, uid: libc::uid_t) -> Profile {
    qualify(context, path, uid, || record::read(identity, uid)).unwrap_or_else(|reason| Profile {
        reason,
        ..Profile::default()
    })
}

pub(super) fn review_identity(context: &Context, path: &Path, review: &Path, uid: libc::uid_t) -> Result<String> {
    let review = record::read(review, uid)?;
    let review = object(&review, &[
        "schema_version", "kind", "reviewed_control", "evidence_id", "control_profile_sha256", "identities", "boot_id",
        "driver_instance_boottime_ns", "firmware_generation", "source_event_generation", "expires_boottime_ns",
    ])?;
    if integer(review, "schema_version")? != 1 || identifier(field(review, "kind")?)? != "control_artifact_review"
        || !boolean(review, "reviewed_control")?
    {
        return Err("control_review_required");
    }
    verify_epoch(context, review, "control_review_epoch_mismatch")?;
    let expiry = integer(review, "expires_boottime_ns")?;
    if context.boottime_ns == 0 || expiry <= context.boottime_ns || expiry - context.boottime_ns > REVIEW_MAX_NS {
        return Err("control_review_expiry_invalid");
    }
    let identities = object(field(review, "identities")?, &IDENTITIES)?;
    let mut attestation = json!({
        "schema_version": 1,
        "kind": "control_identity_attestation",
        "provider": PROVIDER,
        "reviewed_control": true,
        "boot_id": identifier(field(review, "boot_id")?)?,
        "driver_instance_boottime_ns": context.state.stamp.instance,
        "firmware_generation": context.state.stamp.firmware,
        "source_event_generation": context.state.stamp.source,
        "reviewed_at_boottime_ns": context.boottime_ns,
        "expires_boottime_ns": expiry,
        "evidence_id": digest(field(review, "evidence_id")?)?,
        "control_profile_sha256": digest(field(review, "control_profile_sha256")?)?,
        "identities": { "kernel_release": identifier(field(identities, "kernel_release")?)? },
    });
    for key in ARTIFACTS {
        attestation["identities"][key] = json!(digest(field(identities, key)?)?);
    }
    let output = format!("{attestation}\n");
    qualify(context, path, uid, || Ok(attestation))?;
    Ok(output)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::charge_backend::{records::State, Stamp};
    use std::fs;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::PathBuf;

    pub(in crate::charge_backend) struct Scratch(pub(in crate::charge_backend) PathBuf);

    impl Scratch {
        pub(in crate::charge_backend) fn new() -> Self {
            let mut template = b"/tmp/uke-charge-profile.XXXXXX\0".to_vec();
            let directory = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
            assert!(!directory.is_null());
            template.pop();
            Self(PathBuf::from(String::from_utf8(template).unwrap()))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn fixture() -> (Context, Value, Value) {
        let evidence = "a".repeat(64);
        let identities = json!({
            "kernel_release": "fixture-1", "firmware_sha256": evidence, "pack_identity_sha256": evidence,
            "dt_sha256": evidence, "module_manifest_sha256": evidence,
        });
        let mut proofs = json!({});
        for proof in REQUIRED_PROOFS.iter().chain(CURRENT_PROOFS).copied().chain(["enable_feature"]) {
            proofs[proof] = json!(evidence);
        }
        let thermal = json!({"minimum_mC": -2_000, "maximum_mC": 45_000});
        let context = Context {
            provider_verified: true, boot_id: "fixture-boot".into(), kernel_release: "fixture-1".into(), boottime_ns: 100,
            state: State {
                compiled: true, protection_compiled: true, current_compiled: true, invalidation_ns: 90,
                stamp: Stamp { instance: 3, generation: 4, firmware: 5, source: 6 }, ..State::default()
            },
        };
        let profile = json!({
            "schema_version": 1, "kind": "control_qualification", "device": "uke", "qualification": "qualified",
            "enable_control": true, "backend": "qti_uke_charge_control_v1", "identities": identities,
            "evidence_id": evidence, "proofs": proofs, "source_type": 1, "cap_resume_percent": 75,
            "may_change_feature": true, "standard_clients": true, "current_control": true,
            "safety_backend": "uke_os3_0_304_input_suspend53_v1",
            "external_thermal_limits": {"charger": thermal, "connector": thermal, "connector2": thermal},
            "limits": {"temperature_min_deciC": -10, "temperature_max_deciC": 450,
                "battery_voltage_min_uv": 3_000_000, "battery_voltage_max_uv": 4_400_000,
                "battery_current_abs_max_ua": 2_000_000, "lease_ns": 15_000_000_000u64, "ack_bytes": 12},
            "current_limits": {"minimum_ua": 200_000, "maximum_ua": 1_500_000, "slow_ua": 300_000,
                "restore_ua": 500_000, "source_budget_battery_ua": 1_000_000, "increase_step_ua": 100_000,
                "increase_dwell_ns": 5_000_000_000u64, "measurement_max_age_ns": 1_000_000_000,
                "thermal_bands": [{"minimum_deciC": 0, "maximum_deciC": 400, "maximum_ua": 1_000_000,
                    "maximum_uv": 4_350_000}]},
        });
        let review = json!({
            "schema_version": 1, "kind": "control_artifact_review", "reviewed_control": true,
            "evidence_id": evidence, "control_profile_sha256": null, "identities": identities,
            "boot_id": context.boot_id, "driver_instance_boottime_ns": 3, "firmware_generation": 5,
            "source_event_generation": 6, "expires_boottime_ns": 1_000,
        });
        (context, profile, review)
    }

    fn write_inputs(directory: &Path, profile: &Value, review: &mut Value) -> (PathBuf, PathBuf) {
        let profile_path = directory.join("profile.json");
        let review_path = directory.join("review.json");
        let bytes = format!("{profile:#}\n");
        fs::write(&profile_path, &bytes).unwrap();
        review["control_profile_sha256"] = json!(sha256(bytes.as_bytes()).unwrap());
        fs::write(&review_path, review.to_string()).unwrap();
        (profile_path, review_path)
    }

    fn compare_reference(path: &Path, review: &Path, expected: &str) {
        if let Some(reference) = std::env::var_os("UKE_CHARGE_PROFILE_REFERENCE") {
            let result = std::process::Command::new(reference).arg(path).arg(review).output().unwrap();
            assert!(result.status.success(), "{result:?}");
            assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
        }
    }

    #[test]
    fn profile_and_review_bind_the_exact_running_artifacts_and_disk_bytes() {
        let root = Scratch::new();
        let (mut context, profile, mut review) = fixture();
        let (path, review_path) = write_inputs(&root.0, &profile, &mut review);
        let identity = root.0.join("identity.json");
        let uid = unsafe { libc::geteuid() };
        let output = review_identity(&context, &path, &review_path, uid).unwrap();
        compare_reference(&path, &review_path, &output);
        fs::write(&identity, &output).unwrap();
        let accepted = resolve(&context, &path, &identity, uid);
        assert!(accepted.qualified && accepted.standard_clients);
        assert_eq!((accepted.slow_ua, accepted.restore_ua, accepted.external_thermal[2].minimum_mc), (300_000, 500_000, -2_000));
        context.state.stamp.source += 1;
        assert_eq!(resolve(&context, &path, &identity, uid).reason, "control_running_identity_mismatch");
        assert_eq!(review_identity(&context, &path, &review_path, uid).err(), Some("control_review_epoch_mismatch"));
        context.state.stamp.source -= 1;
        context.state.invalidation_ns = 100;
        assert_eq!(resolve(&context, &path, &identity, uid).reason, "control_attestation_expired");
        context.state.invalidation_ns = 90;
        fs::write(&path, profile.to_string()).unwrap();
        assert_eq!(resolve(&context, &path, &identity, uid).reason, "control_attestation_invalid");
        let (_, review_path) = write_inputs(&root.0, &profile, &mut review);
        review["identities"]["dt_sha256"] = json!("b".repeat(64));
        fs::write(&review_path, review.to_string()).unwrap();
        let expected = "control_artifact_mismatch";
        assert_eq!(review_identity(&context, &path, &review_path, uid).err(), Some(expected));
        compare_reference(&path, &review_path, &format!("{expected}\n"));
    }

    #[test]
    fn refuses_untrusted_records_and_out_of_policy_proofs_and_limits() {
        let root = Scratch::new();
        let (context, profile, mut review) = fixture();
        let uid = unsafe { libc::geteuid() };
        for (key, value, reason) in [
            ("/proofs/usb_moisture_response", Value::Null, "profile_string_required"),
            ("/current_limits/slow_ua", json!(1_100_000), "control_current_limits_invalid"),
            ("/current_limits/thermal_bands/0/maximum_uv", json!(4_500_000), "control_current_band_invalid"),
            ("/external_thermal_limits/charger/maximum_mC", json!(-2_001), "control_external_thermal_limits_invalid"),
            ("/cap_resume_percent", json!(80), "control_limits_invalid"),
            ("/limits/ack_bytes", json!(2_147_483_648u64), "control_integer_out_of_range"),
        ] {
            let mut candidate = profile.clone();
            *candidate.pointer_mut(key).unwrap() = value;
            let (path, review_path) = write_inputs(&root.0, &candidate, &mut review);
            assert_eq!(review_identity(&context, &path, &review_path, uid).err(), Some(reason));
            compare_reference(&path, &review_path, &format!("{reason}\n"));
        }
        let (path, review_path) = write_inputs(&root.0, &profile, &mut review);
        fs::set_permissions(&review_path, fs::Permissions::from_mode(0o622)).unwrap();
        assert_eq!(review_identity(&context, &path, &review_path, uid).err(), Some("qualification_record_untrusted"));
        let unexpected = root.0.join("symlink.json");
        symlink(&path, &unexpected).unwrap();
        assert_eq!(resolve(&context, &unexpected, &review_path, uid).reason, "qualification_record_unreadable");
    }
}
