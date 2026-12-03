// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{process, state};

mod legacy;
mod motion;
mod pogo;
mod power_supply;
mod speaker;
mod transfer;
mod udev_rules;

const MAX_RECORD: usize = 1024;
const MAX_AGE: u64 = 3600;
const SYSTEMCTL: &str = "/usr/bin/systemctl";
const RPM: &str = "/usr/bin/rpm";

struct Profile {
    legacy_package: &'static str,
    directory: &'static str,
    units: &'static [&'static str],
    owned_unit: Option<&'static str>,
}

fn profile(name: &str) -> Option<Profile> {
    Some(match name {
        "ssc" => Profile {
            legacy_package: "uke-ssc-fileservice",
            directory: "/run/uke-control-ssc-migration",
            units: &[
                "uke-ssc-cache.service", "uke-ssc-root.service", "uke-ssc-sensors.service",
                "iio-sensor-proxy.service", "uke-adaptive-display.target",
            ],
            owned_unit: Some("/usr/lib/systemd/system/uke-ssc-root.service"),
        },
        "adaptive" => Profile {
            legacy_package: "uke-adaptive-display",
            directory: "/run/uke-control-adaptive-migration",
            units: &["uke-adaptive-display.target"],
            owned_unit: None,
        },
        "battery" => Profile {
            legacy_package: "uke-battery-observer",
            directory: "/run/uke-control-battery-migration",
            units: &["uke-battery.service"],
            owned_unit: None,
        },
        "charge" => Profile {
            legacy_package: "uke-charge-control",
            directory: "/run/uke-control-charge-migration",
            units: &[
                "uke-charge-control.service", "uke-charge-automatic.service", "uke-charge-protection.service",
            ],
            owned_unit: None,
        },
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Enabled {
    Enabled,
    EnabledRuntime,
    Disabled,
    Static,
    Indirect,
    Masked,
    MaskedRuntime,
}

impl Enabled {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "enabled" => Self::Enabled,
            "enabled-runtime" => Self::EnabledRuntime,
            "disabled" => Self::Disabled,
            "static" => Self::Static,
            "indirect" => Self::Indirect,
            "masked" => Self::Masked,
            "masked-runtime" => Self::MaskedRuntime,
            _ => return None,
        })
    }

    fn masked(self) -> bool {
        matches!(self, Self::Masked | Self::MaskedRuntime)
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Saved {
    unit: &'static str,
    enabled: Enabled,
    active: bool,
}

fn parse_record(data: &[u8], profile: &Profile, now: u64) -> Option<Vec<Saved>> {
    if data.len() > MAX_RECORD {
        return None;
    }
    let mut lines = std::str::from_utf8(data).ok()?.lines();
    let mut header = lines.next()?.split_ascii_whitespace();
    if header.next()? != "v1" {
        return None;
    }
    let digits = header.next()?;
    if header.next().is_some() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if now.checked_sub(digits.parse().ok()?)? > MAX_AGE {
        return None;
    }

    let mut results: Vec<Saved> = Vec::with_capacity(profile.units.len());
    for line in lines {
        let mut columns = line.split_ascii_whitespace();
        let name = columns.next()?;
        let unit = *profile.units.iter().find(|unit| **unit == name)?;
        let active = match columns.next()? {
            "active" => true,
            "inactive" | "failed" => false,
            _ => return None,
        };
        let enabled = Enabled::parse(columns.next()?)?;
        if columns.next().is_some() || (active && enabled.masked())
            || results.iter().any(|entry| entry.unit == unit)
        {
            return None;
        }
        results.push(Saved { unit, enabled, active });
    }
    (results.len() == profile.units.len()).then_some(results)
}

fn restore_unit(saved: &Saved, current: Enabled, mut apply: impl FnMut(&[&str]) -> Result<(), String>) -> Result<(), String> {
    // A new explicit mask takes precedence over the saved state.
    if current.masked() {
        return Ok(());
    }
    let unit = saved.unit;
    match saved.enabled {
        Enabled::Enabled => apply(&["--no-reload", "enable", unit])?,
        Enabled::EnabledRuntime => apply(&["--no-reload", "enable", "--runtime", unit])?,
        Enabled::Masked => apply(&["--no-reload", "mask", unit])?,
        Enabled::MaskedRuntime => apply(&["--no-reload", "mask", "--runtime", unit])?,
        Enabled::Disabled | Enabled::Static | Enabled::Indirect => (),
    }
    if saved.active {
        apply(&["start", unit])?;
    }
    Ok(())
}

fn query(program: &str, arguments: &[&str]) -> Result<(bool, String), String> {
    let (status, output) = process::capture_stdout_quiet(
        Command::new(program).args(arguments), Duration::from_secs(15), 4096,
    ).map_err(|error| format!("{program}: {error}"))?;
    let output = String::from_utf8(output).map_err(|_| format!("Invalid {program} response"))?;
    if status.code().is_none() {
        return Err(format!("{program} was interrupted"));
    }
    Ok((status.success(), output.trim_end_matches('\n').to_owned()))
}

fn installed(profile: &Profile, old_control: bool) -> bool {
    let legacy = profile.legacy_package;
    if query(RPM, &["-q", "--qf", "%{NAME}", legacy]).is_ok_and(|(ok, name)| ok && name == legacy) {
        return true;
    }
    old_control && profile.owned_unit.is_some_and(|path| {
        query(RPM, &["-qf", "--qf", "%{NAME}\n", path]).is_ok_and(|(ok, owners)| {
            ok && !owners.is_empty() && owners.lines().all(|name| name == "uke-control")
        })
    })
}

fn enabled(unit: &str, query: &mut impl FnMut(&[&str]) -> Result<(bool, String), String>) -> Result<(Enabled, String), String> {
    let (_, value) = query(&["is-enabled", unit])?;
    let parsed = Enabled::parse(&value).ok_or_else(|| format!("Unknown enablement for {unit}"))?;
    Ok((parsed, value))
}

fn systemctl(arguments: &[&str]) -> Result<(), String> {
    let (status, _) = process::capture(
        Command::new(SYSTEMCTL).args(arguments), Duration::from_secs(180), 16 * 1024,
    ).map_err(|error| format!("systemctl: {error}"))?;
    if !status.success() {
        return Err(format!("systemctl {} failed", arguments.join(" ")));
    }
    Ok(())
}

fn epoch() -> Result<u64, String> {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|value| value.as_secs())
        .map_err(|_| "Invalid system time".into())
}

struct Journal<'a> {
    path: &'a Path,
    owner: (u32, u32),
}

impl Journal<'_> {
    fn check_directory(&self) -> io::Result<()> {
        let directory = OpenOptions::new().read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY).open(self.path)?;
        let attrs = directory.metadata()?;
        if (attrs.uid(), attrs.gid()) != self.owner || attrs.mode() & 0o7777 != 0o700 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }

    fn read(&self, filename: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
        match self.check_directory() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Untrusted service migration directory".into()),
            Ok(()) => (),
        }
        let record = OpenOptions::new().read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(self.path.join(filename))
            .map_err(|_| "Untrusted service migration record")?;
        let attrs = record.metadata().map_err(|error| error.to_string())?;
        if !attrs.is_file() || attrs.nlink() != 1 || (attrs.uid(), attrs.gid()) != self.owner
            || attrs.mode() & 0o7777 != 0o600
        {
            return Err("Untrusted service migration record".into());
        }
        let mut data = Vec::new();
        record.take(limit as u64 + 1).read_to_end(&mut data).map_err(|error| error.to_string())?;
        if data.len() > limit {
            return Err("Oversized service migration record".into());
        }
        Ok(Some(data))
    }

    fn load(&self, profile: &Profile, now: u64) -> Result<Option<Vec<Saved>>, String> {
        let Some(data) = self.read("units", MAX_RECORD)? else { return Ok(None) };
        parse_record(&data, profile, now).map(Some).ok_or_else(|| "Invalid or expired service migration record".into())
    }

    fn save(&self, profile: &Profile, now: u64, mut query: impl FnMut(&[&str]) -> Result<(bool, String), String>) -> Result<(), String> {
        match fs::symlink_metadata(self.path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            _ => return Err("An existing service migration record requires recovery".into()),
        }
        let mut document = format!("v1 {now}\n");
        for unit in profile.units {
            let (setting, value) = enabled(unit, &mut query)?;
            let (ok, active) = query(&["show", "--property=ActiveState", "--value", unit])?;
            if !ok || !matches!(active.as_str(), "active" | "inactive" | "failed")
                || (active == "active" && setting.masked())
            {
                return Err(format!("Cannot capture service state for {unit}"));
            }
            document.push_str(&format!("{unit} {active} {value}\n"));
        }
        DirBuilder::new().mode(0o700).create(self.path).map_err(|error| error.to_string())?;
        self.check_directory().map_err(|_| "Untrusted service migration directory")?;
        state::atomic_write(&self.path.join("units"), document.as_bytes())
    }

    fn restore(
        &self,
        profile: &Profile,
        now: u64,
        mut query: impl FnMut(&[&str]) -> Result<(bool, String), String>,
        mut apply: impl FnMut(&[&str]) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(snapshot) = self.load(profile, now)? else { return Ok(()) };
        apply(&["daemon-reload"])?;
        for unit in &snapshot {
            restore_unit(unit, enabled(unit.unit, &mut query)?.0, &mut apply)?;
        }
        fs::remove_file(self.path.join("units")).and_then(|()| fs::remove_dir(self.path))
            .map_err(|error| error.to_string())
    }
}

enum Operation {
    Save { old_control: bool },
    Restore,
}

fn request(arguments: &[OsString]) -> Result<(Operation, Profile), String> {
    let (operation, name) = match arguments {
        [operation, name, count] if operation == "save" => {
            let count = count.to_str().filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
                .and_then(|value| value.parse::<u32>().ok()).filter(|count| *count > 0)
                .ok_or("Invalid RPM install instance count")?;
            (Operation::Save { old_control: count > 1 }, name)
        }
        [operation, name] if operation == "restore" => (Operation::Restore, name),
        _ => return Err("Expected save PROFILE INSTALL_COUNT or restore PROFILE".into()),
    };
    let profile = name.to_str().and_then(profile).ok_or("Unknown service migration profile")?;
    Ok((operation, profile))
}

pub fn run(arguments: &[OsString]) -> Result<(), String> {
    match arguments.get(1).and_then(|name| name.to_str()) {
        Some("legacy-bluetooth" | "legacy-touchscreen") => return legacy::run(arguments),
        Some("motion") => return motion::run(arguments),
        Some("pogo") => return pogo::run(arguments),
        Some("speaker") => return speaker::run(arguments),
        Some("transfer") => return transfer::run(arguments),
        _ => (),
    }
    if let [operation, target] = arguments {
        if operation == "coldplug" && target == "power-supplies" {
            return power_supply::run();
        }
        if operation == "coldplug" && target == "nfc-rules" {
            return udev_rules::run();
        }
    }
    let (operation, profile) = request(arguments)?;
    state::require_root()?;
    if !Path::new("/run/systemd/system").is_dir() {
        return Ok(());
    }
    let journal = Journal { path: Path::new(profile.directory), owner: (0, 0) };
    let query_systemd = |arguments: &[&str]| query(SYSTEMCTL, arguments);
    match operation {
        Operation::Save { old_control } if installed(&profile, old_control) => {
            journal.save(&profile, epoch()?, query_systemd)
        }
        Operation::Save { .. } => Ok(()),
        Operation::Restore => journal.restore(&profile, epoch()?, query_systemd, systemctl),
    }
}

#[cfg(test)]
mod tests;
