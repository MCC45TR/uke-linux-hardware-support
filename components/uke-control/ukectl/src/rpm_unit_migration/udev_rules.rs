// SPDX-License-Identifier: MIT

use crate::{process, state};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn refresh(manager: &Path, mut call: impl FnMut(&[&str], Duration)) {
    if !manager.is_dir() {
        return;
    }
    call(&["control", "--reload-rules"], Duration::from_secs(30));
    // Reclassify the existing devices without starting any provider service.
    for scope in [
        &["--subsystem-match=misc", "--sysname-match=fm-ntag"][..],
        &["--subsystem-match=lirc"][..],
        &["--subsystem-match=iio", "--attr-match=name=uke-ssc-proximity"][..],
    ] {
        let mut arguments = vec!["trigger", "--action=change"];
        arguments.extend_from_slice(scope);
        call(&arguments, Duration::from_secs(6));
    }
}

pub(super) fn run() -> Result<(), String> {
    state::require_root()?;
    refresh(Path::new("/run/udev"), |arguments, timeout| {
        let _ = process::capture(Command::new("/usr/bin/udevadm").args(arguments), timeout, 4096);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloads_only_tag_remote_and_native_proximity_rules_when_udev_is_available() {
        let manager = std::env::temp_dir().join(format!("uke-udev-rules-{}", std::process::id()));
        let mut calls = Vec::new();
        refresh(&manager, |_, _| panic!("no udev manager"));
        std::fs::create_dir(&manager).unwrap();
        refresh(&manager, |args, timeout| calls.push((args.join(" "), timeout.as_secs())));
        std::fs::remove_dir(&manager).unwrap();
        assert_eq!(calls, [
            (String::from("control --reload-rules"), 30),
            (String::from("trigger --action=change --subsystem-match=misc --sysname-match=fm-ntag"), 6),
            (String::from("trigger --action=change --subsystem-match=lirc"), 6),
            (String::from("trigger --action=change --subsystem-match=iio --attr-match=name=uke-ssc-proximity"), 6),
        ]);
    }
}
