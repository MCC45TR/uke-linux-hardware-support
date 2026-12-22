// SPDX-License-Identifier: MIT

use super::*;
use std::os::unix::fs::MetadataExt;

const UNIT: &str = "app-demo.scope";
const SNAPSHOT: &str = concat!(
    "Id=app-demo.scope\nDescription=Demo\nActiveState=active\nInvocationID=0123456789abcdef0123456789abcdef\n",
    "ControlGroup=/user.slice/user-1000.slice/user@1000.service/app.slice/app-demo.scope\n",
    "CPUWeight=100\nCPUQuotaPerSecUSec=infinity\nMemoryCurrent=16384\nMemoryHigh=infinity\n",
);

#[test]
fn fingerprints_the_same_properties_and_refuses_foreign_scopes() {
    let properties = parse_properties(SNAPSHOT, UNIT, 1000).unwrap();
    assert_eq!(properties.fingerprint(), "aef1e2fc12b79e7c9292db226a397f642f4f2e656eb9c5caa88d45028f869f74");
    let updated = SNAPSHOT.replace("MemoryCurrent=16384", "MemoryCurrent=4096");
    assert_eq!(parse_properties(&updated, UNIT, 1000).unwrap().fingerprint(), properties.fingerprint());
    let updated = SNAPSHOT.replace("CPUWeight=100", "CPUWeight=200");
    assert_ne!(parse_properties(&updated, UNIT, 1000).unwrap().fingerprint(), properties.fingerprint());
    assert!(parse_properties(SNAPSHOT, UNIT, 1001).is_none());
    assert!(parse_properties(&SNAPSHOT.replace("app.slice/", "../"), UNIT, 1000).is_none());
    assert!(parse_properties(&SNAPSHOT.replace("ActiveState=active", "ActiveState=inactive"), UNIT, 1000).is_none());
    assert!(parse_properties(&SNAPSHOT.replace("InvocationID=0123456789abcdef0123456789abcdef", "InvocationID=invalid"), UNIT, 1000).is_none());
    for unit in ["../../system.slice", "sshd.service", "app-../other.service", "app-.scope", "app-\0x.service"] {
        assert!(!allowed(unit));
    }
    assert!(allowed(r"app-org.example\x2dlite@12.service"));
}

#[test]
fn keeps_presets_and_quota_readback_bounded() {
    assert!(preset("unknown").is_none());
    assert_eq!(preset("background").unwrap().weight, "25");
    assert_eq!(preset("limited").unwrap().memory, "1073741824");
    assert!(quota_readback("50%", "50000 100000\n"));
    assert!(!quota_readback("50%", "18446744073709551615 1"));
    assert!(!quota_readback("50%", "0 0"));
    assert!(!quota_readback("50%", "max 100000"));
    assert!(quota_readback("infinity", "max 100000"));
    assert_eq!(cpu_usage("usage_usec 42\nsystem_usec 4\n"), Some(42.0));
    assert_eq!(cpu_usage("usage_usec NaN\nusage_usec -9\n"), None);
}

#[test]
fn only_saves_the_review_hint_in_the_private_configuration_file() {
    let directory = std::env::temp_dir().join(format!("uke-qt-app-preset-{}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let path = directory.join(CONFIG_FILE);
    assert_eq!(read_preset(&path), None);
    save_preset(&path, "priority").unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
    assert_eq!(read_preset(&path).as_deref(), Some("priority"));
    save_preset(&path, "limited").unwrap();
    assert_eq!(read_preset(&path).as_deref(), Some("limited"));
    fs::write(&path, br#"{"preset":"limited","automatic":true}"#).unwrap();
    assert_eq!(read_preset(&path), None);
    fs::remove_dir_all(directory).unwrap();
}
