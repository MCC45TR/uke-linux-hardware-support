// SPDX-License-Identifier: MIT
//! Only explicit changes from an authorized local session. Never persist a boot VRR request.
use serde_json::Value;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::process::{Command, ExitCode};

const FLOOR: &str = "/sys/class/misc/uke-keyboard-panel/vrr_floor";
const SCHEDULE: &str = "/var/lib/uke-control/charge-night.json";

fn floor(text: &str) -> Option<(u32, u32)> {
    let (current, max) = text.trim().split_once(' ')?;
    let current = current.parse::<u32>().ok()?;
    let max = max.parse::<u32>().ok()?;
    (max < 144 && (30..=max).contains(&current)).then_some((current, max))
}

fn read_floor() -> Option<(u32, u32)> {
    let mut text = String::new();
    File::open(FLOOR).ok()?.take(32).read_to_string(&mut text).ok()?;
    floor(&text)
}

fn set_floor(hz: u32) -> bool {
    let Some((old, max)) = read_floor() else { return false };
    if !(30..=max).contains(&hz) { return false; }
    let Ok(mut node) = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW).open(FLOOR)
        else { return false };
    // The driver compares the old floor and validates the live timing under KMS locks.
    let request = format!("{old} {hz}\n");
    node.write(request.as_bytes()).ok() == Some(request.len()) && read_floor() == Some((hz, max))
}

fn valid_time(value: &str) -> bool {
    let Some((hour, minute)) = value.split_once(':') else { return false };
    hour.len() == 2 && minute.len() == 2 &&
        hour.bytes().chain(minute.bytes()).all(|b| b.is_ascii_digit()) &&
        hour < "24" && minute < "60"
}

fn saved_wake() -> io::Result<Option<String>> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(SCHEDULE) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != 0 || meta.nlink() != 1 || meta.mode() & 0o7777 != 0o600 || meta.len() > 1024 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let settings: Value = serde_json::from_reader(file.take(1025))
        .map_err(|_| io::ErrorKind::InvalidData)?;
    match &settings["wake"] {
        Value::Null if settings.is_object() => Ok(None),
        Value::String(wake) if wake == "alarm" || valid_time(wake) => Ok(Some(wake.clone())),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn night(value: &str) -> bool {
    let enabled = value != "off";
    let mut command = Command::new("/usr/bin/uke-control");
    command.env_clear().env("PATH", "/usr/sbin:/usr/bin")
        .args(["--json", "charge", "night-schedule", if enabled { "on" } else { "off" }]);
    // Omitting an existing wake time would silently switch the user to learning mode.
    let wake = match value {
        "on" => match saved_wake() { Ok(saved) => saved, Err(_) => return false },
        "learn" | "off" => None,
        target => Some(target.to_owned()),
    };
    if let Some(target) = &wake { command.arg(target); }
    let Ok(output) = command.output() else { return false };
    let Ok(reply) = serde_json::from_slice::<Value>(&output.stdout) else { return false };
    output.status.success() && reply["kind"] == "uke_charge_night_schedule" &&
        (!enabled || reply["wake"] == wake.as_deref().unwrap_or("learn")) &&
        reply["request_converged"] == true && reply["enabled"] == enabled && reply["active"] == enabled
}


fn session_matches(uid: u32, properties: &str) -> bool {
    let owner = format!("User={uid}");
    let has = |value: &str| properties.lines().any(|line| line == value);
    uid != 0 && has(&owner) && has("Seat=seat0") && has("Class=user") && has("Active=yes")
        && has("Remote=no") && has("LockedHint=no") && (has("Type=wayland") || has("Type=x11"))
}

fn loginctl(args: &[&str]) -> Option<String> {
    let output = Command::new("/usr/bin/loginctl").env_clear().args(args).output().ok()?;
    if !output.status.success() { return None; }
    String::from_utf8(output.stdout).ok()
}

fn unlocked_owner() -> Option<()> {
    let uid = std::env::var("PKEXEC_UID").ok()?.parse().ok()?;
    let seat = loginctl(&["show-seat", "seat0", "-p", "ActiveSession", "--value"])?;
    let id = seat.trim();
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) { return None; }
    let properties = loginctl(&["show-session", id, "-p", "User", "-p", "Seat", "-p", "Class",
        "-p", "Active", "-p", "Remote", "-p", "LockedHint", "-p", "Type"])?;
    session_matches(uid, &properties).then_some(())
}

fn number(text: &str, min: u32, max: u32) -> bool {
    text.parse::<u32>().is_ok_and(|n| (min..=max).contains(&n) && n.to_string() == text)
}

// Only one USB preference can change per request. The provider compares
// the previous pair under lock and checks connected devices and USBGuard.
fn allowed(args: &[&str]) -> bool {
    match args {
        ["night" | "cpu" | "serial" | "automatic", "on" | "off"] | ["wet", "0" | "1"] => true,
        ["night", value] => matches!(*value, "alarm" | "learn") || valid_time(value),
        ["warmth", value] => number(value, 0, 200),
        ["strength", step] => number(step, 0, 6),
        ["vrr", hz] => number(hz, 30, 143),
        ["charge", start, end] => number(start, 50, 95) && number(end, 55, 100)
            && start.parse::<u32>().unwrap() < end.parse::<u32>().unwrap(),
        ["usb", "00", "01" | "10"] | ["usb", "01", "00"] | ["usb", "10", "00" | "11"] | ["usb", "11", "10"] => true,
        _ => false,
    }
}

fn run(tool: &str, args: &[&str]) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let _ = Command::new(tool).args(args).env_clear().env("PATH", "/usr/sbin:/usr/bin").exec();
    ExitCode::from(69)
}

fn serial_ready(on: bool) -> bool {
    let Ok(status) = Command::new("/usr/libexec/uke-control-qt/kernel-information")
        .env_clear().arg("quick-status").output() else { return false };
    let Ok(data) = serde_json::from_slice::<Value>(&status.stdout) else { return false };
    if !status.status.success() || data["data"]["serial"][if on { "ready" } else { "owned" }] != true {
        return false;
    }
    if !on { return true; }
    Command::new("/usr/libexec/uke-control-qt/usb-protection").env_clear().arg("status")
        .output().is_ok_and(|out| out.status.success() && matches!(
            out.stdout.split(|b| b.is_ascii_whitespace()).filter(|s| !s.is_empty()).collect::<Vec<_>>().as_slice(),
            [b"00" | b"10", _, b"1"]))
}

fn main() -> ExitCode {
    if unsafe { libc::geteuid() } != 0 { return ExitCode::from(77); }
    let words: Vec<_> = std::env::args_os().skip(1).take(4).collect();
    let Some(args) = words.iter().map(|s| s.to_str()).collect::<Option<Vec<_>>>() else {
        return ExitCode::from(64);
    };
    if !allowed(&args) { return ExitCode::from(64); }
    let Ok(board) = std::fs::read("/sys/firmware/devicetree/base/compatible") else { return ExitCode::from(69) };
    let has = |id: &[u8]| board.split(|b| *b == 0).any(|item| item == id);
    if !has(b"xiaomi,uke") || !has(b"qcom,sm7675") || unlocked_owner().is_none() { return ExitCode::from(77); }
    let success = match args.as_slice() {
        ["vrr", hz] => hz.parse().is_ok_and(set_floor),
        ["night", value] => night(value),
        ["charge", start, end] => return run("/usr/libexec/uke-control-qt/charge-thresholds", &[start, end]),
        ["serial", value] if serial_ready(*value == "on") =>
            return run("/usr/bin/uke-control", &["--json", "cdc", value]),
        ["serial", _] => return ExitCode::from(75),
        ["usb", old, new] => return run("/usr/libexec/uke-control-qt/usb-protection", &["set", old, new]),
        ["cpu", value] => return run("/usr/libexec/uke-control/hardware-policy", &["cpu", value]),
        ["wet", value] => return run("/usr/libexec/uke-control-qt/wet-touch-filter", &[value]),
        ["automatic" | "strength" | "warmth", _] => return run("/usr/libexec/uke-control-qt/display-white-balance", &args),
        _ => return ExitCode::from(64),
    };
    if success { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_the_unlocked_local_graphical_owner() {
        let user = "User=1000\nSeat=seat0\nClass=user\nActive=yes\nRemote=no\nLockedHint=no\nType=wayland\n";
        assert!(session_matches(1000, user));
        assert!(session_matches(1000, &user.replace("wayland", "x11")));
        assert!(!session_matches(1001, user));
        assert!(!session_matches(0, &user.replace("1000", "0")));
        for field in user.lines() {
            assert!(!session_matches(1000, &user.replace(field, "")));
        }
        for (from, to) in [("LockedHint=no","LockedHint=yes"), ("Remote=no","Remote=yes"),
                           ("Type=wayland","Type=tty"), ("Active=yes","Active=no")] {
            assert!(!session_matches(1000, &user.replace(from, to)));
        }
    }

    #[test]
    fn accepts_only_tray_requests() {
        for request in ["night on", "night off", "night alarm", "night learn", "night 00:00", "night 23:59", "cpu on", "serial off", "serial on", "automatic off",
                        "warmth 0", "warmth 100", "warmth 200", "strength 0", "strength 6", "wet 1", "wet 0", "charge 50 55", "charge 95 100",
                        "vrr 30", "vrr 143", "usb 10 11", "usb 00 10", "usb 01 00", "usb 11 10"] {
            assert!(allowed(&request.split(' ').collect::<Vec<_>>()), "{request}");
        }
        for request in ["", "cpu offline", "dsc on", "cpu on extra", "night on 06:00", "night 24:00", "night 23:60", "night +1:12", "night 7:30", "serial boot",
                        "wet 2", "automatic restore", "warmth 201", "warmth -1", "warmth 01", "warmth +2", "warmth 5 6", "strength 7", "strength -1", "strength +1",
                        "charge 60 60", "charge 70 65", "charge 49 80", "charge 90 101", "charge 050 95",
                        "vrr 29", "vrr 144", "vrr 30\n", "usb 00 11", "usb 01 11", "usb 01 10",
                        "usb 00 00", "usb monitor", "charge 70 90 extra", "/usr/bin/uke-control --json"] {
            assert!(!allowed(&request.split(' ').collect::<Vec<_>>()), "{request}");
        }
    }
    #[test]
    fn rejects_inactive_or_unbounded_modes() {
        assert_eq!(floor("30 143\n"), Some((30,143)));
        for status in ["", "0 143", "30 0", "60 59", "30 144", "30 90 120"] {
            assert_eq!(floor(status), None);
        }
    }
}
