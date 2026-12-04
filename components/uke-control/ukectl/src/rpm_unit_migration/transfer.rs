// SPDX-License-Identifier: MIT

use super::{query, systemctl, Enabled, Journal, RPM, SYSTEMCTL};
use crate::state;
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const DIRECTORY: &str = "/run/uke-control-package-migration";
const LEGACY: [&str; 3] = ["uke-boot-integration", "uke-kernel-update", "uke-installation-profile"];
const UNITS: [&str; 5] = ["uke-root-grow.service", "uke-rtc-sync.service", "uke-rtc-sync.timer",
    "uke-touchscreen.service", "uke-userdata-accept.service"];

#[derive(Debug, PartialEq)]
struct Unit<'a> {
    name: &'a str,
    enabled: Enabled,
    active: bool,
}

pub(super) fn active(value: &str) -> Option<bool> {
    match value {
        "active" => Some(true),
        "inactive" | "failed" | "activating" | "deactivating" => Some(false),
        _ => None,
    }
}

fn parse(document: &[u8]) -> Option<Vec<Unit<'_>>> {
    let mut units = Vec::<Unit>::new();
    for line in std::str::from_utf8(document).ok()?.lines() {
        let mut fields = line.split('\t');
        let name = fields.next()?;
        let enabled = Enabled::parse(fields.next()?)?;
        let active = active(fields.next()?)?;
        if fields.next().is_some() || !UNITS.contains(&name) || units.iter().any(|unit| unit.name == name) {
            return None;
        }
        units.push(Unit { name, enabled, active });
    }
    Some(units)
}

fn save(journal: &Journal<'_>) -> Result<(), String> {
    let mut present = false;
    for name in LEGACY {
        let (ok, owner) = query(RPM, &["-q", "--qf", "%{NAME}\n", name])?;
        if ok && owner.lines().any(|package| package == name) {
            present = true;
            break;
        }
    }
    if !present { return Ok(()); }
    match fs::symlink_metadata(journal.path) {
        Ok(_) => {
            journal.check_directory().map_err(|_| "Untrusted ownership migration directory")?;
            if fs::read_dir(journal.path).map_err(|error| error.to_string())?.next().is_some() {
                return Err("An existing ownership migration record requires recovery".into());
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.to_string()),
    }
    let mut document = String::new();
    for name in UNITS {
        let (_, enabled) = query(SYSTEMCTL, &["is-enabled", name])?;
        if matches!(enabled.as_str(), "" | "not-found") { continue; }
        let (_, activity) = query(SYSTEMCTL, &["is-active", name])?;
        if Enabled::parse(&enabled).is_none() || active(&activity).is_none() {
            return Err(format!("Cannot capture the previous preference for {name}"));
        }
        document.push_str(&format!("{name}\t{enabled}\t{activity}\n"));
    }
    match DirBuilder::new().mode(0o700).create(journal.path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error.to_string()),
    }
    journal.check_directory().map_err(|_| "Untrusted ownership migration directory")?;
    state::atomic_write(&journal.path.join("units"), document.as_bytes())
}

fn restore_unit(unit: &Unit<'_>, current: Enabled, mut apply: impl FnMut(&[&str]) -> Result<(), String>) -> Result<(), String> {
    if unit.enabled.masked() || current.masked() { return Ok(()); }
    match unit.enabled {
        Enabled::Enabled => apply(&["enable", unit.name])?,
        Enabled::EnabledRuntime => apply(&["enable", "--runtime", unit.name])?,
        _ => (),
    }
    if unit.active {
        apply(&["--no-block", "start", unit.name])?;
    }
    Ok(())
}

fn restore(journal: &Journal<'_>) -> Result<(), String> {
    let Some(document) = journal.read("units", 1024)? else { return Ok(()) };
    let units = parse(&document).ok_or("Invalid ownership migration record")?;
    systemctl(&["daemon-reload"])?;
    for unit in units {
        if unit.enabled.masked() || (!unit.active && !matches!(unit.enabled, Enabled::Enabled | Enabled::EnabledRuntime)) {
            continue;
        }
        let (_, current) = query(SYSTEMCTL, &["is-enabled", unit.name])?;
        restore_unit(&unit, Enabled::parse(&current).ok_or("Unknown current unit preference")?, systemctl)?;
    }
    fs::remove_file(journal.path.join("units")).and_then(|()| fs::remove_dir(journal.path))
        .map_err(|error| error.to_string())
}

pub(super) fn run(arguments: &[OsString]) -> Result<(), String> {
    let [action, _] = arguments else { return Err("Invalid ownership migration arguments".into()) };
    let operation: fn(&Journal<'_>) -> Result<(), String> = match action.to_str() {
        Some("supports") => return Ok(()),
        Some("save") => save,
        Some("restore") => restore,
        _ => return Err("Unknown ownership migration operation".into()),
    };
    state::require_root()?;
    if !Path::new("/run/systemd/system").is_dir() { return Ok(()); }
    operation(&Journal { path: Path::new(DIRECTORY), owner: (0, 0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_the_five_supported_legacy_ownership_records() {
        let document = b"uke-root-grow.service\tenabled\tactive\nuke-rtc-sync.timer\tenabled-runtime\tactivating\nuke-touchscreen.service\tstatic\tfailed\n";
        let units = parse(document).unwrap();
        assert_eq!(units.len(), 3);
        assert!(units[0].active);
        assert!(!units[1].active);
        assert_eq!(units[1].enabled, Enabled::EnabledRuntime);
        assert!(parse(b"").unwrap().is_empty());
        for bad in [
            "uke-unrelated.service\tenabled\tactive\n",
            "uke-rtc-sync.timer\tenabled\tunknown\n",
            "uke-rtc-sync.timer\ttransient\tactive\n",
            "uke-rtc-sync.timer\tenabled\tactive\textra\n",
            "uke-rtc-sync.timer\tenabled\tactive\nuke-rtc-sync.timer\tenabled\tinactive\n",
        ] {
            assert!(parse(bad.as_bytes()).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn restores_runtime_enablement_and_only_starts_captured_active_units() {
        let document = b"uke-root-grow.service\tstatic\tactive\nuke-rtc-sync.timer\tenabled-runtime\tinactive\nuke-touchscreen.service\tenabled\tactive\nuke-userdata-accept.service\tmasked\tactive\n";
        let units = parse(document).unwrap();
        let mut calls = Vec::new();
        for (unit, current) in units.iter().zip([Enabled::Static, Enabled::Disabled, Enabled::MaskedRuntime, Enabled::Disabled]) {
            restore_unit(unit, current, |args| {
                calls.push(args.join(" "));
                Ok(())
            }).unwrap();
        }
        assert_eq!(calls, ["--no-block start uke-root-grow.service", "enable --runtime uke-rtc-sync.timer"]);
    }
}
