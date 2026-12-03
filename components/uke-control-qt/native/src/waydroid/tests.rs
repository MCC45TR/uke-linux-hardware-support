// SPDX-License-Identifier: MIT

use super::*;
use std::fs;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::time::{SystemTime, UNIX_EPOCH};

struct FakeSystem {
    snapshot: Snapshot,
    calls: Vec<(Step, bool)>,
    reports: Vec<(&'static str, &'static str)>,
    kernel: bool,
    space: bool,
    complete_download: bool,
    fail_step: Option<Step>,
}

impl Default for FakeSystem {
    fn default() -> Self {
        Self {
            snapshot: Snapshot::default(),
            calls: Vec::new(),
            reports: Vec::new(),
            kernel: true,
            space: true,
            complete_download: true,
            fail_step: None,
        }
    }
}

impl System for FakeSystem {
    fn inspect(&mut self) -> Snapshot {
        self.snapshot.clone()
    }

    fn kernel_ready(&mut self) -> bool {
        self.kernel
    }

    fn enough_space(&mut self) -> bool {
        self.space
    }

    fn report(&mut self, phase: &'static str, error: &'static str) -> Result<(), &'static str> {
        self.reports.push((phase, error));
        Ok(())
    }

    fn run(&mut self, step: Step, variant: &str, repair: bool) -> Result<bool, &'static str> {
        self.calls.push((step, repair));
        if self.fail_step == Some(step) {
            return Ok(false);
        }
        match step {
            Step::Packages => {
                self.snapshot.installed = true;
                self.snapshot.integration = true;
            }
            Step::Initialize => {
                self.snapshot.initialized = true;
                self.snapshot.images_complete = self.complete_download;
                self.snapshot.variant = variant.to_owned();
            }
            Step::Prepare => (),
            Step::Enable => self.snapshot.service_enabled = true,
        }
        Ok(true)
    }
}

#[test]
fn installs_both_editions_and_resumes_only_the_existing_edition() {
    for edition in ["GAPPS", "VANILLA"] {
        let mut fresh = FakeSystem::default();
        assert_eq!(install(&mut fresh, edition), Ok(true));
        assert_eq!(fresh.snapshot.variant, edition);
        assert!(fresh.snapshot.ready());
        assert_eq!(fresh.reports.last(), Some(&("ready", "")));
        assert_eq!(fresh.calls, [
            (Step::Packages, false), (Step::Initialize, false), (Step::Prepare, false), (Step::Enable, false),
        ]);

        fresh.calls.clear();
        assert_eq!(install(&mut fresh, edition), Ok(true));
        let other = if edition == "GAPPS" { "VANILLA" } else { "GAPPS" };
        assert_eq!(install(&mut fresh, other), Ok(false));
        assert!(fresh.calls.is_empty());
        assert_eq!(fresh.reports.last(), Some(&("failed", "variant-conflict")));
        assert_eq!(fresh.snapshot.variant, edition);

        let mut interrupted = FakeSystem::default();
        interrupted.snapshot.initialized = true;
        interrupted.snapshot.variant = edition.to_owned();
        assert_eq!(install(&mut interrupted, edition), Ok(true));
        assert_eq!(interrupted.calls[1], (Step::Initialize, true));
    }
}

#[test]
fn refuses_unknown_custom_unsupported_and_low_storage_inputs_before_mutation() {
    for invalid in ["", "gapps", "../../etc/passwd", "GAPPS; id"] {
        let mut invalid_request = FakeSystem::default();
        assert_eq!(install(&mut invalid_request, invalid), Ok(false));
        assert!(invalid_request.calls.is_empty());
        assert_eq!(invalid_request.reports, [("failed", "invalid-variant")]);
    }

    let mut unknown = FakeSystem::default();
    unknown.snapshot.variant = "OTHER".to_owned();
    let mut custom = FakeSystem::default();
    custom.snapshot.managed = false;
    let no_kernel = FakeSystem { kernel: false, ..Default::default() };
    let no_space = FakeSystem { space: false, ..Default::default() };
    for (mut test, reason) in [
        (unknown, "variant-conflict"), (custom, "custom-installation"),
        (no_kernel, "system-update-required"), (no_space, "insufficient-space"),
    ] {
        assert_eq!(install(&mut test, "GAPPS"), Ok(false));
        assert!(test.calls.is_empty());
        assert_eq!(test.reports, [("failed", reason)]);
    }
}

#[test]
fn stops_after_each_failed_step_and_checks_zero_exit_image_results() {
    for (index, (step, reason)) in [
        (Step::Packages, "packages-failed"), (Step::Initialize, "images-failed"),
        (Step::Prepare, "configuration-failed"), (Step::Enable, "service-failed"),
    ].into_iter().enumerate() {
        let mut system = FakeSystem { fail_step: Some(step), ..Default::default() };
        assert_eq!(install(&mut system, "GAPPS"), Ok(false));
        assert_eq!(system.reports.last(), Some(&("failed", reason)));
        assert_eq!(system.calls.len(), index + 1);
    }
    let mut partial = FakeSystem { complete_download: false, ..Default::default() };
    assert_eq!(install(&mut partial, "GAPPS"), Ok(false));
    assert_eq!(partial.reports.last(), Some(&("failed", "images-incomplete")));
    assert_eq!(partial.calls, [(Step::Packages, false), (Step::Initialize, false)]);
    assert!(!partial.snapshot.service_enabled);
}

#[test]
fn sparse_ext4_images_require_complete_bounded_descriptor_and_block_count() {
    let suffix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let directory = std::env::temp_dir().join(format!("uke-waydroid-{}-{suffix}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let path = directory.join("image");
    let mut image = OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
    image.set_len(16 * 1024 * 1024).unwrap();
    let mut metadata = [0; 1024];
    metadata[0x38..0x3a].copy_from_slice(&0xef53u16.to_le_bytes());
    metadata[4..8].copy_from_slice(&4096u32.to_le_bytes());
    metadata[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    image.seek(SeekFrom::Start(1024)).unwrap();
    image.write_all(&metadata).unwrap();
    assert!(complete_image(&path));
    let link = directory.join("link");
    symlink(&path, &link).unwrap();
    assert!(!complete_image(&link));
    image.set_len(8 * 1024 * 1024).unwrap();
    assert!(!complete_image(&path));
    image.set_len(16 * 1024 * 1024).unwrap();
    metadata[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    metadata[0x60..0x64].copy_from_slice(&0x80u32.to_le_bytes());
    metadata[0x150..0x154].copy_from_slice(&u32::MAX.to_le_bytes());
    image.seek(SeekFrom::Start(1024)).unwrap();
    image.write_all(&metadata).unwrap();
    assert!(!complete_image(&path));
    fs::remove_file(link).unwrap();
    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}
