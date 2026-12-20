// SPDX-License-Identifier: MIT
use serde_json::json;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

const NODE: &str = "/sys/class/backlight/uke-backlight/device/uke_fade_ms";
const CONFIG: &str = "/etc/uke-control/backlight-fade.conf";
const DEFAULT: Pair = Pair(128, 256);
const USAGE: &str = "ukectl display fade [status | set WAKE_MS SLEEP_MS | reset] [--json]\nUse 1, 2, 4, 8, 16, 32, 64, 128 or 256 ms. Defaults are 128 ms for wake and 256 ms for sleep. Changes require root and persist across boots.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pair(u16, u16);

fn duration(s: &str) -> io::Result<u16> {
    s.parse::<u16>()
        .ok()
        .filter(|n| n.is_power_of_two() && *n <= 256 && n.to_string() == s)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, USAGE))
}

fn read(node: &Path) -> io::Result<Pair> {
    let text = fs::read_to_string(node).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::new(
                e.kind(),
                "The running kernel does not expose Uke backlight fades",
            )
        } else {
            e
        }
    })?;
    match text.trim_end().split(' ').collect::<Vec<_>>().as_slice() {
        [wake, sleep] => Ok(Pair(duration(wake)?, duration(sleep)?)),
        _ => Err(io::Error::other("Unexpected kernel fade response")),
    }
}

fn apply(node: &Path, pair: Pair) -> io::Result<()> {
    fs::write(node, format!("{} {}\n", pair.0, pair.1))?;
    if read(node)? != pair {
        return Err(io::Error::other("Kernel fade readback mismatch"));
    }
    Ok(())
}

fn change(node: &Path, config: &Path, setting: Option<Pair>) -> io::Result<Pair> {
    let directory = File::open(config.parent().unwrap())?;
    directory.lock()?;
    let old = read(node)?;
    let pair = setting.unwrap_or(DEFAULT);
    let tmp = config.with_extension(format!("{}.new", std::process::id()));
    let mut pending = if setting.is_some() {
        Some(File::create_new(&tmp)?)
    } else {
        None
    };
    let result = (|| {
        if let Some(file) = pending.as_mut() {
            writeln!(file, "UKE_FADE_MS={} {}", pair.0, pair.1)?;
            file.sync_all()?;
        }
        apply(node, pair)?;
        if pending.is_some() {
            fs::rename(&tmp, config)?;
        } else if let Err(e) = fs::remove_file(config) {
            if e.kind() != io::ErrorKind::NotFound {
                return Err(e);
            }
        }
        Ok(pair)
    })();
    if let Err(ref error) = result {
        if pending.is_some() {
            let _ = fs::remove_file(&tmp);
        }
        if read(node).ok() != Some(old) {
            apply(node, old)
                .map_err(|e| io::Error::other(format!("{error}, rollback failed: {e}")))?;
        }
    } else {
        directory.sync_all()?;
    }
    result
}

pub(super) fn command(args: &[OsString]) -> io::Result<u8> {
    let json = args.iter().any(|s| s == "--json");
    let words: Vec<_> = args
        .iter()
        .filter(|s| *s != "--json")
        .map(|s| s.to_str().unwrap_or(""))
        .collect();
    let node = Path::new(NODE);
    if matches!(words.as_slice(), ["set", _, _] | ["reset"]) && unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Run this command with sudo",
        ));
    }
    let pair = match words.as_slice() {
        ["--help" | "-h"] => {
            println!("{USAGE}");
            return Ok(0);
        }
        [] | ["status"] => read(node)?,
        ["set", wake, sleep] => change(
            node,
            Path::new(CONFIG),
            Some(Pair(duration(wake)?, duration(sleep)?)),
        )?,
        ["reset"] => change(node, Path::new(CONFIG), None)?,
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE)),
    };
    if json {
        println!("{}", json!({"wake_ms": pair.0, "sleep_ms": pair.1}));
    } else {
        println!("Backlight fade: wake {} ms, sleep {} ms", pair.0, pair.1);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fade_values() {
        for i in 0..=512u16 {
            assert_eq!(
                duration(&i.to_string()).is_ok(),
                i.is_power_of_two() && i <= 256
            );
        }
        for s in ["", "+1", " 8", "16ms", "016", "65537", "2 4"] {
            assert!(duration(s).is_err());
        }
    }
    #[test]
    fn fade_persistence() {
        let dir = std::env::temp_dir().join(format!("uke-fade-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let node = dir.join("node");
        let cfg = dir.join("config");
        assert!(change(&node, &cfg, Some(Pair(4, 8))).is_err());
        assert!(!cfg.exists());
        fs::write(&node, "128 256\n").unwrap();
        assert_eq!(
            change(&node, &cfg, Some(Pair(64, 32))).unwrap(),
            Pair(64, 32)
        );
        assert_eq!(fs::read_to_string(&cfg).unwrap(), "UKE_FADE_MS=64 32\n");
        assert_eq!(change(&node, &cfg, None).unwrap(), DEFAULT);
        assert!(!cfg.exists());
        fs::create_dir(&cfg).unwrap();
        assert!(change(&node, &cfg, Some(Pair(1, 2))).is_err());
        assert_eq!(read(&node).unwrap(), DEFAULT);
        fs::remove_dir_all(&dir).unwrap();
    }
}
