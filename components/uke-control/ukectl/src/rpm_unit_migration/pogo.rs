// SPDX-License-Identifier: MIT

use super::{query, systemctl, Enabled, Journal, RPM, SYSTEMCTL};
use crate::state;
use std::ffi::OsString;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const DIRECTORY: &str = "/run/uke-control-pogo-migration";
const SESSIONS: &str = "/run/user";
const AUTH: &str = "/usr/libexec/uke-pogo-auth";
const DESKTOP: &str = "/usr/libexec/uke-pogo-desktop";

#[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Scope {
    System,
    User(String),
}

impl Scope {
    fn parse(entry: &str) -> Option<Self> {
        if entry == "system" {
            return Some(Self::System);
        }
        let uid = entry.strip_prefix("user-")?;
        valid_uid(uid).then(|| Self::User(uid.to_owned()))
    }

    fn name(&self) -> String {
        match self {
            Self::System => "system".into(),
            Self::User(uid) => format!("user-{uid}"),
        }
    }

    fn live(&self) -> bool {
        match self {
            Self::System => true,
            Self::User(uid) => fs::metadata(Path::new(SESSIONS).join(uid).join("bus"))
                .is_ok_and(|metadata| metadata.file_type().is_socket()),
        }
    }

    fn command<T>(&self, args: &[&str], unit: bool, execute: impl FnOnce(&[&str]) -> T) -> T {
        let mut options = Vec::new();
        let machine;
        let name = match self {
            Self::System => "uke-pogo-auth.service",
            Self::User(uid) => {
                machine = format!("--machine={uid}@.host");
                options.extend(["--user", &machine]);
                "uke-pogo-desktop.service"
            }
        };
        options.extend_from_slice(args);
        if unit {
            options.push(name);
        }
        execute(&options)
    }

    fn value(&self, operation: &str) -> Result<String, String> {
        self.command(&[operation], true, |arguments| query(SYSTEMCTL, arguments)).map(|(_, value)| value)
    }
}

fn valid_uid(uid: &str) -> bool {
    !uid.is_empty() && uid.bytes().all(|byte| byte.is_ascii_digit()) && uid.parse::<u32>().is_ok()
}

#[derive(Debug, Eq, PartialEq)]
enum Activity {
    Running,
    Inactive,
    Stopping,
}

fn activity(value: &str) -> Option<Activity> {
    Some(match value {
        "active" | "activating" | "reloading" => Activity::Running,
        "inactive" | "failed" => Activity::Inactive,
        "deactivating" => Activity::Stopping,
        _ => return None,
    })
}

fn parse(data: &[u8]) -> Option<(Enabled, Activity)> {
    let text = std::str::from_utf8(data).ok()?.strip_suffix('\n')?;
    let (enabled, active) = text.split_once('\n')?;
    Some((Enabled::parse(enabled)?, activity(active)?))
}

fn known_owner(path: &str, legacy: &str) -> bool {
    query(RPM, &["-qf", "--qf", "%{NAME}\n", path]).is_ok_and(|(success, owners)| {
        success && !owners.is_empty() && owners.lines().all(|owner| owner == legacy || owner == "uke-control")
    })
}

fn private_record(path: &Path) -> Result<Vec<u8>, String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(|_| "Untrusted Pogo migration record")?;
    let attrs = file.metadata().map_err(|error| error.to_string())?;
    if !attrs.is_file() || attrs.nlink() != 1 || attrs.uid() != 0 || attrs.mode() & 0o7777 != 0o600 {
        return Err("Untrusted Pogo migration record".into());
    }
    let mut data = Vec::new();
    file.take(129).read_to_end(&mut data).map_err(|error| error.to_string())?;
    if data.len() > 128 {
        return Err("Oversized Pogo migration record".into());
    }
    Ok(data)
}

fn migration_dir() -> Journal<'static> {
    Journal { path: Path::new(DIRECTORY), owner: (0, 0) }
}

fn existing(dir: &Journal<'_>) -> Result<bool, String> {
    match dir.check_directory() {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Untrusted Pogo migration directory".into()),
    }
}

fn require_complete(dir: &Journal<'_>) -> Result<(), String> {
    if private_record(&dir.path.join("complete"))? != b"1\n" {
        return Err("Incomplete Pogo migration record".into());
    }
    Ok(())
}

fn sessions() -> Vec<Scope> {
    let Some(entries) = fs::read_dir(SESSIONS).ok() else { return Vec::new() };
    let mut scopes = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Some(uid) = entry.file_name().into_string().ok().filter(|name| valid_uid(name)) else { continue };
        let scope = Scope::User(uid);
        if scope.live() {
            scopes.push(scope);
        }
    }
    scopes.sort();
    scopes
}

fn save(dir: &Journal<'_>, upgrade: bool) -> Result<(), String> {
    if upgrade && existing(dir)? {
        return require_complete(dir);
    }
    let auth = known_owner(AUTH, "uke-pogo-auth");
    let desktop = known_owner(DESKTOP, "uke-pogo-desktop");
    if !auth && !desktop {
        return Ok(());
    }
    if existing(dir)? {
        return Err("An existing Pogo migration record requires recovery".into());
    }
    let mut scopes = Vec::new();
    if auth {
        scopes.push(Scope::System);
    }
    if desktop {
        scopes.extend(sessions());
    }
    let mut snapshot = Vec::new();
    for scope in scopes {
        let record = format!("{}\n{}\n", scope.value("is-enabled")?, scope.value("is-active")?);
        parse(record.as_bytes()).ok_or("Invalid Pogo unit state")?;
        snapshot.push((scope.name(), record));
    }
    DirBuilder::new().mode(0o700).create(dir.path).map_err(|error| error.to_string())?;
    dir.check_directory().map_err(|_| "Untrusted Pogo migration directory")?;
    for (name, record) in snapshot {
        state::atomic_write(&dir.path.join(name), record.as_bytes())?;
    }
    state::atomic_write(&dir.path.join("complete"), b"1\n")
}

fn restore_unit(
    saved: Enabled,
    active: Activity,
    current: Enabled,
    now: impl FnOnce() -> Result<Activity, String>,
    mut apply: impl FnMut(&[&str]) -> Result<(), String>,
) -> Result<(), String> {
    if saved.masked() || current.masked() {
        return Ok(());
    }
    match saved {
        Enabled::Enabled => apply(&["enable"])?,
        Enabled::EnabledRuntime => apply(&["enable", "--runtime"])?,
        _ => (),
    }
    if active == Activity::Running {
        match now()? {
            Activity::Running => apply(&["try-restart"])?,
            Activity::Inactive => apply(&["start"])?,
            Activity::Stopping => (),
        }
    }
    Ok(())
}

fn entries(path: &Path) -> Result<Vec<(Scope, PathBuf)>, String> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        if name == "complete" {
            continue;
        }
        let scope = name.to_str().and_then(Scope::parse).ok_or("Unknown Pogo migration target")?;
        entries.push((scope, entry.path()));
    }
    entries.sort_by(|(first, _), (last, _)| first.cmp(last));
    Ok(entries)
}

fn restore(dir: &Journal<'_>) -> Result<(), String> {
    if !existing(dir)? {
        return Ok(());
    }
    require_complete(dir)?;
    let snapshots = entries(dir.path)?;
    systemctl(&["daemon-reload"])?;
    for (scope, path) in snapshots {
        let record = private_record(&path)?;
        if scope.live() {
            if matches!(&scope, Scope::User(_)) {
                scope.command(&["daemon-reload"], false, systemctl)?;
            }
            let (enabled, active) = parse(&record).ok_or("Invalid Pogo migration record")?;
            let current = Enabled::parse(&scope.value("is-enabled")?).ok_or("Unknown Pogo enablement")?;
            restore_unit(enabled, active, current, || {
                activity(&scope.value("is-active")?).ok_or_else(|| "Unknown Pogo runtime state".into())
            }, |arguments| scope.command(arguments, true, systemctl))?;
        }
        fs::remove_file(path).map_err(|error| error.to_string())?;
    }
    fs::remove_file(dir.path.join("complete")).and_then(|()| fs::remove_dir(dir.path))
        .map_err(|error| error.to_string())
}

pub(super) fn run(arguments: &[OsString]) -> Result<(), String> {
    let operation = arguments.first().and_then(|operation| operation.to_str()).ok_or("Invalid Pogo migration operation")?;
    let count = match (operation, arguments) {
        ("supports", [_, _]) => return Ok(()),
        ("save" | "restore", [_, _]) => None,
        ("save-upgrade" | "restore-upgrade", [_, _, count]) => Some(count.to_str()
            .filter(|count| count.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|count| count.parse::<u32>().ok()).ok_or("Invalid Pogo RPM instance count")?),
        _ => return Err("Unknown Pogo migration operation".into()),
    };
    state::require_root()?;
    if count == Some(0) || !Path::new("/run/systemd/system").is_dir() {
        return Ok(());
    }
    let dir = migration_dir();
    match operation {
        "save" => save(&dir, false),
        "save-upgrade" => save(&dir, true),
        _ => restore(&dir),
    }
}

#[cfg(test)]
mod tests;
