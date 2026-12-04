// SPDX-License-Identifier: MIT

use super::{epoch, query, systemctl, Enabled, Journal, MAX_AGE, RPM, SYSTEMCTL};
use crate::{process, state};
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const DIRECTORY: &str = "/run/uke-control-motion-upgrade";
const UNIT: &str = "uke-control-motion.service";
const UNIT_FILE: &str = "/usr/lib/systemd/system/uke-control-motion.service";

fn activity(state: &str) -> Option<bool> {
    match state {
        "active" => Some(true),
        "inactive" | "failed" => Some(false),
        _ => None,
    }
}

fn parse(data: &[u8], now: u64) -> Option<(Enabled, bool)> {
    let mut lines = std::str::from_utf8(data).ok()?.strip_suffix('\n')?.split('\n');
    let mut header = lines.next()?.split_ascii_whitespace();
    if header.next()? != "1" { return None; }
    let saved = header.next()?;
    if header.next().is_some() || saved.len() > 10 || !saved.bytes().all(|byte| byte.is_ascii_digit())
        || now.checked_sub(saved.parse().ok()?)? > MAX_AGE
    {
        return None;
    }
    let enabled = Enabled::parse(lines.next()?)?;
    let active = activity(lines.next()?)?;
    lines.next().is_none().then_some((enabled, active))
}

fn installed() -> Result<bool, String> {
    match fs::symlink_metadata(UNIT_FILE) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Ok(metadata) if metadata.is_file() => (),
        _ => return Err("Untrusted Motion service file".into()),
    }
    let (success, owners) = query(RPM, &["-qf", "--qf", "%{NAME}\n", UNIT_FILE])?;
    if !success || owners.is_empty() || !owners.lines().all(|name| name == "uke-control") {
        return Err("Motion service is not owned by Uke Control".into());
    }
    Ok(true)
}

fn read(journal: &Journal<'_>) -> Result<Option<(Enabled, bool)>, String> {
    let Some(data) = journal.read("unit", 256)? else { return Ok(None) };
    let mut entries = fs::read_dir(journal.path).map_err(|error| error.to_string())?;
    let only_record = entries.next().transpose().map_err(|error| error.to_string())?
        .is_some_and(|entry| entry.file_name() == "unit");
    if !only_record || entries.next().is_some() {
        return Err("Unexpected Motion journal contents".into());
    }
    parse(&data, epoch()?).map(Some).ok_or_else(|| "Invalid or expired Motion migration record".into())
}

fn save(journal: &Journal<'_>, upgrade: bool) -> Result<(), String> {
    if upgrade {
        if read(journal)?.is_some() { return Ok(()); }
    } else {
        match fs::symlink_metadata(journal.path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => (),
            _ => return Err("An existing Motion migration record requires recovery".into()),
        }
    }
    if !installed()? { return Ok(()); }
    let (_, enabled) = query(SYSTEMCTL, &["is-enabled", UNIT])?;
    let (_, active) = query(SYSTEMCTL, &["is-active", UNIT])?;
    let captured = epoch()?;
    let data = format!("1 {captured}\n{enabled}\n{active}\n");
    let (_, running) = parse(data.as_bytes(), captured).ok_or("Invalid Motion service state")?;
    DirBuilder::new().mode(0o700).create(journal.path).map_err(|error| error.to_string())?;
    journal.check_directory().map_err(|_| "Untrusted Motion migration directory")?;
    state::atomic_write(&journal.path.join("unit"), data.as_bytes())?;
    read(journal)?.ok_or("Missing Motion migration record")?;
    // The outgoing executable still owns the active hardware claim here.
    if running { systemctl(&["stop", UNIT])?; }
    Ok(())
}

fn reload() -> Result<(), String> {
    systemctl(&["daemon-reload"])?;
    let (status, _) = process::capture(
        Command::new("/usr/bin/busctl").args([
            "--system", "--timeout=5", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ReloadConfig",
        ]), Duration::from_secs(5), 4096,
    ).map_err(|error| error.to_string())?;
    if !status.success() { return Err("Cannot refresh system D-Bus policy".into()); }
    Ok(())
}

fn start_required(saved: Enabled, active: bool, current: Enabled, observed: impl FnOnce() -> Result<bool, String>) -> Result<bool, String> {
    if active && !saved.masked() && !current.masked() {
        return observed().map(|already_running| !already_running);
    }
    Ok(false)
}

fn restore(journal: &Journal<'_>, upgrade: bool) -> Result<(), String> {
    let present = installed()?;
    if upgrade && present { return Ok(()); }
    let record = read(journal)?;
    reload()?;
    let Some((saved, active)) = record else { return Ok(()) };
    if present {
        let (_, enabled) = query(SYSTEMCTL, &["is-enabled", UNIT])?;
        let current = Enabled::parse(&enabled).ok_or("Unknown Motion enablement")?;
        if start_required(saved, active, current, || {
            let (_, state) = query(SYSTEMCTL, &["is-active", UNIT])?;
            activity(&state).ok_or_else(|| "Unknown Motion runtime state".into())
        })? {
            systemctl(&["start", UNIT])?;
        }
    }
    fs::remove_file(journal.path.join("unit")).and_then(|()| fs::remove_dir(journal.path))
        .map_err(|err| err.to_string())
}

pub(super) fn run(arguments: &[OsString]) -> Result<(), String> {
    let action = arguments.first().and_then(|operation| operation.to_str()).ok_or("Invalid Motion migration operation")?;
    match (action, arguments) {
        ("supports", [_, _]) => return Ok(()),
        ("save" | "restore", [_, _]) => (),
        ("save-upgrade" | "restore-upgrade", [_, _, count]) if count.to_str().is_some_and(|value| {
            !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
        }) => (),
        _ => return Err("Unknown Motion migration operation".into()),
    }
    state::require_root()?;
    if !Path::new("/run/systemd/system").is_dir() { return Ok(()) }
    let journal = Journal { path: Path::new(DIRECTORY), owner: (0, 0) };
    match action {
        "save" => save(&journal, false),
        "save-upgrade" => save(&journal, true),
        "restore" => restore(&journal, false),
        _ => restore(&journal, true),
    }
}

#[cfg(test)]
mod tests;
