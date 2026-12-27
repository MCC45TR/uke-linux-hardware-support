// SPDX-License-Identifier: MIT
//! User-selected commands only. No session-wide freeze or suspend writer.
mod cache;
mod stats;
use crate::cpu_boost;
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    os::unix::process::CommandExt,
    path::Path,
    process::Command,
};

const USAGE:&str="ukectl mobile status | measure SECONDS | run foreground|media|background|cached -- COMMAND... | pause ID SECONDS | trim ID MIB | defer SECONDS -- COMMAND... | recompress PAGES";
const PROFILE: &str = "/sys/firmware/acpi/platform_profile";

fn read(path: impl AsRef<Path>) -> Option<String> {
    let mut buf = String::new();
    fs::File::open(path)
        .ok()?
        .take(65536)
        .read_to_string(&mut buf)
        .ok()?;
    Some(buf.trim().to_string())
}

fn bounded(arg: &OsString, min: u32, max: u32) -> Result<u32, String> {
    arg.to_str()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| USAGE.into())
}

fn pressure(text: &str) -> Option<f64> {
    let avg = text
        .lines()
        .find(|s| s.starts_with("some "))?
        .split_whitespace()
        .find_map(|word| word.strip_prefix("avg10="))?
        .parse()
        .ok()?;
    (0.0..=100.0).contains(&avg).then_some(avg)
}

fn hint(profile: &str, margin: Option<i64>, memory: Option<f64>) -> Option<(u32, u32)> {
    // Do not boost near a thermal trip, during stalls or on incomplete telemetry.
    if margin? < 5000 || memory? >= 1.0 {
        return None;
    }
    match profile {
        "balanced" => Some((15, 350)),
        "performance" => Some((25, 500)),
        _ => None,
    }
}

fn psi(kind: &str) -> Option<f64> {
    pressure(&read(format!("/proc/pressure/{kind}"))?)
}

fn exec(mut command: Command) -> Result<u8, String> {
    Err(command.exec().to_string())
}

fn runner() -> Command {
    let mut cmd = Command::new("/usr/bin/systemd-run");
    cmd.args(["--user", "--collect", "--expand-environment=no"]);
    cmd
}

fn scope(mode: &str, args: &[OsString]) -> Result<u8, String> {
    let mut cmd = runner();
    cmd.args(["--scope", "--quiet"]);
    let stressed = psi("memory").is_some_and(|n| n >= 1.0) || psi("io").is_some_and(|n| n >= 2.0);
    let weights = match mode {
        "foreground" => {
            let profile = read(PROFILE).unwrap_or_default();
            if let Some((percent, ms)) = hint(&profile, stats::thermal_margin(), psi("memory")) {
                let mut words = vec![
                    percent.to_string().into(),
                    ms.to_string().into(),
                    "--".into(),
                ];
                words.extend_from_slice(args);
                let (hint, command, rest) = cpu_boost::invocation(&words).ok_or(USAGE)?;
                return cpu_boost::launch(hint, command, rest);
            }
            (100, 100)
        }
        "media" => (150, 150),
        "background" | "cached" => {
            if mode == "cached" {
                let id = std::process::id();
                cmd.arg(format!("--unit=uke-mobile-cached-{id}.scope"));
                eprintln!("Cached job {id}");
            }
            if stressed {
                (10, 10)
            } else {
                (40, 35)
            }
        }
        _ => return Err(USAGE.into()),
    };
    cmd.arg(format!("--property=CPUWeight={}", weights.0))
        .arg(format!("--property=IOWeight={}", weights.1));
    if matches!(mode, "media" | "foreground") {
        cmd.arg("--property=MemoryLow=2%");
    }
    cmd.arg("--").args(args);
    exec(cmd)
}

// The user manager owns the thaw even after a launcher crash or a cancelled wait.
fn pause(id: u32, seconds: u32) -> Result<u8, String> {
    let unit = format!("uke-mobile-cached-{id}.scope");
    let mut cmd = runner();
    cmd.args([
        "--wait",
        "--quiet",
        "--property=TimeoutStartSec=5s",
        "--property=TimeoutStopSec=5s",
    ])
    .arg(format!("--unit=uke-mobile-pause-{id}.service"))
    .arg(format!(
        "--property=ExecStartPre=/usr/bin/systemctl --user freeze {unit}"
    ))
    .arg(format!(
        "--property=ExecStopPost=/usr/bin/systemctl --user thaw {unit}"
    ))
    .arg(format!("--property=RuntimeMaxSec={}s", seconds + 2))
    .args(["--", "/usr/bin/sleep"])
    .arg(seconds.to_string());
    exec(cmd)
}

fn defer(seconds: u32, args: &[OsString]) -> Result<u8, String> {
    let stats = read("/sys/kernel/wakeup_reasons/sleep_stats").unwrap_or_default();
    let delay = (seconds as u64).max(stats::cooldown(&stats, stats::clock(libc::CLOCK_BOOTTIME)));
    let mut cmd = runner();
    cmd.arg(format!("--on-active={delay}s"))
        .args([
            "--timer-property=WakeSystem=no",
            "--timer-property=AccuracySec=60s",
            "--property=CPUWeight=20",
            "--property=IOWeight=20",
            "--same-dir",
            "--",
        ])
        .args(args);
    exec(cmd)
}

fn recompress(pages: u32) -> Result<u8, String> {
    let root = Path::new("/sys/block/zram0");
    if !read(root.join("recomp_algorithm")).is_some_and(|s| s.starts_with("#1:") && s.contains('['))
    {
        return Err("No secondary compression algorithm configured on zram0".into());
    }
    crate::boot::require_board()?;
    if !stats::thermal_margin().is_some_and(|n| n >= 5000)
        || !psi("memory").is_some_and(|n| n < 1.0)
        || !psi("io").is_some_and(|n| n < 2.0)
        || !psi("cpu").is_some_and(|n| n < 5.0)
    {
        return Err("Maintenance requires external power, thermal margin and low pressure".into());
    }
    for (name, value) in [
        ("idle", "600".into()),
        (
            "recompress",
            format!("type=idle priority=1 max_pages={pages}"),
        ),
    ] {
        if !stats::external_power(Path::new("/sys")) {
            return Err("Maintenance requires a healthy battery and verified external power".into());
        }
        let mut f = fs::OpenOptions::new()
            .write(true)
            .open(root.join(name))
            .map_err(|e| format!("{name}: {e}"))?;
        if f.write(value.as_bytes())
            .map_err(|e| format!("{name}: {e}"))?
            != value.len()
        {
            return Err(format!("Short write to {name}"));
        }
    }
    Ok(0)
}

pub fn run(words: &[OsString]) -> Result<u8, String> {
    let value = match words {
        [op] if op == "status" => stats::status(),
        [op, n] if op == "measure" => stats::measure(bounded(n, 1, 86400)? as u64)?,
        [op, n] if op == "recompress" => return recompress(bounded(n, 1, 4096)?),
        [op, id, n] if op == "trim" => cache::trim(bounded(id, 2, 4194304)?, bounded(n, 1, 64)?)?,
        [op, id, n] if op == "pause" => {
            return pause(bounded(id, 2, 4194304)?, bounded(n, 1, 300)?)
        }
        [op, arg, sep, command, ..] if sep == "--" && !command.is_empty() => {
            if op == "run" {
                return scope(arg.to_str().ok_or(USAGE)?, &words[3..]);
            }
            if op == "defer" {
                return defer(bounded(arg, 1, 86400)?, &words[3..]);
            }
            return Err(USAGE.into());
        }
        _ => return Err(USAGE.into()),
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_boost_on_heat_pressure_or_unknown_inputs() {
        assert!(hint("balanced", Some(8000), Some(0.0)).is_some());
        assert!(hint("performance", Some(8000), Some(0.0)).is_some());
        assert_eq!(hint("low-power", Some(8000), Some(0.0)), None);
        assert_eq!(hint("performance", Some(-1), Some(0.0)), None);
        assert_eq!(hint("performance", None, Some(0.0)), None);
        assert_eq!(hint("balanced", Some(6000), Some(2.0)), None);
        assert_eq!(hint("balanced", Some(6000), None), None);
    }
    #[test]
    fn reject_unbounded_jobs_and_arbitrary_units() {
        for args in [
            "pause user.slice 1",
            "trim 3 65",
            "pause 2 301",
            "recompress 4097",
            "run cached --",
            "run system -- x",
            "defer 0 -- x",
            "measure 0",
        ] {
            assert!(run(&args.split_whitespace().map(Into::into).collect::<Vec<_>>()).is_err());
        }
        assert_eq!(pressure("some avg10=0.15 total=3"), Some(0.15));
        assert_eq!(pressure("some avg10=NaN"), None);
    }
}
