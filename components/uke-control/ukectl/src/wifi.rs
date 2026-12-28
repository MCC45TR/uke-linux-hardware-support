// SPDX-License-Identifier: MIT

#[cfg(feature = "backend")]
pub mod peak;

use crate::process;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
struct Station {
    phy: u16,
    channel: u16,
    frequency: u16,
    band: &'static str,
}

pub struct HotspotProfile {
    pub keyfile: String,
    pub channel: u16,
    pub frequency: u16,
    pub matching_beacon_interval: bool,
}

fn valid_ifname(name: &str) -> bool {
    !name.is_empty()
        && name.len() < libc::IFNAMSIZ
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn run(program: &str, args: &[&str], limit: usize) -> Result<String, String> {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C").args(args);
    let (status, bytes) = process::capture_stdout_quiet(&mut command, Duration::from_secs(4), limit)
        .map_err(|error| format!("{program}: {error}"))?;
    if !status.success() {
        return Err(format!("{program} failed with {status}"));
    }
    String::from_utf8(bytes).map_err(|_| format!("{program} returned invalid text"))
}

fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut values = text.lines().filter_map(|line| line.trim().strip_prefix(key));
    let value = values.next()?;
    values.next().is_none().then_some(value)
}

fn whole_mhz(value: &str) -> Option<u16> {
    value.strip_suffix(".0").unwrap_or(value).parse().ok()
}

fn station(info: &str, link: &str) -> Result<Station, &'static str> {
    if field(info, "type ") != Some("managed") || !link.trim_start().starts_with("Connected to ") {
        return Err("The station must be connected in managed mode.");
    }
    let channel_line = field(info, "channel ").ok_or("The station channel is unavailable.")?;
    let (channel, frequency_tokens) = channel_line.split_once(" (").ok_or("Invalid station channel.")?;
    let (freq, _) = frequency_tokens.split_once(" MHz)").ok_or("Invalid station frequency.")?;
    let frequency = whole_mhz(freq).ok_or("Invalid station frequency.")?;
    if field(link, "freq: ").and_then(whole_mhz) != Some(frequency) {
        return Err("The station channel changed while reading the connection.");
    }
    let band = match frequency {
        2412..=2484 => "bg",
        5000..=5895 => "a",
        _ => return Err("The station frequency has no supported hotspot profile band."),
    };
    Ok(Station {
        phy: field(info, "wiphy ").and_then(|v| v.parse().ok()).ok_or("Invalid station radio.")?,
        channel: channel.parse().map_err(|_| "Invalid station channel.")?,
        frequency,
        band,
    })
}

fn combination(row: &str) -> Option<bool> {
    let mut managed = false;
    let mut ap = false;
    for clause in row.split("#{").skip(1) {
        let (modes, limit) = clause.split_once("} <=")?;
        let managed_here = modes.split(',').any(|mode| mode.trim() == "managed");
        let ap_here = modes.split(',').any(|mode| mode.trim() == "AP");
        let required = u16::from(managed_here) + u16::from(ap_here);
        if required > limit.split(',').next()?.trim().parse::<u16>().ok()? {
            return None;
        }
        managed |= managed_here;
        ap |= ap_here;
    }
    let limit = |key: &str| row.split(',').map(str::trim)
        .find_map(|clause| clause.strip_prefix(key))?.trim().parse::<u16>().ok();
    (managed && ap && limit("total <=")? >= 2 && limit("#channels <=")? >= 1)
        .then(|| row.contains("STA/AP BI must match"))
}

fn matching_beacon_interval(phy: &str) -> Option<bool> {
    let (_, rows) = phy.split_once("valid interface combinations:")?;
    let mut alternatives = Vec::<String>::new();
    for line in rows.lines().skip(1).take_while(|line| line.starts_with("\t\t")) {
        let line = line.trim();
        if let Some(row) = line.strip_prefix("* ") {
            alternatives.push(row.to_owned());
        } else if let Some(row) = alternatives.last_mut() {
            row.push(' ');
            row.push_str(line);
        }
    }
    alternatives.iter().filter_map(|row| combination(row)).min()
}

fn channel_can_initiate_ap(phy: &str, station: &Station) -> bool {
    let mut states = phy.lines().filter_map(|line| {
        let mut words = line.split_ascii_whitespace();
        if words.next()? != "*" || whole_mhz(words.next()?)? != station.frequency
            || words.next()? != "MHz"
            || words.next()?.strip_prefix('[')?.strip_suffix(']')?.parse::<u16>().ok()? != station.channel
        {
            return None;
        }
        Some(words.collect::<Vec<_>>().join(" "))
    });
    states.next().is_some_and(|flags| {
        let flags = flags.to_ascii_lowercase();
        !["disabled", "no ir", "radar detection"].iter().any(|flag| flags.contains(flag))
    }) && states.next().is_none()
}

fn query_station(name: &str) -> Result<Station, String> {
    const IW: &str = "/usr/bin/iw";
    let info = run(IW, &["dev", name, "info"], 8 * 1024)?;
    let link = run(IW, &["dev", name, "link"], 8 * 1024)?;
    station(&info, &link).map_err(str::to_owned)
}

fn keyfile(station: &Station, access_point: &str, ssid: &str) -> Result<String, String> {
    let name = format!("uke-hotspot-{access_point}");
    run("/usr/bin/nmcli", &[
        "--offline", "connection", "add", "type", "wifi",
        "ifname", access_point, "con-name", &name, "ssid", ssid,
        "connection.autoconnect", "no", "802-11-wireless.mode", "ap",
        "802-11-wireless.band", station.band, "802-11-wireless.channel", &station.channel.to_string(),
        "802-11-wireless-security.key-mgmt", "sae", "802-11-wireless-security.psk-flags", "2",
        "ipv4.method", "shared", "ipv6.method", "disabled",
    ], 16 * 1024)
}

pub fn hotspot_profile(uplink: &str, access_point: &str, ssid: &str) -> Result<HotspotProfile, String> {
    if !valid_ifname(uplink) || !valid_ifname(access_point) || uplink == access_point {
        return Err("Select two distinct network interface names.".into());
    }
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(char::is_control) {
        return Err("The SSID must contain 1 to 32 bytes without control characters.".into());
    }
    let station = query_station(uplink)?;
    let phy = format!("phy{}", station.phy);
    let radio = run("/usr/bin/iw", &["phy", &phy, "info"], 256 * 1024)?;
    let matching_beacon_interval = matching_beacon_interval(&radio)
        .ok_or("The radio does not advertise concurrent station and AP mode.")?;
    if !channel_can_initiate_ap(&radio, &station) {
        return Err("The station channel is unavailable for this AP profile.".into());
    }
    if Path::new("/sys/class/net").join(access_point).exists() {
        let info = run("/usr/bin/iw", &["dev", access_point, "info"], 8 * 1024)?;
        if field(&info, "type ") != Some("AP") || field(&info, "wiphy ") != Some(&phy[3..]) {
            return Err("The existing AP interface must be in AP mode on the station radio.".into());
        }
    }
    if query_station(uplink)? != station {
        return Err("The station channel changed while preparing the profile.".into());
    }
    let keyfile = keyfile(&station, access_point, ssid)?;
    Ok(HotspotProfile { keyfile, channel: station.channel, frequency: station.frequency, matching_beacon_interval })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STA_INFO: &str = "\ttype managed\n\twiphy 0\n\tchannel 44 (5220 MHz), width: 160 MHz";
    const STA_LINK: &str = "Connected to test (on wlan0)\n\tfreq: 5220.0";
    const PHY: &str = concat!(
        "\tvalid interface combinations:\n",
        "\t\t * #{ managed } <= 1, #{ AP } <= 3,\n",
        "\t\t   total <= 3, #channels <= 1, STA/AP BI must match, radar detect widths: { 20 MHz (no HT) }\n",
        "\t\t * #{ managed } <= 1, #{ P2P-client, P2P-GO } <= 1,\n",
        "\t\t   total <= 2, #channels <= 1, STA/AP BI must match\n",
        "\tBand 2:\n",
        "\t\t\t* 5220.0 MHz [44] (23.0 dBm)\n",
    );

    #[test]
    fn admits_tablet_station_and_ap_on_the_current_channel() {
        let observed = station(STA_INFO, STA_LINK).unwrap();
        assert_eq!((observed.channel, observed.frequency, observed.band), (44, 5220, "a"));
        assert_eq!(matching_beacon_interval(PHY), Some(true));
        assert!(channel_can_initiate_ap(PHY, &observed));
    }

    #[test]
    fn distinguishes_group_capacity_and_beacon_constraints() {
        assert_eq!(combination("#{ managed, AP } <= 1, total <= 2, #channels <= 1"), None);
        assert_eq!(combination("#{ managed, AP } <= 2, total <= 2, #channels <= 1"), Some(false));
        assert_eq!(combination("#{ managed } <= 1, #{ AP } <= 1, total <= 1, #channels <= 1"), None);
        assert_eq!(matching_beacon_interval(&PHY.replace("#{ AP }", "#{ P2P-GO }")), None);
    }

    #[test]
    fn refuses_disconnected_stale_or_restricted_channels() {
        assert!(station(STA_INFO, "Not connected.").is_err());
        assert!(station(STA_INFO, &STA_LINK.replace("5220", "5240")).is_err());
        let observed = station(STA_INFO, STA_LINK).unwrap();
        for line in ["(disabled)", "(23.0 dBm) (no IR)", "(23.0 dBm) (radar detection)"] {
            assert!(!channel_can_initiate_ap(&PHY.replace("(23.0 dBm)", line), &observed));
        }
        assert!(!channel_can_initiate_ap(&PHY.replace("[44]", "[144]"), &observed));
    }

    #[test]
    fn rejects_special_or_misleading_interface_names() {
        assert!(valid_ifname("wlp3s0.1"));
        assert!(!valid_ifname("wlan0/../eth0"));
        assert!(!valid_ifname("--help"));
        assert!(!valid_ifname("a".repeat(libc::IFNAMSIZ).as_str()));
    }
}
