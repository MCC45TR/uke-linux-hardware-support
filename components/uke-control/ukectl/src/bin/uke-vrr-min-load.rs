// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};

const MODPROBE: &str = "/usr/sbin/modprobe";
const MODINFO: &str = "/usr/sbin/modinfo";
const HARDWARE_POLICY: &str = "/usr/libexec/uke-control/hardware-policy";

fn sharing_value(raw: &[u8]) -> Option<bool> {
    let value = raw.split(|&byte| byte == b'\n');
    let mut lines = value.rev().skip_while(|line| line.is_empty());
    match (lines.next(), lines.next()) {
        (Some(b"0"), None) => Some(false),
        (Some(b"1"), None) => Some(true),
        _ => None,
    }
}

fn policy_arguments(floor: Option<u32>, sharing: Option<bool>, parameters: &[u8]) -> Vec<OsString> {
    let mut minimum_supported = false;
    let mut floor_api = false;
    let mut sharing_supported = false;
    for param in parameters.split(|byte| byte.is_ascii_whitespace()) {
        match param {
            b"o82_vrr_test_min_hz:uint" => minimum_supported = true,
            b"o82_vrr_floor_api:uint" => floor_api = true,
            b"uke_dsi_dsc_sharing:bool" => sharing_supported = true,
            _ => (),
        }
    }
    let mut options = Vec::new();
    if let Some(hz) = floor.filter(|_| minimum_supported && floor_api) {
        options.push(OsString::from(format!("o82_vrr_test_min_hz={hz}")));
    }
    if let Some(enabled) = sharing.filter(|_| sharing_supported) {
        options.push(OsString::from(format!("uke_dsi_dsc_sharing={}", u8::from(enabled))));
    }
    options
}

fn main() -> ExitCode {
    let floor = ukectl::vrr::configured_minimum().ok().flatten();
    let sharing = Command::new(HARDWARE_POLICY).arg("dsc-loader").output().ok()
        .filter(|output| output.status.success()).and_then(|output| sharing_value(&output.stdout));
    let mut modprobe = Command::new(MODPROBE);
    modprobe.args(["--ignore-install", "msm"]).args(std::env::args_os().skip(1));
    if floor.is_some() || sharing.is_some() {
        let info = Command::new(MODINFO).args(["-F", "parmtype", "msm"])
            .stderr(Stdio::null()).output().ok().filter(|output| output.status.success());
        if let Some(info) = info {
            modprobe.args(policy_arguments(floor, sharing, &info.stdout));
        }
    }
    let error = modprobe.exec();
    eprintln!("Cannot load the MSM display module: {error}");
    ExitCode::from(if error.kind() == std::io::ErrorKind::NotFound { 127 } else { 126 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_only_supported_parameters_and_keeps_the_compatibility_gate() {
        let both = b"o82_vrr_test_min_hz:uint\t\no82_vrr_floor_api:uint\nuke_dsi_dsc_sharing:bool\n";
        assert_eq!(policy_arguments(Some(143), Some(false), both),
            ["o82_vrr_test_min_hz=143", "uke_dsi_dsc_sharing=0"].map(OsString::from));
        assert_eq!(policy_arguments(None, Some(true), both), [OsString::from("uke_dsi_dsc_sharing=1")]);
        assert_eq!(policy_arguments(Some(30), None, both), [OsString::from("o82_vrr_test_min_hz=30")]);
        assert!(policy_arguments(Some(60), Some(false), b"o82_vrr_test_min_hz:uint").is_empty());
        assert!(policy_arguments(Some(60), Some(false), b"o82_vrr_floor_api:uint\nuke_dsi_dsc_sharing:int").is_empty());
        assert!(policy_arguments(None, None, both).is_empty());
    }

    #[test]
    fn admits_only_one_binary_policy_value() {
        assert_eq!(sharing_value(b"0\n\n"), Some(false));
        assert_eq!(sharing_value(b"1"), Some(true));
        for invalid in [b"".as_slice(), b"2", b" 1", b"1\r\n", b"0\n1", b"\n1"] {
            assert_eq!(sharing_value(invalid), None);
        }
    }
}
