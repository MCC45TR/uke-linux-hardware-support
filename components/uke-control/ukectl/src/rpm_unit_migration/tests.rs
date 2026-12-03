// SPDX-License-Identifier: MIT

use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("uke-rpm-unit-{}-{seq}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn records<'a>(enabled: &'a str, active: &'a str) -> impl FnMut(&[&str]) -> Result<(bool, String), String> + 'a {
    move |args| match args {
        ["is-enabled", _] => Ok((enabled == "enabled", enabled.to_owned())),
        ["show", "--property=ActiveState", "--value", _] => Ok((true, active.to_owned())),
        _ => panic!("unexpected systemctl arguments: {args:?}"),
    }
}

#[test]
fn reads_each_legacy_snapshot_without_losing_runtime_state() {
    for name in ["ssc", "adaptive", "battery", "charge"] {
        let profile = profile(name).unwrap();
        let mut record = String::from("v1 3600\n");
        for unit in profile.units {
            record.push_str(&format!("{unit} active enabled-runtime\n"));
        }
        let states = parse_record(record.as_bytes(), &profile, 7200).unwrap();
        assert!(states.iter().all(|unit| unit.active && unit.enabled == Enabled::EnabledRuntime));
        assert_eq!(states.iter().map(|unit| unit.unit).collect::<Vec<_>>(), profile.units);
        assert!(parse_record(record.as_bytes(), &profile, 7201).is_none());
        assert!(parse_record(record.as_bytes(), &profile, 3599).is_none());
    }
}

#[test]
fn refuses_stale_foreign_incomplete_duplicate_and_active_masked_records() {
    let charge = profile("charge").unwrap();
    let current = concat!(
        "v1 100000\n", "uke-charge-control.service active enabled\n",
        "uke-charge-automatic.service inactive masked-runtime\n", "uke-charge-protection.service failed disabled\n",
    );
    assert!(parse_record(current.as_bytes(), &charge, 100001).is_some());
    for bad in [
        current.replace("100000", "+100000"),
        current.replace("100000", "18446744073709551616"),
        current.replace("v1", "v2"),
        current.replace("uke-charge-protection.service", "uke-charge-control.service"),
        current.replace("uke-charge-protection.service", "bluetooth.service"),
        current.replace("inactive masked-runtime", "active masked-runtime"),
        current.replace("inactive masked-runtime", "activating enabled"),
        current.replace("disabled", "disabled extra"),
        current.replace("uke-charge-protection.service failed disabled\n", ""),
        format!("{current}{}", " ".repeat(MAX_RECORD)),
    ] {
        assert!(parse_record(bad.as_bytes(), &charge, 100001).is_none(), "accepted {bad:?}");
    }
}

#[test]
fn restores_original_order_and_never_overrides_a_current_mask() {
    let battery = "uke-battery.service";
    let mut actions = Vec::new();
    let mut collect = |arguments: &[&str]| {
        actions.push(arguments.join(" "));
        Ok(())
    };
    let runtime = Saved { unit: battery, enabled: Enabled::EnabledRuntime, active: true };
    restore_unit(&runtime, Enabled::Masked, &mut collect).unwrap();
    restore_unit(&runtime, Enabled::Static, &mut collect).unwrap();
    let masked = Saved { unit: battery, enabled: Enabled::MaskedRuntime, active: false };
    restore_unit(&masked, Enabled::Enabled, &mut collect).unwrap();
    let disabled = Saved { unit: battery, enabled: Enabled::Disabled, active: false };
    restore_unit(&disabled, Enabled::Enabled, &mut collect).unwrap();
    assert_eq!(actions, [
        format!("--no-reload enable --runtime {battery}"), format!("start {battery}"),
        format!("--no-reload mask --runtime {battery}"),
    ]);
}

#[test]
fn separates_first_install_from_an_existing_consolidated_owner() {
    let arguments = |words: &[&str]| words.iter().copied().map(OsString::from).collect::<Vec<_>>();
    let (first, _) = request(&arguments(&["save", "ssc", "1"])).unwrap();
    let (upgrade, _) = request(&arguments(&["save", "ssc", "2"])).unwrap();
    assert!(matches!(first, Operation::Save { old_control: false }));
    assert!(matches!(upgrade, Operation::Save { old_control: true }));
    assert!(request(&arguments(&["save", "ssc", "0"])).is_err());
    assert!(request(&arguments(&["save", "ssc", "+2"])).is_err());
    assert!(request(&arguments(&["restore", "foreign"])).is_err());
}

#[test]
fn exercises_every_profile_and_enablement_on_real_journal_files() {
    let fixture = Fixture::new();
    let metadata = fs::metadata(&fixture.0).unwrap();
    let path = fixture.0.join("state");
    let journal = Journal { path: &path, owner: (metadata.uid(), metadata.gid()) };
    for name in ["ssc", "adaptive", "battery", "charge"] {
        let profile = profile(name).unwrap();
        for setting in ["enabled", "enabled-runtime", "disabled", "static", "indirect", "masked", "masked-runtime"] {
            for active in ["active", "inactive"] {
                if active == "active" && setting.starts_with("masked") {
                    assert!(journal.save(&profile, 300, records(setting, active)).is_err());
                    assert!(!path.exists());
                    continue;
                }
                journal.save(&profile, 300, records(setting, active)).unwrap();
                assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o700);
                let record = path.join("units");
                assert_eq!(fs::metadata(&record).unwrap().mode() & 0o7777, 0o600);
                let original = fs::read(&record).unwrap();
                assert!(journal.save(&profile, 301, records(setting, active)).is_err());
                assert_eq!(fs::read(&record).unwrap(), original);

                let mut calls = Vec::new();
                journal.restore(&profile, 302, records("disabled", "inactive"), |args| {
                    calls.push(args.join(" "));
                    Ok(())
                }).unwrap();
                let mut expected = vec![String::from("daemon-reload")];
                for unit in profile.units {
                    let command = match setting {
                        "enabled" => Some("enable"),
                        "enabled-runtime" => Some("enable --runtime"),
                        "masked" => Some("mask"),
                        "masked-runtime" => Some("mask --runtime"),
                        _ => None,
                    };
                    if let Some(command) = command {
                        expected.push(format!("--no-reload {command} {unit}"));
                    }
                    if active == "active" {
                        expected.push(format!("start {unit}"));
                    }
                }
                assert_eq!(calls, expected, "{name}:{setting}:{active}");
                assert!(!path.exists());
            }
        }
        journal.restore(&profile, 302, records("disabled", "inactive"), |_| {
            panic!("a missing journal must not call systemd")
        }).unwrap();
    }
}

#[test]
fn refuses_untrusted_paths_before_systemd_and_retains_a_failed_restore() {
    let fixture = Fixture::new();
    let metadata = fs::metadata(&fixture.0).unwrap();
    let path = fixture.0.join("state");
    let another = fixture.0.join("another");
    let journal = Journal { path: &path, owner: (metadata.uid(), metadata.gid()) };
    let profile = profile("battery").unwrap();
    let no_call = |_: &[&str]| -> Result<(), String> { panic!("an untrusted journal must not call systemd") };
    symlink(&another, &path).unwrap();
    assert!(journal.save(&profile, 300, records("enabled", "active")).is_err());
    assert!(journal.restore(&profile, 300, records("disabled", "inactive"), no_call).is_err());
    assert!(!another.exists());
    fs::remove_file(&path).unwrap();

    journal.save(&profile, 300, records("enabled", "active")).unwrap();
    let record = path.join("units");
    let expected = fs::read(&record).unwrap();
    assert!(journal.restore(&profile, 3901, records("disabled", "inactive"), no_call).is_err());
    fs::hard_link(&record, &another).unwrap();
    assert!(journal.restore(&profile, 301, records("disabled", "inactive"), no_call).is_err());
    fs::remove_file(&another).unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(journal.restore(&profile, 301, records("disabled", "inactive"), no_call).is_err());
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
    fs::rename(&record, &another).unwrap();
    symlink(&another, &record).unwrap();
    assert!(journal.restore(&profile, 301, records("disabled", "inactive"), no_call).is_err());
    fs::remove_file(&record).unwrap();
    fs::rename(&another, &record).unwrap();

    assert!(journal.restore(&profile, 301, records("disabled", "inactive"), |args| {
        if args[0] == "start" { Err("start failed".into()) } else { Ok(()) }
    }).is_err());
    assert_eq!(fs::read(&record).unwrap(), expected);
    let mut calls = Vec::new();
    journal.restore(&profile, 302, records("masked", "inactive"), |args| {
        calls.push(args.join(" "));
        Ok(())
    }).unwrap();
    assert_eq!(calls, ["daemon-reload"]);
    assert!(!path.exists());
}
