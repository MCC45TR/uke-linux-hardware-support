// SPDX-License-Identifier: MIT
use super::*;
#[test]
fn firmware_and_shell_must_be_a_complete_pair() {
    assert!(admit(MAIN, DTB, SHELL, SIZE).is_ok());
    for (main, dtb, shell, len) in [
        ("unknown", DTB, SHELL, SIZE),
        (MAIN, "other", SHELL, SIZE),
        (MAIN, DTB, "other", SIZE),
        (MAIN, DTB, SHELL, SIZE - 1),
        (MAIN, DTB, SHELL, SIZE + 1),
    ] {
        assert!(admit(main, dtb, shell, len).is_err());
    }
}
#[test]
fn only_offline_can_be_started() {
    assert!(needs_start("offline").unwrap());
    assert!(!needs_start("running").unwrap());
    for state in [
        "crashed",
        "stopped",
        "detached",
        "suspended",
        "",
        "offline running",
    ] {
        assert!(needs_start(state).is_err());
    }
}
#[test]
fn refuse_unapproved_boot_or_a_queued_slot_change() {
    let mut status = serde_json::json!({
        "current_slot":"a", "gpt_selected_slot":"a", "next_boot_slot":"a",
        "kernel_approval":{"phase":"stable","accepted_kernel_verified":true,
            "running_kernel_approved":true, "accepted_slot":"a"}
    });
    assert!(stable(&status));
    status["next_boot_slot"] = "b".into();
    assert!(!stable(&status));
    status["next_boot_slot"] = "a".into();
    status["kernel_approval"]["running_kernel_approved"] = false.into();
    assert!(!stable(&status));
    assert!(!stable(&serde_json::json!({})));
}

#[test]
fn require_one_version_component_before_manifest_verification() {
    assert!(versioned("7.3.9-59-unstable"));
    assert!(versioned("7.3.9-59"));
    for s in [
        "../7.3.9-59",
        "7.3.9-0",
        "7.3.9-59-local",
        "7.3.9-059",
        "7.3-9",
    ] {
        assert!(!versioned(s));
    }
}
