// SPDX-License-Identifier: MIT

use super::*;

#[test]
fn reads_exact_legacy_motion_records_within_the_recovery_window() {
    let active = b"1 10000\nenabled-runtime\nactive\n";
    assert_eq!(parse(active, 13600), Some((Enabled::EnabledRuntime, true)));
    assert_eq!(parse(b"1 10000\nmasked\nactive\n", 10000), Some((Enabled::Masked, true)));
    assert_eq!(parse(b"1 10000\nstatic\nfailed\n", 10000), Some((Enabled::Static, false)));
    assert_eq!(parse(active, 13601), None);
    assert_eq!(parse(active, 9999), None);
    for invalid in [
        "V1 10000\nenabled\nactive\n",
        "1 10000 extra\nenabled\nactive\n",
        "1 +10000\nenabled\nactive\n",
        "1 10000\ntransient\nactive\n",
        "1 10000\nenabled\nactivating\n",
        "1 10000\nenabled\nactive",
        "1 10000\nenabled\nactive\n\n",
        "1 10000\nenabled\nactive\nforeign",
    ] {
        assert_eq!(parse(invalid.as_bytes(), 10000), None, "{invalid:?}");
    }
}

#[test]
fn motion_restarts_only_an_originally_running_unmasked_stopped_service() {
    assert!(start_required(Enabled::Disabled, true, Enabled::Disabled, || Ok(false)).unwrap());
    assert!(!start_required(Enabled::Enabled, true, Enabled::Enabled, || Ok(true)).unwrap());
    assert!(start_required(Enabled::Static, true, Enabled::Static, || Err("unknown".into())).is_err());
    for (saved, active, current) in [
        (Enabled::Enabled, false, Enabled::Enabled),
        (Enabled::MaskedRuntime, true, Enabled::Enabled),
        (Enabled::Enabled, true, Enabled::Masked),
    ] {
        assert!(!start_required(saved, active, current, || panic!("unexpected query")).unwrap());
    }
}
