// SPDX-License-Identifier: MIT

use super::{enabled, query, systemctl, transfer::active, Enabled, Journal, RPM, SYSTEMCTL};
use crate::state;
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

const DIRECTORY: &str = "/run/uke-rpm-migration";

struct Transfer {
    package: &'static str,
    record: &'static str,
    unit: &'static str,
}

fn transfer(name: &str) -> Option<Transfer> {
    let (package, record, unit) = match name {
        "legacy-bluetooth" => ("uke-bluetooth", "uke-boot-integration", "uke-bluetooth-address.service"),
        "legacy-touchscreen" => ("uke-touchscreen", "uke-boot-integration-touch", "uke-touchscreen.service"),
        _ => return None,
    };
    Some(Transfer { package, record, unit })
}

fn parse(data: &[u8]) -> Option<(Enabled, bool)> {
    let (enabled, active_state) = std::str::from_utf8(data).ok()?.strip_suffix('\n')?.split_once('\n')?;
    Some((Enabled::parse(enabled)?, active(active_state)?))
}

fn save(journal: &Journal<'_>, target: &Transfer) -> Result<(), String> {
    let (present, name) = query(RPM, &["-q", "--qf", "%{NAME}", target.package])?;
    if !present || name != target.package { return Ok(()); }
    let (_, preference) = enabled(target.unit, &mut |args| query(SYSTEMCTL, args))?;
    let (_, runtime) = query(SYSTEMCTL, &["is-active", target.unit])?;
    let record = format!("{preference}\n{runtime}\n");
    parse(record.as_bytes()).ok_or("Invalid legacy service state")?;
    match DirBuilder::new().mode(0o700).create(journal.path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error.to_string()),
    }
    journal.check_directory().map_err(|_| "Untrusted legacy migration directory")?;
    let path = journal.path.join(target.record);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => state::atomic_write(&path, record.as_bytes()),
        _ => Err("An existing legacy migration record requires recovery".into()),
    }
}

fn restore_preference(name: &str, saved: Enabled, running: bool, current: Enabled, mut apply: impl FnMut(&[&str]) -> Result<(), String>) -> Result<(), String> {
    if saved.masked() || current.masked() { return Ok(()); }
    apply(&["daemon-reload"])?;
    match saved {
        Enabled::Enabled => apply(&["enable", name])?,
        Enabled::EnabledRuntime => apply(&["enable", "--runtime", name])?,
        _ => (),
    }
    if running {
        apply(&["start", name])?;
    }
    Ok(())
}

fn restore(journal: &Journal<'_>, target: &Transfer) -> Result<(), String> {
    match journal.check_directory() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("Untrusted legacy migration directory".into()),
        Ok(()) => (),
    }
    let path = journal.path.join(target.record);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
        Ok(_) => (),
    }
    let Some(record) = journal.read(target.record, 128)? else { return Ok(()) };
    let (saved, running) = parse(&record).ok_or("Invalid legacy service migration record")?;
    let (current, _) = enabled(target.unit, &mut |args| query(SYSTEMCTL, args))?;
    restore_preference(target.unit, saved, running, current, systemctl)?;
    fs::remove_file(path).map_err(|error| error.to_string())
}

pub(super) fn run(arguments: &[OsString]) -> Result<(), String> {
    let [action, target] = arguments else { return Err("Invalid legacy migration arguments".into()) };
    let target = target.to_str().and_then(transfer).ok_or("Unknown legacy migration target")?;
    let operation: fn(&Journal<'_>, &Transfer) -> Result<(), String> = match action.to_str() {
        Some("supports") => return Ok(()),
        Some("save") => save,
        Some("restore") => restore,
        _ => return Err("Unknown legacy migration operation".into()),
    };
    state::require_root()?;
    if !Path::new("/run/systemd/system").is_dir() { return Ok(()); }
    operation(&Journal { path: Path::new(DIRECTORY), owner: (0, 0) }, &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_exact_legacy_bluetooth_and_touchscreen_targets_and_record_shape() {
        let bluetooth = transfer("legacy-bluetooth").unwrap();
        assert_eq!((bluetooth.package, bluetooth.record, bluetooth.unit),
            ("uke-bluetooth", "uke-boot-integration", "uke-bluetooth-address.service"));
        let touchscreen = transfer("legacy-touchscreen").unwrap();
        assert_eq!((touchscreen.package, touchscreen.record, touchscreen.unit),
            ("uke-touchscreen", "uke-boot-integration-touch", "uke-touchscreen.service"));
        assert!(transfer("legacy-iio").is_none());
        assert_eq!(parse(b"enabled-runtime\nactive\n"), Some((Enabled::EnabledRuntime, true)));
        assert_eq!(parse(b"static\ndeactivating\n"), Some((Enabled::Static, false)));
        for record in ["enabled\nactive", "enabled\nactive\nforeign\n", "transient\nactive\n", "indirect\nunknown\n"] {
            assert!(parse(record.as_bytes()).is_none(), "{record:?}");
        }
    }

    #[test]
    fn legacy_runtime_enablement_precedes_activation_and_either_mask_wins() {
        let target = transfer("legacy-bluetooth").unwrap();
        let mut calls = Vec::new();
        restore_preference(target.unit, Enabled::EnabledRuntime, true, Enabled::Disabled, |args| {
            calls.push(args.join(" "));
            Ok(())
        }).unwrap();
        assert_eq!(calls, ["daemon-reload", "enable --runtime uke-bluetooth-address.service", "start uke-bluetooth-address.service"]);
        for (saved, current) in [(Enabled::MaskedRuntime, Enabled::Disabled), (Enabled::Enabled, Enabled::Masked)] {
            restore_preference(target.unit, saved, true, current, |_| panic!("unexpected mutation")).unwrap();
        }
    }
}
