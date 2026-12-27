// SPDX-License-Identifier: MIT
use super::{field, run, valid_ifname, whole_mhz};
use crate::{boot, media_signals::Signals, state};
use std::ffi::OsString;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

const HELP: &str = "Usage: ukectl wifi peak INTERFACE [trial]\nRead the Wi-Fi PHY rates or run a 20 second power-save trial as root. Start a local transfer separately. No rate, channel or transmit power is forced.";
const IW: &str = "/usr/bin/iw";

fn iw(dev: &str, args: &[&str]) -> Result<String, String> {
    let mut request = vec!["dev", dev];
    request.extend_from_slice(args);
    run(IW, &request, 16384)
}

#[derive(Debug, PartialEq)]
struct Association {
    ap: String,
    ifindex: u32,
    phy: u32,
    mhz: u16,
    wide: bool,
}

fn associated(info: &str, link: &str) -> Result<Association, String> {
    let ap = link
        .trim_start()
        .strip_prefix("Connected to ")
        .and_then(|s| s.split_whitespace().next())
        .filter(|v| v.len() == 17 && v.bytes().all(|b| b == b':' || b.is_ascii_hexdigit()))
        .ok_or("No active station link")?;
    let channel = field(info, "channel ").ok_or("Cannot read channel")?;
    let frequency = field(link, "freq: ")
        .and_then(whole_mhz)
        .ok_or("No link frequency")?;
    if field(info, "type ") != Some("managed") || !channel.contains(&format!("({frequency} MHz)")) {
        return Err("Station changed during sampling".into());
    }
    let id = |key| {
        field(info, key)
            .and_then(|n| n.parse().ok())
            .ok_or("Cannot identify Wi-Fi interface")
    };
    Ok(Association {
        ap: ap.into(),
        ifindex: id("ifindex ")?,
        phy: id("wiphy ")?,
        mhz: frequency,
        wide: channel.contains("width: 160 MHz"),
    })
}

fn rate(link: &str, key: &str) -> Option<f64> {
    let (value, _) = field(link, key)?.split_once(" MBit/s")?;
    value
        .parse::<f64>()
        .ok()
        .filter(|r| r.is_finite() && *r >= 0.0)
}

fn transfer(link: &str, key: &str) -> Option<u64> {
    field(link, key)?.split_once(" bytes")?.0.parse().ok()
}

fn goodput(first: &str, last: &str, key: &str, elapsed: Duration) -> Option<f64> {
    let delta = transfer(last, key)?.checked_sub(transfer(first, key)?)?;
    (!elapsed.is_zero()).then(|| delta as f64 * 8.0 / elapsed.as_secs_f64() / 1e6)
}

fn power_save(dev: &str) -> Result<bool, String> {
    match iw(dev, &["get", "power_save"])?.trim() {
        "Power save: on" => Ok(true),
        "Power save: off" => Ok(false),
        _ => Err("Cannot read Wi-Fi power saving".into()),
    }
}

fn change(dev: &str, enabled: bool) -> Result<(), String> {
    iw(
        dev,
        &["set", "power_save", if enabled { "on" } else { "off" }],
    )?;
    if power_save(dev)? != enabled {
        return Err("Power save read-back failed".into());
    }
    Ok(())
}

fn sample(dev: &str, original: &Association, signals: &Signals) -> Result<(f64, f64), String> {
    let first = iw(dev, &["link"])?;
    if associated(&iw(dev, &["info"])?, &first)? != *original {
        return Err("Station changed".into());
    }
    let start = Instant::now();
    let mut best = (0.0_f64, 0.0_f64);
    while start.elapsed() < Duration::from_secs(20) {
        let link = iw(dev, &["link"])?;
        if associated(&iw(dev, &["info"])?, &link)? != *original {
            return Err("Association changed. Trial stopped".into());
        }
        best.0 = best.0.max(rate(&link, "rx bitrate: ").unwrap_or(0.0));
        best.1 = best.1.max(rate(&link, "tx bitrate: ").unwrap_or(0.0));
        let mut fd = libc::pollfd {
            fd: signals.fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut fd, 1, 500) } != 0 {
            return Err("Wi-Fi trial interrupted".into());
        }
    }
    let last = iw(dev, &["link"])?;
    let elapsed = start.elapsed();
    if associated(&iw(dev, &["info"])?, &last)? != *original {
        return Err("Station changed".into());
    }
    for key in ["RX: ", "TX: "] {
        if let Some(mbps) = goodput(&first, &last, key, elapsed) {
            println!("Mean station traffic {key}{mbps:.2} Mbit/s");
        }
    }
    if best == (0.0, 0.0) {
        return Err("No rate observations".into());
    }
    Ok(best)
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    if matches!(args,[a] if a=="--help" || a=="-h") {
        println!("{HELP}");
        return Ok(0);
    }
    let [name, rest @ ..] = args else {
        return Err(HELP.into());
    };
    let dev = name.to_str().filter(|s| valid_ifname(s)).ok_or(HELP)?;
    let trial = match rest {
        [] => false,
        [a] if a == "trial" => true,
        _ => return Err(HELP.into()),
    };
    boot::require_board()?;
    let _lock = if trial {
        state::require_root()?;
        Some(state::named_lock(
            Path::new(state::DIRECTORY),
            "wifi-peak.lock",
            false,
        )?)
    } else {
        None
    };
    let link = iw(dev, &["link"])?;
    let original = associated(&iw(dev, &["info"])?, &link)?;
    println!("{} MHz, 160 MHz channel: {}", original.mhz, original.wide);
    for key in ["rx bitrate: ", "tx bitrate: "] {
        if let Some(r) = rate(&link, key) {
            println!("{key}{r:.1} Mbit/s");
        }
    }
    if !trial {
        return Ok(0);
    }
    if !original.wide || !(5000..=7125).contains(&original.mhz) {
        return Err("Use a 160 MHz Wi-Fi 6/6E access point".into());
    }
    let signals = Signals::with_hangup(true)?;
    let previous = power_save(dev)?;
    let result = (|| {
        if previous {
            change(dev, false)?;
        }
        eprintln!("Sampling link rates for 20 seconds. Use an existing local transfer.");
        sample(dev, &original, &signals)
    })();
    if previous {
        let info = iw(dev, &["info"])?;
        if field(&info, "ifindex ").and_then(|s| s.parse().ok()) != Some(original.ifindex)
            || field(&info, "wiphy ").and_then(|s| s.parse().ok()) != Some(original.phy)
        {
            return Err("Wi-Fi interface replaced. Check the active power policy".into());
        }
        change(dev, true).map_err(|e| format!("Failed to restore power saving: {e}"))?;
    }
    let (rx, tx) = result?;
    println!(
        "Peak RX {rx:.1} TX {tx:.1} Mbit/s PHY. Above 1921.5 Mbit/s: {}",
        rx.max(tx) > 1921.5
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peak_handles_6e_without_changing_hotspot_admission() {
        let info = "ifindex 7\nwiphy 0\ntype managed\nchannel 37 (6135 MHz), width: 160 MHz, center1: 6185 MHz";
        let link = "Connected to 02:00:00:00:00:01 (on wifi0)\n freq: 6135\n rx bitrate: 2402.0 MBit/s 160MHz HE-MCS 11 HE-NSS 2\n tx bitrate: 1921.5 MBit/s 160MHz HE-MCS 9";
        assert!(associated(info, link).unwrap().wide);
        assert_eq!(rate(link, "rx bitrate: "), Some(2402.0));
        assert_eq!(rate(link, "tx bitrate: "), Some(1921.5));
        assert!(
            !associated(&info.replace("160 MHz", "80 MHz"), link)
                .unwrap()
                .wide
        );
        assert!(associated(&info.replace("managed", "AP"), link).is_err());
        assert!(associated(info, &link.replace("6135", "5240")).is_err());
        assert!(associated(info, "Not connected.").is_err());
        assert_eq!(
            goodput(
                "RX: 10 bytes",
                "RX: 250010 bytes",
                "RX: ",
                Duration::from_secs(2)
            ),
            Some(1.0)
        );
        assert!(goodput(
            "RX: 30 bytes",
            "RX: 25 bytes",
            "RX: ",
            Duration::from_secs(2)
        )
        .is_none());
        assert!(rate("rx bitrate: inf MBit/s", "rx bitrate: ").is_none());
    }
}
