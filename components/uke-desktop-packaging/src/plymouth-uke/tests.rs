// SPDX-License-Identifier: GPL-2.0-or-later
use super::*;
use state::Phase::*;
#[test]
fn models() {
    assert_eq!(brand("POCO Pad X1", "xiaomi,uke"), 1);
    assert_eq!(brand("Xiaomi Pad 7", "xiaomi,uke"), 2);
    assert_eq!(brand("POCO Pad X1", "xiaomi,nabu"), 0);
    assert_eq!(brand("Qualcomm", "xiaomi,uke"), 0)
}
fn make(mode: Mode) -> State {
    State {
        mode,
        ..Default::default()
    }
}
#[test]
fn updates() {
    for m in [Mode::Update, Mode::Firmware, Mode::Upgrade, Mode::Reset] {
        let mut s = make(m);
        s.update(73);
        assert_eq!(s.percent, Some(73));
        assert_eq!(s.span(100), (0, 73));
        s.boot(0.2);
        assert_eq!(s.span(100), (0, 73));
        s.update(100);
        assert!(s.text(true).contains("Waiting"));
        assert_ne!(s.phase, Success);
        s.event("stage");
        s.update(99);
        assert_eq!(s.percent, None);
        assert!(s.moving());
        s.event("write-b");
        assert_eq!(s.phase, Write('B'));
        s.event("verify");
        s.event("partial");
        assert_eq!(s.phase, Partial);
        s.event("install");
        s.update(100);
        assert_eq!(s.phase, Partial);
        assert_eq!(s.percent, None);
    }
    for v in [-1, 101, i32::MIN, i32::MAX] {
        let mut s = make(Mode::Update);
        s.update(v);
        assert!(s.percent.is_none() && s.moving())
    }
}
#[test]
fn strict_modes() {
    for m in [Mode::Boot, Mode::Shutdown, Mode::Reboot, Mode::Update] {
        let mut s = make(m);
        s.event("recovery");
        assert_eq!(s.phase == Recovery, m == Mode::Reboot);
        s.event("cancel");
        assert_eq!(s.phase, Idle);
        s.event("bootloader");
        assert_eq!(s.phase == Bootloader, m == Mode::Reboot);
        s.event("cancel");
        s.event("rollback-a");
        assert_eq!(s.phase == Rollback('A'), m == Mode::Boot);
        s.status("uke-event:recovery; reboot", false);
        assert_ne!(s.phase, Recovery);
    }
}
#[test]
fn masking() {
    let mut s = make(Mode::Boot);
    s.password("Unlock", 8);
    s.status("uke-boot-failure:bad name.service", false);
    assert!(s.failed.is_empty());
    s.status("uke-boot-failure:example@job.service", false);
    assert_eq!(s.failed, "example@job.service");
    assert_eq!(s.text(true), "Unlock  ••••••••");
    assert_eq!(s.text(false), "Use the built-in screen");
    s.password("Unlock", usize::MAX);
    assert_eq!(s.text(true).matches('•').count(), 256);
    assert_eq!(s.span(100), (0, 0));
    assert!(!s.animate())
}
#[test]
fn power() {
    let mut s = make(Mode::Shutdown);
    let first = s.span(200);
    s.step = 16;
    assert!(first.1 > s.span(200).1);
    s.step = 24;
    assert!(!s.animate());
    let mut s = make(Mode::Reboot);
    let first = s.span(200);
    s.step = 16;
    assert!(first.1 < s.span(200).1);
    assert!(s.span(200).0 > first.0);
    s.cfg.apply(["motion=0"].into_iter()).unwrap();
    assert!(!s.animate());
    let a = s.span(100);
    s.step = 33;
    assert_eq!(a, s.span(100));
    let mut s = make(Mode::Boot);
    for n in [f64::NAN, f64::INFINITY, -1.] {
        s.boot(n);
        assert_eq!(s.progress, 0.)
    }
    s.boot(2.);
    assert_eq!(s.progress, 1.);
    s.update(40);
    assert_eq!(s.percent, None);
}
#[test]
fn accessibility() {
    let mut s = make(Mode::Update);
    s.update(54);
    s.cfg
        .apply(["percent=0", "contrast=1", "motion=0", "profile=simple"].into_iter())
        .unwrap();
    assert_eq!(s.text(true), "Installing updates");
    assert_eq!(s.color(), 0xffffff);
    assert_eq!(s.opacity(), 1.);
    s.event("failure");
    assert_eq!(s.text(true), "Update failed");
}
#[test]
fn event_matrix() {
    for m in 0..7 {
        let mut s = make(Mode::from_id(m));
        for name in [
            "setup",
            "fsck",
            "waiting",
            "maintenance",
            "login",
            "pending",
            "install",
            "upgrade",
            "firmware",
            "stage",
            "write-a",
            "write-b",
            "verify",
            "trial-a",
            "trial-b",
            "rollback-a",
            "rollback-b",
            "recovery",
            "bootloader",
            "fastbootd",
            "success",
            "failure",
            "partial",
            "unknown",
        ] {
            s.phase = Idle;
            s.event(name);
            if s.phase != Idle {
                assert!(!s.text(true).is_empty())
            }
            for n in 0..65 {
                s.step = n;
                let (off, len) = s.span(234);
                assert!(off >= 0 && len >= 0 && off + len <= 234);
                assert!((0.0..=1.0).contains(&s.opacity()))
            }
        }
    }
}

#[test]
fn thermal_only_on_shutdown() {
    for m in [Mode::Boot, Mode::Update, Mode::Reboot, Mode::Shutdown] {
        let mut s = make(m);
        s.status("uke-event:thermal", false);
        s.status("uke-event:failure", false);
        assert_eq!(s.text(true).contains("overheating"), m == Mode::Shutdown);
        if m == Mode::Shutdown {
            assert!(!s.fade());
        }
    }
}
#[test]
fn estimate_bound_to_current_stage() {
    let mut s = make(Mode::Update);
    s.origin = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(20));
    for i in 0..5 {
        s.percent = Some(20 + i * 5);
        s.eta.observe((20 + i * 5).into(), i as u64 * 5000);
    }
    assert!(s.text(true).contains("remaining"));
    s.event("firmware");
    assert!(!s.text(true).contains("remaining"));
    s.update(40);
    assert!(s.remaining().is_none());
}

#[test]
fn progress_motion() {
    let mut s = make(Mode::Boot);
    for w in [1, 2, 17, 166, 594, 65535] {
        s.step = 0;
        let start = s.span(w);
        assert_eq!(start.0, 0);
        s.step = 32;
        let end = s.span(w);
        assert_eq!(end.0 + end.1, w);
        assert_eq!(end.1, start.1);
        s.step = 64;
        assert_eq!(s.span(w), start);
    }
    s.boot(0.);
    assert!(!s.moving());
    assert_eq!(s.span(200), (0, 0));
    s.boot(0.2);
    s.boot(0.8);
    let mut last = 40;
    for _ in 0..5 {
        assert!(s.animate());
        s.advance();
        let n = s.span(200).1;
        assert!(n > last && n <= 160);
        last = n;
    }
    assert_eq!(last, 160);
    assert!(!s.animate());
    s.boot(0.1);
    assert_eq!(s.span(200), (0, 20));
    s.boot(1.);
    assert_eq!(s.span(200), (0, 200));
    s.boot(f64::NAN);
    assert!(s.moving());
    s.cfg.apply(["motion=0"].into_iter()).unwrap();
    let still = s.span(200);
    s.advance();
    assert_eq!(s.span(200), still);
    assert!(!s.animate());
    s.boot(0.2);
    s.boot(0.6);
    assert_eq!(s.span(200), (0, 120));
}
