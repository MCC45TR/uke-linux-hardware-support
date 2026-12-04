// SPDX-License-Identifier: MIT

use std::os::unix::process::CommandExt;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ukectl-cli"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn emits_the_existing_version_schema_and_legacy_help() {
    let version = run(&["--json", "--version"]);
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!(
            "{{\"program\":\"uke-control\",\"version\":\"{}\",\"license\":\"MIT\"}}\n",
            env!("CARGO_PKG_VERSION")
        )
    );

    let help = run(&["brunch", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout)
        .unwrap()
        .starts_with("Usage: uke-control channel status\n"));
}

#[test]
fn preserves_usage_error_stderr_and_status() {
    let output = run(&["--json", "swap", "--json"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(output.stdout.is_empty());
    assert_eq!(
        output.stderr,
        b"{\"schema\":\"org.uke.control.error.v1\",\"error\":{\"code\":\"USAGE_ERROR\",\"message\":\"--json was specified more than once\",\"retryable\":false,\"operation_id\":null},\"exit_status\":64}\n"
    );

    let output = run(&["--json", "update", "--", "--help"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(String::from_utf8(output.stderr)
        .unwrap()
        .contains("unexpected operand after '--': --help"));
}

#[test]
fn frontend_terminal_companion_revalidates_requests_before_execution() {
    let run_companion = |arguments: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_frontend-request"))
            .args(arguments).output().unwrap()
    };
    let help = run_companion(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage: frontend-request ACTION_ID"));
    for (arguments, expected) in [
        (&["status"][..], "Use the read-only query interface"),
        (&["update.apply", "value=a", "value=b"][..], "Parameters must be distinct KEY=VALUE arguments"),
    ] {
        let output = run_companion(arguments);
        assert_eq!(output.status.code(), Some(64));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains(expected));
    }
    let output = run_companion(&["update.apply"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let expected = if unsafe { libc::geteuid() } == 0 {
        "Run Uke Control as your normal session user"
    } else {
        "This request requires an interactive terminal"
    };
    assert!(String::from_utf8_lossy(&output.stderr).contains(expected));
}

#[test]
fn terminal_and_legacy_name_open_the_integrated_interface() {
    let help = run(&["tui", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Open the built-in interface"));

    let legacy = Command::new(env!("CARGO_BIN_EXE_ukectl-cli"))
        .arg0("uke-control-tui").arg("--version").output().unwrap();
    assert!(legacy.status.success());
    assert_eq!(legacy.stdout, format!("uke-control {}\n", env!("CARGO_PKG_VERSION")).as_bytes());

    let output = run(&["--json", "tui"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("tui requires a terminal"));
}

#[test]
fn background_io_requires_an_explicit_command_and_verified_scope() {
    let help = run(&["io-budget", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("io-budget run -- COMMAND"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("io-budget run --device /dev/DEVICE -- COMMAND"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("io-budget run --path FILE_OR_DIRECTORY -- COMMAND"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("io-budget copy [--limits"));
    let invalid_path = run(&["io-budget", "run", "--path", "/dev/null", "--", "/usr/bin/true"]);
    assert_eq!(invalid_path.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid_path.stderr).contains("existing regular file or directory"));
    assert_eq!(run(&["io-budget", "run", "--"]).status.code(), Some(64));
    assert_eq!(run(&["io-budget", "run", "true"]).status.code(), Some(64));
    assert_eq!(run(&["io-budget", "run", "--device", "/dev/null", "--"]).status.code(), Some(64));
    let invalid = run(&["io-budget", "run", "--device", "/dev/null", "--", "/usr/bin/true"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Choose a whole physical block device"));
    let outside = run(&["io-budget", "exec-in-scope", "--", "/usr/bin/true", "--help"]);
    assert_eq!(outside.status.code(), Some(1));
    assert!(outside.stdout.is_empty());
    assert!(String::from_utf8_lossy(&outside.stderr).contains("outside the Uke background slice"));
}

#[test]
fn background_copy_requires_one_source_one_new_destination_and_applied_limits() {
    assert_eq!(run(&["io-budget", "copy", "--", "source"]).status.code(), Some(64));
    assert_eq!(run(&["io-budget", "copy", "--limits", "0", "1", "1", "1", "--", "source", "dest"])
        .status.code(), Some(64));
    let existing = run(&["io-budget", "copy", "--", "/dev/null", "/dev/null"]);
    assert_eq!(existing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&existing.stderr).contains("The destination already exists"));
    let unscoped = run(&["io-budget", "copy-in-scope", "--", "/dev/null", "dest"]);
    assert_eq!(unscoped.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unscoped.stderr).contains("outside the Uke background slice"));
}

#[test]
fn exposes_swap_status_without_disclosing_private_policy() {
    let output = run(&["swap", "--json", "status"]);
    assert!(output.status.success());
    let status = String::from_utf8(output.stdout).unwrap();
    assert!(status.starts_with("{\"schema\":\"org.uke.control.swap.v1\","));
    // The non-root COPR test user must see the public policy placeholder.
    if unsafe { libc::geteuid() } != 0 {
        assert!(status.contains("\"policy\":\"root-private (sudo to inspect)\""));
        let denial = run(&["--json", "swap", "apply"]);
        assert_eq!(denial.status.code(), Some(1));
        assert!(String::from_utf8(denial.stderr)
            .unwrap()
            .contains("This setting requires root; use sudo uke-control"));
    }
}

#[test]
fn exposes_completion_and_inventory_without_modifying_state() {
    let options = run(&["--json", "complete", "--", "--j"]);
    assert!(options.status.success());
    assert_eq!(options.stdout, b"{\"candidates\":[\"--json\"],\"schema\":\"org.uke.control.completions.v1\"}\n");

    let status = run(&["capabilities", "--json"]);
    assert!(status.status.success());
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["schema"], "org.uke.control.capabilities.v1");
    assert_eq!(status["metadata_only"], true);
    assert!(status["hardware_controls_qualified"].is_null());

    let inventory = run(&["inventory", "--json"]);
    assert!(inventory.status.success(), "{}", String::from_utf8_lossy(&inventory.stderr));
    let inventory: serde_json::Value = serde_json::from_slice(&inventory.stdout).unwrap();
    assert!(inventory["blockdevices"].is_array());

    let bad_policy = run(&["set", "rollback-unknown"]);
    assert_eq!(bad_policy.status.code(), Some(64));
}

#[test]
fn compares_and_exports_local_overview_files_through_the_cli() {
    use std::fs;
    let directory = std::env::temp_dir().join(format!("ukectl-overview-cli-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let input = directory.join("snapshot.json");
    let output = directory.join("support.json");
    fs::write(&input, br#"{"schema":"org.uke.control.overview.v1","components":[{"component":"usb","availability":"available","data":{"serial":"test-private"}}]}"#).unwrap();
    let input = input.to_str().unwrap();
    let output = output.to_str().unwrap();
    let fixture = run(&["--json", "overview", "--fixture", input]);
    assert!(fixture.status.success());
    let fixture: serde_json::Value = serde_json::from_slice(&fixture.stdout).unwrap();
    assert_eq!(fixture["simulation"], true);
    let compare = run(&["--json", "compare", input, input]);
    assert!(compare.status.success());
    let report: serde_json::Value = serde_json::from_slice(&compare.stdout).unwrap();
    assert_eq!(report["changes"], serde_json::json!([]));
    let exported = run(&["--json", "support", "export", input, output]);
    assert!(exported.status.success());
    assert!(!fs::read_to_string(output).unwrap().contains("test-private"));
    assert_eq!(run(&["--json", "support", "export", input, output]).status.code(), Some(1));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn reports_live_wake_permissions_and_desktop_without_claiming_physical_acceptance() {
    let output = run(&["--json", "overview", "sleep"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let snapshot: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let sleep = &snapshot["components"][0];
    assert_eq!(sleep["component"], "sleep");
    assert_eq!(sleep["read_only"], true);
    assert!(sleep["data"]["suspend_tested"].is_null());

    let output = run(&["--json", "desktop", "status"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let snapshot: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(snapshot["schema"], "org.uke.control.desktop.v1");
    assert_eq!(snapshot["service_activation"], false);
    assert!(snapshot["interfaces"].as_array().unwrap().len() >= 10);
    assert_eq!(run(&["resize", "--json", "system"]).status.code(), Some(64));
}

#[test]
fn exposes_display_timing_and_keeps_typec_transition_state_private() {
    let output = run(&["--json", "display", "cvt-rb3", "1920", "1080", "60"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let mode: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(mode["standard"], "CVT-RB3");
    assert_eq!(mode["horizontal"]["active"], 1920);
    assert_eq!(run(&["--json", "display", "cvt-rb3", "7", "1080", "60"]).status.code(), Some(64));

    if unsafe { libc::geteuid() } != 0 {
        let output = run(&["--json", "usb", "transition", "status"]);
        assert!(output.status.success());
        let state: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(state, serde_json::json!({"schema": "org.uke.control.usb.transition.v1",
            "private_state_readable": false, "state": null}));
        for command in [&["usb", "request", "data", "host"][..], &["usb", "transition", "recover"],
            &["display", "profile", "dual-display"]]
        {
            let denied = run(command);
            assert_eq!(denied.status.code(), Some(1));
            assert!(String::from_utf8_lossy(&denied.stderr).contains("This setting requires root"));
        }
    }
}

#[test]
fn previews_charging_without_committing_or_touching_the_provider() {
    let output = run(&["--json", "charge", "plan", "temporary-full", "60"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(plan["kind"], "uke_charge_policy_plan");
    assert_eq!(plan["duration_minutes"], 60);
    assert_eq!(plan["qualification_checked"], false);
    assert_eq!(plan["hardware_write"], false);
    assert_eq!(plan["persisted"], false);
    assert_eq!(plan["armed"], false);
    if unsafe { libc::geteuid() } != 0 {
        let output = run(&["--json", "charge", "limit", "80"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("This setting requires root"));
    }
}

#[test]
fn rejects_invalid_light_requests_before_connecting_to_the_broker() {
    for words in [&["--json", "led", "set", "#xx0044"][..], &["--json", "flashlight", "set", "101"]] {
        let output = run(words);
        assert_eq!(output.status.code(), Some(1));
        let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
        assert!(matches!(error["error"]["message"].as_str(), Some("Invalid HEX color" | "Light value out of range")));
    }
}

#[test]
fn validates_the_legacy_cdc_alias_before_touching_state() {
    let output = run(&["--json", "set", "cdc", "invalid"]);
    assert_eq!(output.status.code(), Some(64));
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["error"]["message"], "CDC setting must be on or off");
}

#[test]
fn writes_a_private_native_diagnostic_and_preserves_an_existing_file() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let directory = std::env::temp_dir().join(format!("ukectl-diagnostic-cli-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let directory = Cleanup(directory);
    let execute = || Command::new(env!("CARGO_BIN_EXE_ukectl-cli"))
        .args(["--json", "diagnostic", "firmware"]).current_dir(&directory.0).output().unwrap();
    let output = execute();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let response: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["output"], "uke-diagnostic-firmware.log");
    let path = directory.0.join("uke-diagnostic-firmware.log");
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let captured = fs::read_to_string(&path).unwrap();
    assert!(captured.contains(r#"Command: "/usr/bin/ukectl" "firmware" "status""#));
    assert!(captured.contains("COLLECTION COMPLETE"));
    assert_eq!(execute().status.code(), Some(1));
    assert_eq!(captured, fs::read_to_string(&path).unwrap());
}

#[test]
fn rejects_invalid_report_submission_before_any_external_command() {
    let output = run(&["--json", "report", "github", "/tmp/nonreport", "owner/repo"]);
    assert_eq!(output.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&output.stderr).contains("GitHub submission prints its issue URL"));
    let output = run(&["report", "github", "/tmp/nonreport", "owner"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("Expected OWNER/REPO"));
    if unsafe { libc::geteuid() } != 0 {
        let output = run(&["--json", "report"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("This setting requires root"));
    }
}

#[test]
fn boot_handoff_checks_the_service_context_before_touching_devices() {
    let invoke = |command| Command::new(env!("CARGO_BIN_EXE_ukectl-cli")).arg(command)
        .env_remove("NOTIFY_SOCKET").env_remove("SERVICE_RESULT").output().unwrap();
    let handoff = invoke("plymouth-handoff");
    assert_eq!(handoff.status.code(), Some(1));
    assert!(handoff.stdout.is_empty() && handoff.stderr.is_empty());
    let recovery = invoke("plymouth-handoff-recover");
    assert!(recovery.status.success());
    assert!(recovery.stdout.is_empty() && recovery.stderr.is_empty());
}

#[test]
fn setup_cdc_requires_the_existing_guard_before_opening_hardware() {
    let invalid = run(&["--json", "setup-cdc", "shell"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("Unknown setup CDC operation"));
    if unsafe { libc::geteuid() } != 0 {
        let output = run(&["--json", "setup-cdc", "console"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains("Setup CDC requires root"));
    }
}

#[test]
fn preserves_microphone_schema_and_refuses_unknown_settings() {
    let status = run(&["microphone", "processing", "status", "--json"]);
    assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
    let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(status["schema_version"], 1);
    assert_eq!(status["selection_scope"], "new_implicit_mono_or_stereo_streams");
    assert_eq!(status["camera_calibrated"], false);
    assert_eq!(run(&["microphone", "select", "uke-amic2"]).status.code(), Some(64));
    assert_eq!(run(&["microphone", "processing", "agc", "automatic"]).status.code(), Some(64));
}

#[test]
fn public_action_plans_match_existing_arguments_without_running_them() {
    let catalog = run(&["--json", "actions"]);
    assert!(catalog.status.success(), "{}", String::from_utf8_lossy(&catalog.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&catalog.stdout).unwrap();
    assert_eq!(metadata["schema"], "org.uke.control.actions.v1");
    assert_eq!(metadata["application_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(metadata["actions"].as_array().unwrap().len(), 141);
    for depth in ["8", "10"] {
        let action = format!("display.plan-rgb{depth}");
        let output = run(&["--json", "actions", "plan", &action]);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(plan["argv"], serde_json::json!(["/usr/bin/uke-control", "--json", "display", "plan", depth]));
        assert_eq!(plan["access"], "user");
        assert_eq!(plan["executed"], false);
        assert_eq!(plan["confirmation_required"], false);
    }
    let plan = run(&["--json", "actions", "plan", "charge.mode", "mode=firmware"]);
    assert!(plan.status.success(), "{}", String::from_utf8_lossy(&plan.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
    assert_eq!(plan["argv"], serde_json::json!(["/usr/bin/uke-control", "charge", "mode", "firmware"]));
    assert_eq!(plan["executed"], false);
    assert_eq!(plan["confirmation_required"], true);
    assert_eq!(run(&["actions", "plan", "charge.mode", "mode=--help", "--json"]).status.code(), Some(64));

    let pair = run(&["--json", "actions", "plan", "charge.thresholds", "start=69", "end=81"]);
    assert!(pair.status.success(), "{}", String::from_utf8_lossy(&pair.stderr));
    let pair: serde_json::Value = serde_json::from_slice(&pair.stdout).unwrap();
    assert_eq!(pair["argv"], serde_json::json!(["/usr/bin/uke-control", "charge", "thresholds", "69", "81"]));
    assert_eq!(pair["executed"], false);
    assert_eq!(pair["confirmation_required"], true);
    assert_eq!(run(&["--json", "actions", "plan", "charge.thresholds", "start=81", "end=69"]).status.code(), Some(64));

    for mode in ["on", "off"] {
        let plan = run(&["--json", "actions", "plan", "charge.night", &format!("mode={mode}")]);
        assert!(plan.status.success());
        let plan: serde_json::Value = serde_json::from_slice(&plan.stdout).unwrap();
        assert_eq!(plan["argv"], serde_json::json!(["/usr/bin/uke-control", "charge", "night", mode]));
        assert_eq!(plan["access"], "root");
        assert_eq!(plan["executed"], false);
        assert_eq!(plan["confirmation_required"], true);
    }
    assert_eq!(run(&["--json", "actions", "plan", "charge.night", "mode=auto"]).status.code(), Some(64));

    for (mode, wake) in [("on", Some("06:45")), ("on", None), ("off", None)] {
        let mode_parameter = format!("mode={mode}");
        let wake_parameter = wake.map(|time| format!("wake={time}"));
        let mut args = vec!["--json", "actions", "plan", "charge.night-schedule", &mode_parameter];
        args.extend(wake_parameter.as_deref());
        let output = run(&args);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let mut expected = vec!["/usr/bin/uke-control", "charge", "night-schedule", mode];
        expected.extend(wake);
        assert_eq!(plan["argv"], serde_json::json!(expected));
        assert_eq!(plan["access"], "root");
        assert_eq!(plan["executed"], false);
        assert_eq!(plan["confirmation_required"], true);
    }
    for wake in ["wake=24:00", "wake=2:15", "wake=03:75", "wake=--now"] {
        assert_eq!(run(&["--json", "actions", "plan", "charge.night-schedule", "mode=on", wake])
            .status.code(), Some(64));
    }

    let output = run(&["--json", "charge", "night-status"]);
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["kind"], "uke_charge_night_schedule");
    assert!(report["available"].is_boolean());
    assert!(report["physical_charge_stopped"].is_null());
    assert!(report.get("wake").is_none());

}

#[test]
fn local_report_comparison_projects_validated_fields_and_reports_missing_providers() {
    use std::fs;
    use std::os::unix::fs::symlink;

    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }
    let temp = Cleanup(std::env::temp_dir().join(format!("ukectl-report-compare-{}", std::process::id())));
    fs::create_dir(&temp.0).unwrap();
    let before = temp.0.join("before");
    let after = temp.0.join("after");
    let write = |path: &std::path::Path, filename, value: serde_json::Value| {
        fs::write(path.join(filename), value.to_string()).unwrap()
    };
    for (path, partial, mesa) in [(&before, false, "25.3.1"), (&after, true, "25.3.2")] {
        fs::create_dir(path).unwrap();
        write(path, "collection-state.json", serde_json::json!({"complete":true,"partial":partial}));
        write(path, "graphics-stack.json", serde_json::json!({
            "source":"org.kde.KWin.supportInformation", "available":true, "mesa_version":mesa,
            "kwin_version":"6.8.3", "driver":"/home/private", "unvalidated":"serial-secret"
        }));
    }
    write(&before, "usb-topology.json", serde_json::json!({
        "schema":"org.uke.control.usb.v1", "usb_devices":[{"name":"private-usb-name","idVendor":"private-vendor"}],
        "usb_network":[{"name":"private-iface","statistics/rx_errors":"1","statistics/tx_errors":"0"}],
        "displays":[{"name":"private-display","status":"connected"}]
    }));
    // A symlink must produce an unavailable observation, even if its target contains valid JSON.
    symlink(before.join("usb-topology.json"), after.join("usb-topology.json")).unwrap();

    let run_compare = |before: &std::path::Path, after: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_ukectl-cli"))
            .args(["--json", "report", "compare"]).arg(before).arg(after).output().unwrap()
    };
    let result = run_compare(&before, &after);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let reply: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(reply["schema"], "org.uke.control.report.compare.v1");
    assert_eq!(reply["after_partial"], true);
    assert_eq!(reply["changes"], serde_json::json!([
        {"field":"mesa_version","before":"25.3.1","after":"25.3.2"}
    ]));
    assert_eq!(reply["unchanged_fields"], serde_json::json!(["kwin_version"]));
    assert!(reply["unavailable_fields"].as_array().unwrap().contains(&serde_json::json!(
        {"field":"usb_network_rx_errors","before":1,"after":null}
    )));
    assert!(!String::from_utf8(result.stdout).unwrap().contains("private"));
    let linked = temp.0.join("directory-link");
    symlink(&after, &linked).unwrap();
    assert_eq!(run_compare(&before, &linked).status.code(), Some(1));

    fs::write(after.join("collection-state.json"), br#"{"complete":true,"complete":true,"partial":false}"#).unwrap();
    assert_eq!(run_compare(&before, &after).status.code(), Some(1));
}
