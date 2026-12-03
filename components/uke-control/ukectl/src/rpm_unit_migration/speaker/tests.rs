// SPDX-License-Identifier: MIT

use super::*;

#[test]
fn reads_legacy_speaker_instances_and_refuses_invalid_records() {
    let record = b"V1 enabled-runtime 10000\nuke-speaker-provision@controlC0.service active enabled\nuke-speaker-provision@controlC12.service failed static\n";
    let (template, units) = parse(record, 13600).unwrap();
    assert_eq!(template, Enabled::EnabledRuntime);
    assert_eq!(units.len(), 2);
    assert!(units[0].active);
    assert_eq!(units[0].enabled, Enabled::Enabled);
    assert!(!units[1].active);
    assert_eq!(units[1].enabled, Enabled::Static);
    assert!(parse(record, 13601).is_none());
    assert!(parse(record, 9999).is_none());
    for invalid in [
        "V1 disabled 010000\n",
        "V1 disabled 10000 extra\n",
        "V1 disabled 10000\nother.service inactive disabled\n",
        "V1 disabled 10000\nuke-speaker-provision@controlC1000.service inactive disabled\n",
        "V1 disabled 10000\nuke-speaker-provision@controlC0.service activating enabled\n",
        "V1 disabled 10000\nuke-speaker-provision@controlC0.service active masked\n",
        "V1 masked-runtime 10000\nuke-speaker-provision@controlC0.service active enabled\n",
        "V1 disabled 10000\nuke-speaker-provision@controlC0.service inactive static\nuke-speaker-provision@controlC0.service failed static\n",
    ] {
        assert!(parse(invalid.as_bytes(), 10000).is_none(), "{invalid:?}");
    }
    let mut record = String::from("V1 disabled 10000\n");
    for card in 0..MAX_UNITS {
        record.push_str(&format!("uke-speaker-provision@controlC{card}.service inactive static\n"));
    }
    assert_eq!(parse(record.as_bytes(), 10000).unwrap().1.len(), MAX_UNITS);
    record.push_str("uke-speaker-provision@controlC90.service inactive static\n");
    assert!(parse(record.as_bytes(), 10000).is_none());
}

#[test]
fn restores_speaker_runtime_enablement_and_keeps_explicit_masks() {
    let unexpected = |_: &[&str]| panic!("unexpected systemctl mutation");
    restore_preference(TEMPLATE, Enabled::EnabledRuntime, || panic!("unexpected query"), |command| {
        assert_eq!(command, ["--no-reload", "enable", "--runtime", TEMPLATE]);
        Ok(())
    }).unwrap();
    restore_preference(TEMPLATE, Enabled::Disabled, || panic!("unexpected query"), unexpected).unwrap();
    restore_preference(TEMPLATE, Enabled::Masked, || Ok(Enabled::Masked), unexpected).unwrap();
    assert!(restore_preference(TEMPLATE, Enabled::Masked, || Ok(Enabled::MaskedRuntime), unexpected).is_err());
    assert!(restore_preference(TEMPLATE, Enabled::MaskedRuntime, || Ok(Enabled::Disabled), unexpected).is_err());
}
