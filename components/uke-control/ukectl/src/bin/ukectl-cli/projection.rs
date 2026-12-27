// SPDX-License-Identifier: MIT
mod visible;
use std::{ffi::OsString, os::unix::{fs::MetadataExt, process::CommandExt}, process::Command};
const HELPER: &str = "/usr/libexec/uke-control-qt/miracast-session";
const USAGE: &str = "ukectl projection status [--json] | sources | visible | receive ID | android-auto";

fn executable(path: &str) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.mode() & 0o6022 == 0 && meta.mode() & 1 != 0)
}

fn allowed(words: &[OsString]) -> bool {
    match words {
        [one] => one == "sources" || one == "visible" || one == "android-auto",
        [action, id] if action == "receive" => id.to_str().is_some_and(|value| {
            !value.is_empty() && value.len() <= 10 && value.bytes().all(|v| v.is_ascii_digit())
                && value.parse::<u32>().is_ok_and(|v| v > 0 && v.to_string() == value)
        }),
        _ => false,
    }
}

pub(super) fn run(words: &[OsString]) -> Result<u8, (String, bool, u8)> {
    if matches!(words, [one] if one == "--publish-sink" || one == "--withdraw-sink") {
        return visible::service(words[0] == "--publish-sink");
    }
    if matches!(words, [one] if one == "--help" || one == "-h") {
        println!("{USAGE}");
        return Ok(0);
    }
    let json = words.iter().any(|item| item == "--json");
    if matches!(words, [action] if action == "status") ||
        matches!(words, [action, option] if action == "status" && option == "--json") {
        let helper = executable(HELPER);
        let auto = executable("/usr/bin/autoapp");
        if json {
            println!("{}", serde_json::json!({"session_helper_installed": helper,
                "openauto_installed": auto, "role":"receiver", "width":1920, "height":1080, "fps":60}));
        } else {
            println!("Wireless display helper installed = {helper}\nOpenAuto installed = {auto}\nMiracast receiver mode = 1920 × 1080 at 60 fps");
        }
        return Ok(0);
    }
    if !allowed(words) { return Err((USAGE.into(), json, 64)); }
    if unsafe { libc::geteuid() } == 0 || std::env::var_os("WAYLAND_DISPLAY").is_none_or(|w| w.is_empty()) {
        return Err(("Run projection in your Wayland desktop session".into(), false, 1));
    }
    if !executable(HELPER) {
        return Err(("The Uke Control Qt wireless display helper is missing".into(), false, 1));
    }
    if matches!(words, [one] if one == "visible") {
        visible::show()?;
        let error = Command::new(HELPER).arg("sources").exec();
        return Err((error.to_string(), false, 1));
    }
    let error = Command::new(HELPER).args(words).exec();
    Err((error.to_string(), false, 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permits_only_selected_local_actions() {
        for line in ["sources", "visible", "receive 44", "android-auto"] {
            assert!(allowed(&line.split_whitespace().map(OsString::from).collect::<Vec<_>>()));
        }
        for line in ["", "visible always", "receive", "receive 0", "receive 01", "receive 1 2", "receive 9999999999",
            "file /etc/passwd", "receive 192.168.49.1", "sources --start", "android-auto --verbose"] {
            assert!(!allowed(&line.split_whitespace().map(OsString::from).collect::<Vec<_>>()));
        }
    }
}
