// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, ExitCode};

const SUPPLICANT: &str = "fi.w1.wpa_supplicant1";
const WPS: &str = "fi.w1.wpa_supplicant1.Interface.WPS";
const ROOT: &str = "/fi/w1/wpa_supplicant1";
const PREFIX: &str = "/fi/w1/wpa_supplicant1/Interfaces/";
const DEFAULT_NAME: &str = "[PC] POCO Pad X1";

fn admitted(sys: &Path, interface: &str, action: &str) -> bool {
    if action != "up" || interface.is_empty() || matches!(interface, "." | "..")
        || !interface.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        || !sys.join("class/net").join(interface).join("phy80211").is_dir()
    {
        return false;
    }
    let Ok(board) = File::open(sys.join("firmware/devicetree/base/compatible")) else { return false };
    let mut bytes = Vec::new();
    board.take(4097).read_to_end(&mut bytes).is_ok() && bytes.len() <= 4096
        && bytes.split(|&value| value == 0).any(|value| value == b"xiaomi,uke")
}

fn object(response: &str) -> Option<&str> {
    let path = response.strip_prefix("o \"")?.strip_suffix('"')?;
    let number = path.strip_prefix(PREFIX)?;
    (!number.is_empty() && number.bytes().all(|value| value.is_ascii_digit())).then_some(path)
}

fn configure(interface: &str, mut bus: impl FnMut(&[&str], bool) -> Option<String>) -> bool {
    let Some(reply) = bus(&["--auto-start=no", "--", "call", SUPPLICANT, ROOT, SUPPLICANT, "GetInterface", "s", interface], false) else { return true };
    let Some(path) = object(&reply) else { return true };
    let Some(name) = bus(&["--", "get-property", SUPPLICANT, path, WPS, "DeviceName"], false) else { return true };
    if !matches!(name.as_str(), "s \"\"" | "s \"0\"") {
        return true;
    }
    bus(&["--", "set-property", SUPPLICANT, path, WPS, "DeviceName", "s", DEFAULT_NAME], true).is_some()
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let (Some(interface), Some(action)) = (args.next(), args.next()) else { return ExitCode::SUCCESS };
    let (Some(interface), Some(action)) = (interface.to_str(), action.to_str()) else { return ExitCode::SUCCESS };
    if !admitted(Path::new("/sys"), interface, action) { return ExitCode::SUCCESS; }
    let success = configure(interface, |args, report_failure| {
        let result = Command::new("/usr/bin/busctl")
            .args(["--timeout=2s", "--allow-interactive-authorization=no"]).args(args).output().ok()?;
        if !result.status.success() {
            if report_failure { let _ = io::stderr().write_all(&result.stderr); }
            return None;
        }
        let text = String::from_utf8(result.stdout).ok()?;
        Some(text.trim_end_matches('\n').to_owned())
    });
    if success { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_sets_a_missing_name_on_the_admitted_supplicant_interface() {
        let reply = "o \"/fi/w1/wpa_supplicant1/Interfaces/12\"";
        for bad in ["o \"/fi/w1/wpa_supplicant1/Interfaces/\"", "o \"/other/Interfaces/12\"", "o \"/fi/w1/wpa_supplicant1/Interfaces/../12\""] {
            assert!(object(bad).is_none());
        }
        for (name, should_write) in [("s \"\"", true), ("s \"0\"", true), ("s \"Custom name\"", false)] {
            let mut calls = Vec::new();
            assert!(configure("wlan0", |args, reporting| {
                calls.push(args.iter().copied().map(str::to_owned).collect::<Vec<_>>());
                match calls.len() {
                    1 => { assert!(!reporting); Some(reply.into()) },
                    2 => { assert!(!reporting); Some(name.into()) },
                    _ => { assert!(reporting); Some(String::new()) },
                }
            }));
            assert_eq!(calls.len(), if should_write { 3 } else { 2 });
            if should_write { assert_eq!(calls[2].last().map(String::as_str), Some(DEFAULT_NAME)); }
        }
    }

    #[test]
    fn admits_only_wifi_up_on_the_exact_supported_board() {
        let root = std::env::temp_dir().join(format!("uke-miracast-dispatcher-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let network = root.join("class/net/wlan0/phy80211");
        fs::create_dir_all(network).unwrap();
        let board = root.join("firmware/devicetree/base/compatible");
        fs::create_dir_all(board.parent().unwrap()).unwrap();
        fs::write(&board, b"xiaomi,uke-other\0qcom,sm7675\0").unwrap();
        assert!(!admitted(&root, "wlan0", "up"));
        fs::write(&board, b"xiaomi,uke\0qcom,sm7675\0").unwrap();
        assert!(admitted(&root, "wlan0", "up"));
        assert!(!admitted(&root, "wlan0", "down"));
        assert!(!admitted(&root, "../wlan0", "up"));
        assert!(!admitted(&root, "eth0", "up"));
        fs::remove_dir_all(root).unwrap();
    }
}
