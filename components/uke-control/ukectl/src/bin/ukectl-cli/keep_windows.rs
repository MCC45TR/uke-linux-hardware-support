// SPDX-License-Identifier: MIT
// Use KConfig so the KWin Scripts page and this command share one user setting.
use std::ffi::OsString;
use std::process::Command;
use std::time::Duration;

const USAGE: &str = "ukectl display keep-windows-inside [status|on|off] [--json]";
const CONFIG: [&str; 6] = [
    "--file",
    "kwinrc",
    "--group",
    "Plugins",
    "--key",
    "keep-windows-insideEnabled",
];

fn read() -> Result<bool, String> {
    let out = Command::new("/usr/bin/kreadconfig6")
        .args(CONFIG)
        .args(["--default", "false"])
        .output()
        .map_err(|e| format!("Cannot read the KDE setting: {e}"))?;
    if !out.status.success() {
        return Err("KConfig failed to read kwinrc".into());
    }
    match String::from_utf8_lossy(&out.stdout)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err("Invalid keep-windows-insideEnabled value in kwinrc".into()),
    }
}

fn loaded() -> Option<bool> {
    let out = Command::new("/usr/bin/busctl")
        .args([
            "--user",
            "--timeout=2s",
            "--auto-start=no",
            "call",
            "org.kde.KWin",
            "/Scripting",
            "org.kde.kwin.Scripting",
            "isScriptLoaded",
            "s",
            "keep-windows-inside",
        ])
        .output()
        .ok()?;
    match out.stdout.as_slice() {
        b"b true\n" if out.status.success() => Some(true),
        b"b false\n" if out.status.success() => Some(false),
        _ => None,
    }
}

fn set(value: bool) -> Result<(), String> {
    let status = Command::new("/usr/bin/kwriteconfig6")
        .args(CONFIG)
        .args(["--type", "bool", if value { "true" } else { "false" }])
        .status()
        .map_err(|e| format!("Cannot write the KDE setting: {e}"))?;
    if !status.success() || read()? != value {
        return Err("KDE did not save the requested setting".into());
    }
    if loaded().is_none() {
        return Ok(());
    }
    let status = Command::new("/usr/bin/busctl")
        .args([
            "--user",
            "--timeout=2s",
            "--auto-start=no",
            "--expect-reply=no",
            "call",
            "org.kde.KWin",
            "/KWin",
            "org.kde.KWin",
            "reconfigure",
        ])
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        for _ in 0..25 {
            if loaded() == Some(value) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }
    Err("Preference saved but KWin did not confirm the change. Check KWin Scripts.".into())
}

fn parse(args: &[OsString]) -> Result<(Option<bool>, bool), String> {
    let (args, json) = match args.split_last() {
        Some((flag, rest)) if flag == "--json" => (rest, true),
        _ => (args, false),
    };
    let change = match args {
        [] => None,
        [arg] if arg == "status" => None,
        [arg] if arg == "on" || arg == "enable" => Some(true),
        [arg] if arg == "off" || arg == "disable" => Some(false),
        _ => return Err(USAGE.into()),
    };
    Ok((change, json))
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    if matches!(args, [arg] if arg == "--help" || arg == "-h") {
        println!("{USAGE}\nFits normal windows after rotation. Per-user, off by default.");
        return Ok(0);
    }
    let (change, json) = parse(args)?;
    if unsafe { libc::geteuid() } == 0 {
        return Err("Run as the Plasma user without sudo".into());
    }
    if let Some(value) = change {
        set(value)?;
    }
    let enabled = read()?;
    let live = loaded();
    if json {
        println!("{}", serde_json::json!({"enabled":enabled, "loaded":live}));
    } else {
        let state = if enabled { "on" } else { "off" };
        let session = match live {
            Some(true) => "loaded",
            Some(false) => "unloaded",
            None => "KWin unavailable, preference applies at next login",
        };
        println!("Keep windows inside the screen: {state} ({session})");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preference_reads_never_write() {
        assert_eq!(parse(&[]).unwrap(), (None, false));
        assert_eq!(
            parse(&["status".into(), "--json".into()]).unwrap(),
            (None, true)
        );
        assert_eq!(parse(&["on".into()]).unwrap(), (Some(true), false));
        assert_eq!(parse(&["off".into()]).unwrap(), (Some(false), false));
        assert!(parse(&["on".into(), "off".into()]).is_err());
        assert!(parse(&["unknown".into()]).is_err());
    }
}
