// SPDX-License-Identifier: MIT

use super::{enabled, epoch, query, systemctl, Enabled, Journal, MAX_AGE, RPM, SYSTEMCTL};
use crate::state;
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const DIRECTORY: &str = "/run/uke-control-speaker-migration";
const TEMPLATE: &str = "uke-speaker-provision@.service";
const MAX_UNITS: usize = 16;
const MAX_RECORD: usize = 4096;

struct Unit<'a> {
    name: &'a str,
    enabled: Enabled,
    active: bool,
}

fn instance(unit: &str) -> bool {
    let Some(card) = unit.strip_prefix("uke-speaker-provision@controlC").and_then(|name| name.strip_suffix(".service")) else {
        return false;
    };
    (1..=3).contains(&card.len()) && card.bytes().all(|byte| byte.is_ascii_digit())
}

fn active(value: &str) -> Option<bool> {
    match value {
        "active" => Some(true),
        "inactive" | "failed" => Some(false),
        _ => None,
    }
}

fn parse(record: &[u8], now: u64) -> Option<(Enabled, Vec<Unit<'_>>)> {
    let mut lines = std::str::from_utf8(record).ok()?.lines();
    let mut header = lines.next()?.split_ascii_whitespace();
    if header.next()? != "V1" { return None; }
    let template = Enabled::parse(header.next()?)?;
    let date = header.next()?;
    if date.len() > 16 || date.starts_with('0') || !date.bytes().all(|byte| byte.is_ascii_digit())
        || header.next().is_some() || now.checked_sub(date.parse().ok()?)? > MAX_AGE
    {
        return None;
    }
    let mut units: Vec<Unit<'_>> = Vec::new();
    for line in lines {
        let mut fields = line.split_ascii_whitespace();
        let name = fields.next()?;
        let active = active(fields.next()?)?;
        let enabled = Enabled::parse(fields.next()?)?;
        if fields.next().is_some() || !instance(name) || units.len() >= MAX_UNITS
            || units.iter().any(|unit| unit.name == name) || (active && (enabled.masked() || template.masked()))
        {
            return None;
        }
        units.push(Unit { name, enabled, active });
    }
    Some((template, units))
}

fn save(journal: &Journal<'_>) -> Result<(), String> {
    let legacy = "uke-speaker-runtime";
    if !query(RPM, &["-q", "--qf", "%{NAME}", legacy]).is_ok_and(|(ok, package)| ok && package == legacy) {
        return Ok(());
    }
    match fs::symlink_metadata(journal.path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        _ => return Err("An existing speaker migration record requires recovery".into()),
    }
    let mut inspect = |arguments: &[&str]| query(SYSTEMCTL, arguments);
    let (_, template) = enabled(TEMPLATE, &mut inspect)?;
    let (success, rows) = inspect(&["list-units", "--all", "--type=service", "--no-legend", "--plain", "uke-speaker-provision@*.service"])?;
    if !success {
        return Err("Cannot list speaker services".into());
    }
    let mut snapshot = String::new();
    for (index, unit) in rows.lines().filter_map(|line| line.split_ascii_whitespace().next()).enumerate() {
        if index >= MAX_UNITS || !instance(unit) {
            return Err("Unknown speaker service instance".into());
        }
        let (_, enabled) = enabled(unit, &mut inspect)?;
        let (success, activity) = inspect(&["show", "--property=ActiveState", "--value", unit])?;
        if !success { return Err("Cannot capture speaker service state".into()); }
        snapshot.push_str(&format!("{unit} {activity} {enabled}\n"));
    }
    let captured = epoch()?;
    let record = format!("V1 {template} {captured}\n{snapshot}");
    parse(record.as_bytes(), captured).ok_or("Invalid speaker service state")?;
    DirBuilder::new().mode(0o700).create(journal.path).map_err(|error| error.to_string())?;
    journal.check_directory().map_err(|_| "Untrusted speaker migration directory")?;
    state::atomic_write(&journal.path.join("units"), record.as_bytes())
}

fn restore_preference(
    name: &str, recorded: Enabled, current: impl FnOnce() -> Result<Enabled, String>,
    mut apply: impl FnMut(&[&str]) -> Result<(), String>,
) -> Result<(), String> {
    match recorded {
        Enabled::Enabled => apply(&["--no-reload", "enable", name]),
        Enabled::EnabledRuntime => apply(&["--no-reload", "enable", "--runtime", name]),
        Enabled::Masked | Enabled::MaskedRuntime => match current()? == recorded {
            true => Ok(()),
            false => Err(format!("The explicit speaker mask for {name} changed")),
        },
        _ => Ok(()),
    }
}

fn restore(journal: &Journal<'_>) -> Result<(), String> {
    let Some(data) = journal.read("units", MAX_RECORD)? else { return Ok(()) };
    let (template, units) = parse(&data, epoch()?).ok_or("Invalid or expired speaker migration record")?;
    systemctl(&["daemon-reload"])?;
    let current = |unit: &str| enabled(unit, &mut |arguments| query(SYSTEMCTL, arguments)).map(|(enabled, _)| enabled);
    restore_preference(TEMPLATE, template, || current(TEMPLATE), systemctl)?;
    for unit in units {
        restore_preference(unit.name, unit.enabled, || current(unit.name), systemctl)?;
        if unit.active {
            systemctl(&["start", unit.name])?;
        }
    }
    fs::remove_file(journal.path.join("units")).and_then(|()| fs::remove_dir(journal.path))
        .map_err(|err| err.to_string())
}

pub(super) fn run(arguments: &[OsString]) -> Result<(), String> {
    let [action, _] = arguments else { return Err("Invalid speaker migration arguments".into()) };
    let operation: fn(&Journal<'_>) -> Result<(), String> = match action.to_str() {
        Some("supports") => return Ok(()),
        Some("save") => save,
        Some("restore") => restore,
        _ => return Err("Unknown speaker migration operation".into()),
    };
    state::require_root()?;
    if !Path::new("/run/systemd/system").is_dir() {
        return Ok(());
    }
    let result = operation(&Journal { path: Path::new(DIRECTORY), owner: (0, 0) });
    if result.is_err() {
        eprintln!("Uke speaker ownership migration refused; inspect the retained transaction record before retrying.");
    }
    result
}

#[cfg(test)]
mod tests;
