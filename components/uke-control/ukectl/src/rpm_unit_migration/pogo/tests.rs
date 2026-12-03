// SPDX-License-Identifier: MIT

use super::*;

#[test]
fn preserves_the_two_line_pogo_journal_and_refuses_foreign_targets() {
    assert_eq!(parse(b"enabled-runtime\nactivating\n"), Some((Enabled::EnabledRuntime, Activity::Running)));
    assert_eq!(parse(b"disabled\ndeactivating\n"), Some((Enabled::Disabled, Activity::Stopping)));
    assert_eq!(parse(b"masked\nfailed\n"), Some((Enabled::Masked, Activity::Inactive)));
    for bad in [b"enabled\nactive".as_slice(), b"enabled\nactive\n\n", b"enabled\nunknown\n", b"transient\nactive\n"] {
        assert!(parse(bad).is_none());
    }
    assert_eq!(Scope::parse("system"), Some(Scope::System));
    assert_eq!(Scope::parse("user-1000"), Some(Scope::User("1000".into())));
    for bad in ["user-", "user-../../1000", "user-+1000", "user-4294967296", "other"] {
        assert_eq!(Scope::parse(bad), None);
    }
}

#[test]
fn addresses_only_the_fixed_system_and_user_units() {
    let render = |args: &[&str]| args.join(" ");
    let user = Scope::User("1000".into());
    assert_eq!(Scope::System.command(&["is-enabled"], true, render), "is-enabled uke-pogo-auth.service");
    assert_eq!(user.command(&["daemon-reload"], false, render), "--user --machine=1000@.host daemon-reload");
    assert_eq!(user.command(&["try-restart"], true, render), "--user --machine=1000@.host try-restart uke-pogo-desktop.service");
}

#[test]
fn restarts_only_previous_running_units_and_respects_both_masks() {
    for (observed, follow_up) in [
        (Activity::Running, Some("try-restart")), (Activity::Inactive, Some("start")), (Activity::Stopping, None),
    ] {
        let mut calls = Vec::new();
        restore_unit(Enabled::EnabledRuntime, Activity::Running, Enabled::Disabled, || Ok(observed), |args| {
            calls.push(args.join(" "));
            Ok(())
        }).unwrap();
        let mut expected = vec!["enable --runtime"];
        expected.extend(follow_up);
        assert_eq!(calls, expected);
    }
    for (saved, current) in [(Enabled::Masked, Enabled::Enabled), (Enabled::Enabled, Enabled::MaskedRuntime)] {
        restore_unit(saved, Activity::Running, current, || panic!("masked state queried"), |_| panic!("masked unit changed")).unwrap();
    }
    restore_unit(Enabled::Disabled, Activity::Inactive, Enabled::Enabled, || panic!("inactive state queried"), |_| {
        panic!("inactive unit changed")
    }).unwrap();
}
