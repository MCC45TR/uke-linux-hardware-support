// SPDX-License-Identifier: MIT

use super::*;

#[test]
fn reads_signed_battery_measurements_and_refuses_unavailable_adsp_data() {
    let sys = std::env::temp_dir().join(format!("uke-qt-charge-observation-{}", std::process::id()));
    let put = |file, bytes| {
        let file = sys.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    };
    fs::create_dir(&sys).unwrap();
    assert_eq!(snapshot(&sys, true)["retry"], true);
    put("class/power_supply/qcom-battmgr-usb/online", "1\n");
    put("class/power_supply/qcom-battmgr-usb/device/uke_battmgr_state", "1 6 1 5 1 0 0 0 0 0 0 5000\n");
    put("class/power_supply/qcom-battmgr-usb/usb_type", "SDP [PD_PPS]\n");
    put("class/power_supply/qcom-battmgr-usb/voltage_now", "9000000\n");
    put("class/power_supply/qcom-battmgr-usb/current_now", "2000000\n");
    put("class/power_supply/qcom-battmgr-bat/status", "Charging\n");
    put("class/power_supply/qcom-battmgr-bat/current_now", "-125000\n");
    put("class/power_supply/qcom-battmgr-bat/power_now", "999999999\n");
    let report = snapshot(&sys, false);
    assert_eq!(report["state"], "charging");
    assert_eq!(report["wired"], true);
    assert_eq!(report["wired_source"], "5000:1:5");
    put("class/power_supply/qcom-battmgr-usb/device/uke_battmgr_state",
        "1 8 1 6 1 0 0 0 0 0 0 9007199254740993\n");
    assert_eq!(snapshot(&sys, false)["wired_source"], "9007199254740993:1:6");
    put("class/power_supply/qcom-battmgr-usb/online", "0\n");
    let detached = snapshot(&sys, true);
    assert_eq!(detached["wired"], false);
    assert!(detached["wired_source"].is_null());
    assert_eq!(detached["rows"], json!([]));
    put("class/power_supply/qcom-battmgr-usb/online", "1\n");
    assert_eq!(report["rows"][0]["value"], 18.0);
    assert!(report["rows"].as_array().unwrap().iter().any(|row| row["id"] == "technology" && row["value"] == "PD_PPS"));
    assert!(report["rows"].as_array().unwrap().iter().any(|row| row["id"] == "battery_current" && row["value"] == -0.125));
    assert!(!report["rows"].as_array().unwrap().iter().any(|row| row["id"] == "battery_power"));
    put("class/power_supply/qcom-battmgr-bat/voltage_now", "4000000\n");
    let power = || snapshot(&sys, true)["rows"].as_array().unwrap().iter()
        .find(|row| row["id"] == "battery_power").unwrap()["value"].as_f64().unwrap();
    assert_eq!(power(), -0.5);
    put("class/power_supply/qcom-battmgr-bat/power_now", "7250000\n");
    assert_eq!(power(), 7.25);
    put("class/remoteproc/remoteproc0/name", "ADSP\n");
    put("class/remoteproc/remoteproc0/state", "crashed\n");
    let report = snapshot(&sys, true);
    assert_eq!(report["state"], "adsp_crashed");
    assert_eq!(report["rows"], json!([]));
    fs::remove_dir_all(sys).unwrap();
}

#[test]
fn discards_adapter_readings_when_an_online_source_changes_during_the_sample() {
    use std::ffi::CString;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::os::unix::ffi::OsStrExt;

    let sys = std::env::temp_dir().join(format!("uke-qt-charge-reattach-{}", std::process::id()));
    let usb = sys.join("class/power_supply/qcom-battmgr-usb");
    let epoch = usb.join("device/uke_battmgr_state");
    fs::create_dir_all(usb.join("device")).unwrap();
    fs::write(usb.join("online"), "1\n").unwrap();
    fs::write(usb.join("voltage_now"), "9000000\n").unwrap();
    assert_eq!(snapshot(&sys, true)["state"], "source_unavailable");
    fs::write(&epoch, "1 6 1 5 1 1 0 0 0 0 0 5000\n").unwrap();
    assert_eq!(snapshot(&sys, true)["rows"], json!([]));
    fs::write(&epoch, "1 6 1 5 1 0 0 0 0 0 0 5000\n").unwrap();
    let adc = usb.join("current_now");
    let path = CString::new(adc.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    let report = std::thread::scope(|scope| {
        let reader = scope.spawn(|| snapshot(&sys, true));
        // The reader opens this file only after it has sampled voltage and the first epoch.
        let mut writer = OpenOptions::new().write(true).open(&adc).unwrap();
        fs::write(&epoch, "1 7 1 6 1 0 0 0 0 0 0 5000\n").unwrap();
        writer.write_all(b"2000000\n").unwrap();
        drop(writer);
        reader.join().unwrap()
    });
    assert_eq!(report["state"], "source_changed_during_sample");
    assert!(report["wired_source"].is_null());
    assert_eq!(report["connected"], true);
    assert_eq!(report["rows"], json!([]));
    assert_eq!(fs::read_to_string(usb.join("online")).unwrap(), "1\n");
    fs::remove_dir_all(sys).unwrap();
}

#[test]
fn accepts_only_exact_threshold_readback_and_kernel_event_properties() {
    let mut reply = json!({"schema_version":1.0,"kind":"uke_charge_control","operation":"threshold_apply",
        "applied":true,"configuration_readback_verified":true,"reported_feature_enabled":true,"start_percent":71,"end_percent":81});
    assert!(verified(&reply, 71, 81));
    assert!(!verified(&reply, 71, 80));
    reply["reported_feature_enabled"] = json!(1);
    assert!(!verified(&reply, 71, 81));
    for (event, good) in [
        (&b"change@path\0SUBSYSTEM=power_supply\0POWER_SUPPLY_NAME=qcom\0"[..], true),
        (&b"change@path\0SUBSYSTEM=remoteproc\0"[..], true),
        (&b"change@path\0SUBSYSTEM=power_supply_extra\0"[..], false),
        (&b"change@path\0DESCRIPTION=SUBSYSTEM=remoteproc\0"[..], false),
    ] {
        assert_eq!(relevant_event(event), good);
    }
}
