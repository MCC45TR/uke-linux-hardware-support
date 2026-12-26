// SPDX-License-Identifier: MIT
//! Explicit privileged desktop requests only. Splash observers never call this module.
use std::{os::unix::process::CommandExt, path::Path, process::Command};

fn route(
    target: &str,
    root: bool,
    uke: bool,
    bootloader: bool,
) -> Result<(&'static str, &'static [&'static str]), &'static str> {
    if !root || !uke {
        return Err("An authorized request on a verified Uke device is required.");
    }
    match target {
        // Only Recovery owns firmware guards, running slot and pairing checks.
        "recovery" => Ok(("/usr/bin/uke-recoveryctl", &["reboot", "recovery"])),
        "bootloader" if bootloader => Ok((
            "/usr/bin/systemctl",
            &[
                "--check-inhibitors=yes",
                "--no-block",
                "--reboot-argument=bootloader",
                "reboot",
            ],
        )),
        _ => Err("Unsupported reboot target or unavailable bootloader mode."),
    }
}

pub fn request(target: &str) -> u8 {
    match route(
        target,
        unsafe { libc::geteuid() } == 0,
        crate::kernel_update::device::board(Path::new("/")),
        target == "bootloader" && crate::layout::fastboot(),
    ) {
        Ok((app, args)) => {
            let error = Command::new(app).args(args).exec();
            eprintln!("Cannot start the verified reboot helper: {error}");
        }
        Err(error) => eprintln!("{error}"),
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_authorization_and_preserves_device_and_provider_checks() {
        assert!(route("recovery", false, true, true).is_err());
        assert!(route("recovery", true, false, true).is_err());
        assert_eq!(
            route("recovery", true, true, false).unwrap(),
            ("/usr/bin/uke-recoveryctl", &["reboot", "recovery"][..])
        );
        assert!(route("bootloader", true, true, false).is_err());
        assert!(route("bootloader", true, true, true)
            .unwrap()
            .1
            .contains(&"--check-inhibitors=yes"));
        for target in ["", "fastbootd", "--force", "recovery --force"] {
            assert!(route(target, true, true, true).is_err());
        }
    }
}
