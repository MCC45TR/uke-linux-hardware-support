// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::process::Command;
use std::time::Duration;

use serde_json::{json, Value};

use crate::process::capture_stdout_quiet;

fn query(program: &str, arguments: &[&str], status: i32, limit: usize) -> Option<Vec<u8>> {
    let mut command = Command::new(program);
    let (result, stdout) = capture_stdout_quiet(command.args(arguments), Duration::from_secs(5), limit).ok()?;
    (result.code() == Some(status)).then_some(stdout)
}

fn release(value: &[u8]) -> &str {
    let value = std::str::from_utf8(value).unwrap_or_default().trim_end_matches('\n');
    let recognized = value.strip_suffix("-unstable").unwrap_or(value);
    let numeric = |field: &str| !field.is_empty() && field.bytes().all(|byte| byte.is_ascii_digit());
    if let Some((base, revision)) = recognized.split_once('-') {
        let components: Vec<_> = base.split('.').collect();
        if components.len() == 3 && components.into_iter().all(numeric) && numeric(revision) {
            return value;
        }
    }
    "unknown"
}

fn native_readiness(response: &[u8]) -> Option<Value> {
    let response = std::str::from_utf8(response).ok()?.trim_end_matches('\n');
    if response.len() > 8192 {
        return None;
    }
    let value: Value = serde_json::from_str(response).ok()?;
    let evidence = value["physical_evidence"].as_object()?;
    if value["schema_version"].as_f64() != Some(1.0)
        || value["requested_gain_ceiling"].as_f64() != Some(243.0)
        || value["binary_gain_ceiling"].as_f64() != Some(223.0)
        || value["decision"].as_str() != Some("blocked")
        || value["gain_243_admissible"].as_bool() != Some(false)
        || value["physical_protection_qualified"].as_bool() != Some(false)
        || evidence.len() != 8
        || evidence.values().any(|entry| entry.as_str() != Some("unverified"))
    {
        return None;
    }
    Some(json!({
        "authenticated_interface": value["authenticated_interface"].as_bool()?,
        "provisioned": value["provisioned"].as_bool()?,
        "protected_graph_running": value["protected_graph_running"].as_bool()?,
        "protection_state": value["protection_state"].as_str()?,
    }))
}

// The mixer exposes two aggregate comparisons. Reading this cache cannot
// refresh a stale sample or infer that the DSP applied a calibration.
fn coil_evidence(bytes: &[u8]) -> Option<Value> {
    let mut lines = std::str::from_utf8(bytes).ok()?.lines().map(str::trim);
    if !lines.next()?.ends_with(",iface=MIXER,name='FS19xx Last Coil Match'")
        || lines.next()? != "; type=ENUMERATED,access=r--v----,values=2,items=5"
    {
        return None;
    }
    let labels = ["Unavailable", "Neither", "Staged only", "Preset only", "Both"];
    for (index, name) in labels.iter().enumerate() {
        if lines.next()? != format!("; Item #{index} '{name}'") {
            return None;
        }
    }
    let values = lines.next()?.strip_prefix(": values=")?;
    let (r0, temp) = values.split_once(',')?;
    if lines.next().is_some() { return None; }
    let classify = |value: &str| match value {
        "0" => Some("unavailable"),
        "1" => Some("neither"),
        "2" => Some("staged_only"),
        "3" => Some("preset_only"),
        "4" => Some("both"),
        _ => None,
    };
    Some(json!({
        "resistance": classify(r0)?,
        "temperature": classify(temp)?,
    }))
}

fn cached_coil_evidence(report: &Value) -> Option<Value> {
    if report["model_matched"] != true || report["protected_controls_visible"] != true
        || report["native_readiness"]["protected_graph_running"] != true {
        return None;
    }
    let bytes = query("/usr/bin/amixer", &["-D", "hw:POCOPadX1", "cget",
        "name=FS19xx Last Coil Match"], 0, 2048)?;
    coil_evidence(&bytes)
}

fn report(kernel: &str, model: bool, read_only: bool, installed: bool, controls: Option<&[u8]>, native: Option<Value>) -> Value {
    let visible = controls.is_some_and(|output| {
        let names = String::from_utf8_lossy(output);
        names.contains("name='FS19xx Runtime Provisioning'") && names.contains("name='FS19xx Protection State'")
    });
    let mut blockers = Vec::new();
    for (condition, message) in [
        (!model, "model_not_matched"),
        (!read_only, "persist_not_verified_read_only"),
        (!installed, "runtime_not_installed"),
        (controls.is_none(), "protected_kernel_controls_unavailable"),
        (controls.is_some() && !visible, "protected_kernel_controls_missing"),
        (native.is_none(), "authenticated_runtime_readiness_unavailable"),
        (!native.as_ref().is_some_and(|value| value["provisioned"] == true), "calibration_provisioning_unverified"),
        (!native.as_ref().is_some_and(|value| value["protected_graph_running"] == true), "protected_graph_not_observed_running"),
    ] {
        if condition {
            blockers.push(message);
        }
    }
    blockers.extend([
        "dsp_protection_mode_unverified",
        "electrical_calibration_and_physical_binding_unverified",
        "gain_transfer_function_unverified",
        "vi_mapping_scaling_continuity_unverified",
        "power_limit_unverified",
        "coil_temperature_limit_unverified",
        "excursion_limit_unverified",
        "fault_response_deadline_unverified",
        "gain243_final_writer_not_admitted",
    ]);
    json!({
        "schema_version": 1,
        "kernel_release": kernel,
        "model_matched": model,
        "requested_gain_ceiling": 243,
        "gain_243_admissible": false,
        "decision": "blocked",
        "persist_mount_read_only": read_only,
        "runtime_installed": installed,
        "controls_query_succeeded": controls.is_some(),
        "protected_controls_visible": visible,
        "native_readiness": native,
        "blockers": blockers,
    })
}

pub fn run_cli(args: &[OsString]) -> u8 {
    match args {
        [option] if option == "--help" => {
            println!("Usage: uke-speaker-gain-preflight [--json]");
            println!("Reports metadata only; exits2 while physical qualification is incomplete.");
            return 0;
        }
        [option] if option == "--json" => {}
        [] => {}
        _ => return 1,
    }
    let kernel = query("/usr/bin/uname", &["-r"], 0, 512).unwrap_or_default();
    let mut compatible = Vec::new();
    let model = File::open("/sys/firmware/devicetree/base/compatible")
        .and_then(|file| file.take(4097).read_to_end(&mut compatible))
        .is_ok_and(|size| size <= 4096 && compatible.split(|&byte| byte == 0).any(|name| name == b"xiaomi,uke"));
    let read_only = query("/usr/bin/findmnt", &["-nr", "-M", "/mnt/vendor/persist", "-o", "OPTIONS"], 0, 4096)
        .is_some_and(|options| String::from_utf8_lossy(&options).trim_end_matches('\n').split(',').any(|item| item == "ro"));
    let installed = query("/usr/bin/rpm", &["-q", "--whatprovides", "uke-speaker-runtime(gain-readiness-v1)"], 0, 65536).is_some();
    let controls = query("/usr/bin/amixer", &["-c", "POCOPadX1", "controls"], 0, 65536);
    let native = query("/usr/bin/uke-speaker-runtime", &["--gain-readiness"], 2, 8193).as_deref().and_then(native_readiness);
    let mut report = report(release(&kernel), model, read_only, installed, controls.as_deref(), native);
    report["last_coil_match"] = cached_coil_evidence(&report).unwrap_or(Value::Null);
    let mut output = io::stdout().lock();
    if serde_json::to_writer_pretty(&mut output, &report).is_err() || writeln!(&mut output).is_err() {
        return 1;
    }
    2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_coil_comparisons_are_independent_and_never_an_admission() {
        let prefix = "numid=1,iface=MIXER,name='FS19xx Last Coil Match'\n\
            ; type=ENUMERATED,access=r--v----,values=2,items=5\n\
            ; Item #0 'Unavailable'\n; Item #1 'Neither'\n; Item #2 'Staged only'\n\
            ; Item #3 'Preset only'\n; Item #4 'Both'\n  : values=";
        let parse = |pair: &str| coil_evidence(format!("{prefix}{pair}\n").as_bytes());
        assert_eq!(parse("3,3").unwrap(), json!({"resistance":"preset_only","temperature":"preset_only"}));
        assert_eq!(parse("2,4").unwrap(), json!({"resistance":"staged_only","temperature":"both"}));
        assert_eq!(parse("0,0").unwrap()["temperature"], "unavailable");
        for pair in ["2", "2,2,2", "2,5", "02,2", "3,3\n: values=2,2"] {
            assert!(parse(pair).is_none());
        }
        let wrong = format!("{prefix}2,2").replace("Preset only", "Staged only");
        assert!(coil_evidence(wrong.as_bytes()).is_none());
        let mut idle = report("unknown", true, true, true, None, None);
        assert!(cached_coil_evidence(&idle).is_none());
        idle["last_coil_match"] = parse("2,2").unwrap();
        assert_eq!(idle["gain_243_admissible"], false);
        assert_eq!(idle["decision"], "blocked");
    }

    #[test]
    fn retains_blocked_diagnostics_even_when_runtime_metadata_matches() {
        let mut payload = json!({
            "schema_version": 1,
            "requested_gain_ceiling": 243,
            "binary_gain_ceiling": 223,
            "decision": "blocked",
            "gain_243_admissible": false,
            "physical_protection_qualified": false,
            "authenticated_interface": true,
            "provisioned": true,
            "protected_graph_running": true,
            "protection_state": "running",
            "physical_evidence": (0..8).map(|value| (value.to_string(), "unverified")).collect::<std::collections::BTreeMap<_, _>>(),
        });
        let native = native_readiness(&serde_json::to_vec(&payload).unwrap()).unwrap();
        let progress = report("7.3.6-47-unstable", true, true, true,
            Some(b"name='FS19xx Runtime Provisioning'\nname='FS19xx Protection State'\n"), Some(native));
        assert_eq!(progress["protected_controls_visible"], true);
        assert_eq!(progress["gain_243_admissible"], false);
        assert_eq!(progress["blockers"].as_array().unwrap().len(), 9);
        payload["binary_gain_ceiling"] = json!(243);
        assert!(native_readiness(&serde_json::to_vec(&payload).unwrap()).is_none());
        let missing = report("unknown", false, false, false, None, None);
        assert_eq!(missing["blockers"].as_array().unwrap().len(), 16);
        assert_eq!(missing["blockers"][3], "protected_kernel_controls_unavailable");
        assert_eq!(release(b"7.3.6-47\n"), "7.3.6-47");
        assert_eq!(release(b"7.3.6-47-unstable\n"), "7.3.6-47-unstable");
        assert_eq!(release(b"7.3.6-47-unstable-extra\n"), "unknown");
    }
}
