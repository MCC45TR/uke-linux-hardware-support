// SPDX-License-Identifier: MIT
use super::{screen, token, Mode};
use crate::{boot, media_signals::Signals, state};
use serde_json::Value;
use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::os::fd::AsRawFd;

const HELP: &str = "Usage: ukectl display external list | DP-N WIDTHxHEIGHT@HZ\nChoose an advertised mode and press Enter within 15 seconds to keep it.";
const TARGETS: &[(u32, u32, u32)] = &[
    (1920, 1080, 240),
    (2560, 1440, 120),
    (2560, 1440, 144),
    (2560, 1440, 165),
    (2560, 1440, 200),
    (2560, 1440, 240),
    (3440, 1440, 120),
    (3440, 1440, 144),
    (3840, 2160, 75),
    (3840, 2160, 90),
    (3840, 2160, 100),
];

#[derive(Debug)]
struct Monitor {
    connector: String,
    identity: Vec<u8>,
    current: String,
    modes: Vec<Mode>,
}

fn dp(name: &str) -> bool {
    name.strip_prefix("DP-").is_some_and(token)
}

fn monitors(data: &Value) -> Result<Vec<Monitor>, String> {
    let mut result = Vec::new();
    for row in data["outputs"].as_array().ok_or("No output inventory")? {
        let name = row["name"].as_str().unwrap_or("");
        if !dp(name) || row["connected"] != true || row["enabled"] != true {
            continue;
        }
        if result.iter().any(|m: &Monitor| m.connector == name) {
            return Err("Duplicate DP connector".into());
        }
        let mut modes = Vec::new();
        for entry in row["modes"]
            .as_array()
            .filter(|m| m.len() <= 4096)
            .ok_or("Invalid mode inventory")?
        {
            let id = entry["id"]
                .as_str()
                .filter(|id| token(id))
                .ok_or("Invalid mode ID")?;
            if modes.iter().any(|m: &Mode| m.id == id) {
                return Err("Duplicate mode ID".into());
            }
            let dim = |key: &str| {
                entry["size"][key]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|v| *v > 0)
                    .ok_or("Invalid dimensions")
            };
            modes.push(Mode {
                id: id.into(),
                width: dim("width")?,
                height: dim("height")?,
                hz: entry["refreshRate"]
                    .as_f64()
                    .filter(|hz| hz.is_finite() && *hz > 0.0)
                    .ok_or("Invalid refresh rate")?,
            });
        }
        let current = row["currentModeId"]
            .as_str()
            .filter(|id| modes.iter().any(|m| m.id == *id))
            .ok_or("No active mode")?;
        let identity = row["hash"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| row["edid"].as_str())
            .unwrap_or("");
        result.push(Monitor {
            connector: name.into(),
            current: current.into(),
            identity: identity.as_bytes().to_vec(),
            modes,
        });
    }
    Ok(result)
}

fn valid_edid(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0, 255, 255, 255, 255, 255, 255, 0])
        && bytes.len() >= 128
        && (usize::from(bytes[126]) + 1) * 128 == bytes.len()
        && bytes
            .chunks_exact(128)
            .all(|block| block.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0)
}

// KScreen does not export EDID hashes on every backend. Match exactly one
// active DRM connector and compare its complete EDID only in this process.
fn identity(connector: &str) -> Option<Vec<u8>> {
    let mut found = None;
    let suffix = format!("-{connector}");
    for item in std::fs::read_dir("/sys/class/drm").ok()? {
        let path = item.ok()?.path();
        if !path
            .file_name()?
            .to_str()?
            .strip_prefix("card")
            .and_then(|n| n.strip_suffix(&suffix))
            .is_some_and(token)
        {
            continue;
        }
        if state::read_bounded(&path.join("status"), 32).ok()? != b"connected\n" {
            continue;
        }
        let bytes = state::read_bounded(&path.join("edid"), 32769).ok()?;
        if !valid_edid(&bytes) || found.is_some() {
            return None;
        }
        found = Some(bytes);
    }
    found
}

fn inventory() -> Result<Vec<Monitor>, String> {
    let data = state::strict_json(&screen(&["-j"])?, 32).map_err(|_| "Invalid KScreen reply")?;
    let mut list = monitors(&data)?;
    for item in &mut list {
        if item.identity.is_empty() {
            item.identity = identity(&item.connector).unwrap_or_default();
        }
    }
    Ok(list)
}

fn profile(mode: &Mode) -> Option<String> {
    TARGETS
        .iter()
        .find(|&&(w, h, hz)| {
            mode.width == w && mode.height == h && (mode.hz - f64::from(hz)).abs() <= 0.5
        })
        .map(|(w, h, hz)| format!("{w}x{h}@{hz}"))
}

impl Monitor {
    fn requested(&self, name: &str) -> Result<&Mode, String> {
        self.modes
            .iter()
            .filter(|m| profile(m).as_deref() == Some(name))
            .min_by(|a, b| {
                (a.hz - a.hz.round())
                    .abs()
                    .total_cmp(&(b.hz - b.hz.round()).abs())
            })
            .ok_or_else(|| "This display does not offer that refresh rate".into())
    }

    fn matches(&self, now: &Self, mode: &Mode) -> bool {
        self.connector == now.connector
            && !self.identity.is_empty()
            && self.identity == now.identity
            && now.current == mode.id
            && now.modes.contains(mode)
    }

    fn active(&self, mode: &Mode) -> Result<bool, String> {
        Ok(inventory()?.iter().any(|now| self.matches(now, mode)))
    }

    fn apply(&self, mode: &Mode) -> Result<(), String> {
        screen(&[&format!("output.{}.mode.{}", self.connector, mode.id)])?;
        if !self.active(mode)? {
            return Err("KScreen could not confirm the requested mode".into());
        }
        Ok(())
    }
}

fn confirm(signals: &Signals) -> bool {
    eprintln!("Press Enter within 15 seconds to keep this mode. Any other response restores the previous mode.");
    let mut fds = [0, signals.fd.as_raw_fd()].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    let mut byte = 0u8;
    unsafe {
        libc::poll(fds.as_mut_ptr(), 2, 15000) == 1
            && fds[0].revents == libc::POLLIN
            && libc::read(0, (&mut byte as *mut u8).cast(), 1) == 1
            && byte == b'\n'
    }
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    if matches!(args, [a] if a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(0);
    }
    if unsafe { libc::geteuid() } == 0 {
        return Err("Use the desktop account".into());
    }
    boot::require_board()?;
    match args {
        [a] if a == "list" => {
            let outputs = inventory()?;
            if outputs.is_empty() {
                println!("No active DisplayPort monitor");
            }
            for output in outputs {
                let mut names: Vec<_> = output.modes.iter().filter_map(profile).collect();
                names.sort();
                names.dedup();
                println!(
                    "{} {}",
                    output.connector,
                    if names.is_empty() {
                        "no matching modes".into()
                    } else {
                        names.join(" ")
                    }
                );
            }
        }
        [name, target] if name.to_str().is_some_and(dp) && io::stdin().is_terminal() => {
            let signals = Signals::with_hangup(true)?;
            let monitor = inventory()?
                .into_iter()
                .find(|m| name.to_str() == Some(&m.connector))
                .ok_or("No active DP monitor")?;
            let before = monitor
                .modes
                .iter()
                .find(|m| m.id == monitor.current)
                .ok_or("Unknown active mode")?;
            let want = monitor.requested(target.to_str().ok_or(HELP)?)?;
            if want == before {
                return Ok(0);
            }
            if !monitor.active(before)? {
                return Err("Monitor changed or no stable monitor identity".into());
            }
            let applied = monitor.apply(want);
            if applied.is_ok() && confirm(&signals) && monitor.active(want).unwrap_or(false) {
                return Ok(0);
            }
            if monitor.active(want)? {
                monitor
                    .apply(before)
                    .map_err(|e| format!("Could not restore the previous mode: {e}"))?;
            } else if !monitor.active(before)? {
                return Err(
                    "Monitor or mode changed. Check the active output in Display Settings".into(),
                );
            }
            applied?;
            return Err("Previous mode restored".into());
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({"outputs":[{"name":"DSI-1","enabled":true,"connected":true},
            {"name":"DP-1","currentModeId":"1","hash":"monitor-a","connected":true,"enabled":true,"modes":[
                {"id":"1","size":{"width":3840,"height":2160},"refreshRate":60.0},
                {"id":"4","size":{"width":3840,"height":2160},"refreshRate":99.91},
                {"id":"6","size":{"width":2560,"height":1440},"refreshRate":239.76}]}]})
    }

    #[test]
    fn external_rejects_partial_or_corrupt_edid() {
        let mut raw = vec![0; 128];
        raw[1..7].fill(255);
        raw[127] = 6;
        assert!(valid_edid(&raw));
        assert!(!valid_edid(&raw[..127]));
        raw[12] = 1;
        assert!(!valid_edid(&raw));
        raw[126] = 1;
        raw[127] = 4;
        assert!(!valid_edid(&raw));
        raw.extend([0; 128]);
        assert!(valid_edid(&raw));
    }

    #[test]
    fn external_modes_are_rounded_only_for_advertised_rates() {
        let list = monitors(&sample()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].requested("3840x2160@100").unwrap().id, "4");
        assert_eq!(list[0].requested("2560x1440@240").unwrap().id, "6");
        assert!(list[0].requested("3840x2160@90").is_err());
        assert!(list[0].requested("3840x2160@120").is_err());
        for &(w, h, hz) in TARGETS {
            assert_eq!(
                profile(&Mode {
                    id: "5".into(),
                    width: w,
                    height: h,
                    hz: hz.into()
                }),
                Some(format!("{w}x{h}@{hz}"))
            );
        }
    }

    #[test]
    fn external_does_not_restore_over_hotplug_or_user_change() {
        let mut list = monitors(&sample()).unwrap();
        let old = monitors(&sample()).unwrap().pop().unwrap();
        assert!(old.matches(&list[0], &old.modes[0]));
        list[0].identity = b"monitor-b".to_vec();
        assert!(!old.matches(&list[0], &old.modes[0]));
        assert!(!old.matches(&old, &old.modes[2]));
        let mut data = sample();
        data["outputs"][1]["modes"][1]["id"] = json!("1");
        assert!(monitors(&data).is_err());
        for bad in ["DSI-1", "DP-1.mode.0", "HDMI-A-1", "DP-1-2"] {
            assert!(!dp(bad));
        }
    }
}
