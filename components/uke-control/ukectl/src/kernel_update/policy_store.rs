// SPDX-License-Identifier: MIT
// Preserve automatic policy migration, recovery and rollback preference files.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::fs::{File, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use crate::install_profile::stored::{bounded_read, lock_file, Directory};

use super::policy::Rollback;

const GLOBAL: &CStr = c"kernel-update.conf";
const USERDATA: &CStr = c"userdata-update.conf";
const MARKER: &CStr = c"automatic-policy-v1";
const ROLLBACK: &CStr = c"rollback.conf";
const CRITICAL: &CStr = c"critical-health";
const RUNTIME_BOOT: &CStr = c"runtime-rollback.boot";
const PREPARED: &[u8] = b"format=1\nphase=prepared\n";
const COMPLETE: &[u8] = b"format=1\nphase=complete\n";
const RETAINED: &[u8] = b"format=1\nphase=retained\n";
const LEGACY: &[u8] = b"automatic=0\n";
const ENABLED: &[u8] = b"automatic=1\n";
const USERDATA_ENABLED: &[u8] = b"automatic=1\nvrr_min_hz=0\n";

fn read_file(file: &File) -> io::Result<Vec<u8>> {
    let size = file.metadata()?.len();
    if size == 0 || size > 4096 {
        return Err(io::Error::other("Automatic policy exceeds bounded text size"));
    }
    let bytes = bounded_read(file, 4096)?;
    if bytes.len() as u64 != size {
        return Err(io::Error::other("Automatic policy changed during read"));
    }
    Ok(bytes)
}

fn read(directory: &Directory, name: &CStr) -> io::Result<Option<Vec<u8>>> {
    directory.optional_file(name, libc::O_RDONLY)?.map(|file| read_file(&file)).transpose()
}

fn required(directory: &Directory, name: &CStr) -> io::Result<Vec<u8>> {
    read(directory, name)?.ok_or_else(|| io::Error::other("Required automatic policy file is missing"))
}

pub(super) fn vrr(directory: &Directory) -> io::Result<bool> {
    Ok(userdata_settings(directory)?.1)
}

fn userdata_settings(directory: &Directory) -> io::Result<(bool, bool)> {
    let bytes = required(directory, USERDATA)?;
    if bytes == LEGACY {
        return Ok((false, false));
    }
    let values = fields(&bytes, false)?;
    let automatic = values.get(b"automatic".as_slice()).copied();
    let vrr = values.get(b"vrr_min_hz".as_slice()).copied();
    if values.len() != 2 || !matches!(automatic, Some(b"0" | b"1")) || !matches!(vrr, Some(b"0" | b"30")) {
        return Err(io::Error::other("Invalid userdata update policy"));
    }
    Ok((automatic == Some(b"1"), vrr == Some(b"30")))
}

pub(super) fn automatic(config: &Directory, state: &Directory, profile: crate::install_profile::Profile) -> io::Result<bool> {
    use crate::install_profile::Profile::Userdata;
    if profile == Userdata && !ready(state)? {
        return Ok(false);
    }
    let global = required(config, GLOBAL)?;
    let values = fields(&global, true)?;
    let enabled = match (values.len(), values.get(b"automatic".as_slice()).copied()) {
        (1, Some(b"1")) => true,
        (1, Some(b"0")) => false,
        _ => return Err(io::Error::other("Invalid global automatic update policy")),
    };
    let allowed = if profile == Userdata { userdata_settings(config)?.0 } else { true };
    Ok(enabled && allowed)
}

fn replace(directory: &Directory, name: &CStr, expected: Option<&[u8]>, value: &[u8]) -> io::Result<()> {
    let existing = directory.optional_file(name, libc::O_RDONLY)?;
    let current = existing.as_ref().map(read_file).transpose()?;
    if current.as_deref() == Some(value) {
        return Ok(());
    }
    if current.as_deref() != expected {
        return Err(io::Error::other("Automatic policy changed during migration"));
    }
    let mode = existing.as_ref().map(File::metadata).transpose()?.map_or(0o600, |metadata| metadata.mode() & 0o777);
    let mut legacy_name = name.to_bytes().to_vec();
    legacy_name.extend_from_slice(b".automatic-policy.new");
    let legacy_name = CString::new(legacy_name).map_err(io::Error::other)?;
    if let Some(previous) = read(directory, &legacy_name)? {
        if previous != value {
            return Err(io::Error::other("Unrecognized pending automatic policy write"));
        }
        if unsafe { libc::unlinkat(directory.raw_fd(), legacy_name.as_ptr(), 0) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let pending = directory.temporary(".uke-policy-")?;
    pending.file().set_permissions(Permissions::from_mode(mode))?;
    pending.file().write_all(value)?;
    pending.commit(name, || {
        if read(directory, name)?.as_deref() != expected {
            return Err(io::Error::other("Automatic policy changed before commit"));
        }
        Ok(())
    })?;
    if read(directory, name)?.as_deref() != Some(value) {
        return Err(io::Error::other("Automatic policy readback differs"));
    }
    Ok(())
}

pub(crate) fn read_rollback(directory: &Directory) -> io::Result<Rollback> {
    parse_rollback(read(directory, ROLLBACK)?.as_deref())
}

fn parse_rollback(value: Option<&[u8]>) -> io::Result<Rollback> {
    let value = value.map(|raw| std::str::from_utf8(raw).unwrap_or_default());
    Rollback::saved(value).map_err(io::Error::other)
}

pub(crate) fn set_rollback(directory: &Directory, mode: Rollback) -> io::Result<()> {
    let lock = directory.file(c"rollback.lock", libc::O_RDWR | libc::O_CREAT)?;
    lock_file(&lock, false).map_err(|_| io::Error::other("Another rollback policy change is active"))?;
    let before = read(directory, ROLLBACK)?;
    parse_rollback(before.as_deref())?;
    replace(directory, ROLLBACK, before.as_deref(), format!("mode={}\n", mode.name()).as_bytes())?;
    if read_rollback(directory)? != mode {
        return Err(io::Error::other("Rollback policy readback differs"));
    }
    Ok(())
}

pub(crate) fn rollback_report(setting: Option<Rollback>) -> Result<String, String> {
    if setting.is_some() && unsafe { libc::geteuid() } != 0 {
        return Err("Root privileges are required".into());
    }
    let mode = match Directory::open(Path::new("/etc/senemos"), false) {
        Ok(config) => {
            if let Some(setting) = setting {
                set_rollback(&config, setting).map_err(|error| error.to_string())?;
            }
            read_rollback(&config).map_err(|error| error.to_string())?
        }
        Err(error) if setting.is_none() && error.kind() == io::ErrorKind::NotFound => Rollback::Enforced,
        Err(error) => return Err(error.to_string()),
    };
    Ok(rollback_json(mode))
}

fn rollback_json(mode: Rollback) -> String {
    let enabled = mode != Rollback::Off;
    let enforced = mode == Rollback::Enforced;
    format!(concat!(
        "{{\"schema_version\":1,\"rollback_mode\":\"{}\",\"automatic_fallback\":{},",
        "\"critical_fallback\":{},\"ordinary_failure_fallback\":{},\"health_observation\":true,",
        "\"automatic_acceptance\":{},\"default_mode\":\"enforced\"}}\n"
    ), mode.name(), enabled, enabled, enforced, enabled)
}

fn critical_record(state: &Directory, release: &str, boot: &str) -> io::Result<String> {
    let record = state.file(c"userdata.state", libc::O_RDONLY)?;
    let record = bounded_read(&record, 8191)?;
    super::record::Record::decode(&record)?;
    let digest = crate::sha256::sha256(&record).map_err(io::Error::other)?;
    super::health::rejection(release, boot, &digest).ok_or_else(|| io::Error::other("Invalid critical-health identity"))
}

pub(super) fn record_critical(state: &Directory, release: &str, boot: &str) -> io::Result<()> {
    let previous = read(state, CRITICAL)?;
    replace(state, CRITICAL, previous.as_deref(), critical_record(state, release, boot)?.as_bytes())
}

pub(super) fn critical_active(state: &Directory, release: &str, boot: &str) -> io::Result<bool> {
    let Some(marker) = read(state, CRITICAL)? else { return Ok(false) };
    Ok(marker == critical_record(state, release, boot)?.as_bytes())
}

pub(super) fn retain_runtime_pair(state: &Directory, prior: &super::record::Record, boot: &str) -> io::Result<()> {
    use super::transaction::Phase;
    if !crate::boot_notice::valid_boot_id(boot) || prior.staged_boot.as_deref() == Some(boot)
        || !matches!(prior.policy.phase, Phase::Trial | Phase::CurrentSlotTrial)
    {
        return Err(io::Error::other("Invalid retained trial boot identity"));
    }
    prior.save(state, c"runtime-rollback.state")?;
    let previous = read(state, RUNTIME_BOOT)?;
    replace(state, RUNTIME_BOOT, previous.as_deref(), format!("{boot}\n").as_bytes())
}

pub(super) fn runtime_pair(state: &Directory, boot: &str) -> io::Result<Option<super::record::Record>> {
    if !crate::boot_notice::valid_boot_id(boot) {
        return Err(io::Error::other("Invalid retained trial boot identity"));
    }
    if read(state, RUNTIME_BOOT)?.as_deref() != Some(format!("{boot}\n").as_bytes()) {
        return Ok(None);
    }
    super::record::Record::load(state, c"runtime-rollback.state")
}

pub(super) fn fields(text: &[u8], comments: bool) -> io::Result<BTreeMap<&[u8], &[u8]>> {
    if text.len() >= 8192 {
        return Err(io::Error::other("Oversized update manifest"));
    }
    let mut result = BTreeMap::new();
    for raw in text.split_inclusive(|&byte| byte == b'\n') {
        let row = raw.strip_suffix(b"\n").unwrap_or(raw);
        if comments && (row.is_empty() || row.starts_with(b"#")) {
            continue;
        }
        let equals = row.iter().position(|&byte| byte == b'=').filter(|&index| index != 0 && index + 1 < row.len())
            .ok_or_else(|| io::Error::other("Malformed update manifest"))?;
        if result.insert(&row[..equals], &row[equals + 1..]).is_some() {
            return Err(io::Error::other("Duplicate manifest field"));
        }
    }
    Ok(result)
}

fn marker(state: &Directory) -> io::Result<Option<Vec<u8>>> {
    let phase = read(state, MARKER)?;
    if !matches!(phase.as_deref(), None | Some(PREPARED | COMPLETE | RETAINED)) {
        return Err(io::Error::other("Unknown automatic policy migration state"));
    }
    Ok(phase)
}

pub(crate) fn ready(state: &Directory) -> io::Result<bool> {
    Ok(marker(state)?.as_deref() != Some(PREPARED))
}

pub(crate) fn enable_seamless(config: &Directory, state: &Directory) -> io::Result<bool> {
    let _lock = state.lock(false).map_err(|_| io::Error::other("Another kernel update or policy migration is active"))?;
    let before_global = required(config, GLOBAL)?;
    let before_profile = required(config, USERDATA)?;
    let before_marker = marker(state)?;

    let global = fields(&before_global, true)?;
    let profile = fields(&before_profile, false)?;
    let automatic = b"automatic".as_slice();
    let enabled_flag = |flag: Option<&&[u8]>| matches!(flag.copied(), Some(b"0" | b"1"));
    if global.len() != 1 || !enabled_flag(global.get(automatic)) {
        return Err(io::Error::other("Unrecognized global seamless policy"));
    }
    let vrr = profile.get(b"vrr_min_hz".as_slice()).copied();
    if !(1..=2).contains(&profile.len()) || !enabled_flag(profile.get(automatic))
        || (profile.len() == 2 && !matches!(vrr, Some(b"0" | b"30")))
    {
        return Err(io::Error::other("Unrecognized userdata seamless policy"));
    }
    let next_profile = match (profile[automatic], vrr) {
        (b"1", Some(_)) => before_profile.as_slice(),
        (_, Some(b"30")) => b"automatic=1\nvrr_min_hz=30\n",
        _ => USERDATA_ENABLED,
    };
    let next_global = if global[automatic] == b"1" { &before_global } else { ENABLED };
    replace(config, USERDATA, Some(&before_profile), next_profile)?;
    replace(config, GLOBAL, Some(&before_global), next_global)?;
    let retire = before_marker.as_deref().is_some_and(|phase| phase != COMPLETE);
    if retire {
        replace(state, MARKER, before_marker.as_deref(), COMPLETE)?;
    }
    Ok(before_global != next_global || before_profile != next_profile || retire)
}

pub(crate) fn migrate(config: &Directory, state: &Directory) -> io::Result<bool> {
    migrate_with(config, state, replace)
}

fn migrate_with(
    config: &Directory,
    state: &Directory,
    mut commit: impl FnMut(&Directory, &CStr, Option<&[u8]>, &[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    let _lock = state.lock(false).map_err(|_| io::Error::other("Another kernel update or policy migration is active"))?;
    let resume = match marker(state)?.as_deref() {
        Some(PREPARED) => true,
        Some(_) => return Ok(false),
        None => false,
    };
    let before_global = required(config, GLOBAL)?;
    let before_profile = required(config, USERDATA)?;
    if !resume && (before_global != LEGACY || before_profile != LEGACY) {
        commit(state, MARKER, None, RETAINED)?;
        return Ok(false);
    }
    if !matches!(before_global.as_slice(), LEGACY | ENABLED) || !matches!(before_profile.as_slice(), LEGACY | USERDATA_ENABLED) {
        return Err(io::Error::other("Legacy automatic policy changed during recovery"));
    }
    for backup in [c"global-policy.before-v1", c"userdata-policy.before-v1"] {
        match read(state, backup)?.as_deref() {
            Some(LEGACY) => {}
            Some(_) => return Err(io::Error::other("Automatic policy backup differs")),
            None if resume => return Err(io::Error::other("Automatic policy recovery backup missing")),
            None => commit(state, backup, None, LEGACY)?,
        }
    }
    if !resume {
        commit(state, MARKER, None, PREPARED)?;
    }
    commit(config, USERDATA, Some(&before_profile), USERDATA_ENABLED)?;
    commit(config, GLOBAL, Some(&before_global), ENABLED)?;
    commit(state, MARKER, Some(PREPARED), COMPLETE)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn binds_critical_marker_to_exact_boot_release_and_protected_record() {
        use super::super::{record::Record, transaction::{Phase, Slot, Update}};
        use crate::install_profile::Profile;
        let scratch = Scratch::new();
        let state = scratch.directory();
        let first = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
        let second = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
        let release = "7.3.6-48-unstable";
        assert!(!critical_active(&state, release, first).unwrap());
        let mut record = Record {
            policy: Update {
                profile: Profile::Userdata, good: Slot::A, good_release: release.into(),
                phase: Phase::Stable, candidate: None, failed: None,
            },
            good_image: "a".repeat(64), candidate_image: None, staged_boot: None, approved: true,
        };
        record.save(&state, c"userdata.state").unwrap();
        record_critical(&state, release, first).unwrap();
        assert!(critical_active(&state, release, first).unwrap());
        assert!(!critical_active(&state, release, second).unwrap());
        assert!(!critical_active(&state, "7.3.6-47-unstable", first).unwrap());
        record.good_image = "b".repeat(64);
        record.save(&state, c"userdata.state").unwrap();
        assert!(!critical_active(&state, release, first).unwrap());
        assert!(runtime_pair(&state, first).unwrap().is_none());
        let next = "7.3.6-49-unstable";
        record.policy.stage(Slot::A, release, next, false).unwrap();
        record.policy.verified().unwrap();
        record.policy.arm().unwrap();
        record.candidate_image = Some("c".repeat(64));
        record.staged_boot = Some(second.to_owned());
        assert!(retain_runtime_pair(&state, &record, second).is_err());
        retain_runtime_pair(&state, &record, first).unwrap();
        assert_eq!(runtime_pair(&state, first).unwrap(), Some(record));
        assert!(runtime_pair(&state, second).unwrap().is_none());
    }

    #[test]
    fn requires_both_userdata_switches_and_waits_on_policy_recovery() {
        use crate::install_profile::Profile::{Linux, Userdata};
        let config = Scratch::new();
        let state = Scratch::new();
        let (config, state) = (config.directory(), state.directory());
        replace(&config, GLOBAL, None, ENABLED).unwrap();
        replace(&config, USERDATA, None, LEGACY).unwrap();
        assert!(automatic(&config, &state, Linux).unwrap());
        assert!(!automatic(&config, &state, Userdata).unwrap());
        replace(&config, USERDATA, Some(LEGACY), USERDATA_ENABLED).unwrap();
        assert!(automatic(&config, &state, Userdata).unwrap());
        replace(&state, MARKER, None, PREPARED).unwrap();
        assert!(!automatic(&config, &state, Userdata).unwrap());
        assert!(automatic(&config, &state, Linux).unwrap());
        replace(&state, MARKER, Some(PREPARED), COMPLETE).unwrap();
        replace(&config, USERDATA, Some(USERDATA_ENABLED), ENABLED).unwrap();
        assert!(automatic(&config, &state, Userdata).is_err());
    }

    #[test]
    fn preserves_rollback_status_capabilities_in_all_three_modes() {
        let expected = |mode, automatic, ordinary| format!(
            r#"{{"schema_version":1,"rollback_mode":"{mode}","automatic_fallback":{automatic},"critical_fallback":{automatic},"ordinary_failure_fallback":{ordinary},"health_observation":true,"automatic_acceptance":{automatic},"default_mode":"enforced"}}"#
        ) + "\n";
        assert_eq!(rollback_json(Rollback::Enforced), expected("enforced", true, true));
        assert_eq!(rollback_json(Rollback::Permissive), expected("permissive", true, false));
        assert_eq!(rollback_json(Rollback::Off), expected("off", false, false));
    }

    #[test]
    fn resumes_one_time_automatic_policy_after_durable_interruption() {
        let config = Scratch::new();
        let state = Scratch::new();
        let (config, state) = (config.directory(), state.directory());
        for name in [GLOBAL, USERDATA] {
            replace(&config, name, None, LEGACY).unwrap();
        }
        let failed_once = migrate_with(&config, &state, |dir, name, expected, value| {
            if name == GLOBAL {
                Err(io::Error::other("synthetic interruption"))
            } else {
                replace(dir, name, expected, value)
            }
        });
        assert!(failed_once.is_err());
        assert!(!ready(&state).unwrap());
        assert_eq!(required(&config, USERDATA).unwrap(), USERDATA_ENABLED);
        assert_eq!(required(&config, GLOBAL).unwrap(), LEGACY);
        assert!(migrate(&config, &state).unwrap());
        assert!(ready(&state).unwrap());
        assert_eq!(required(&config, GLOBAL).unwrap(), ENABLED);
        assert!(!migrate(&config, &state).unwrap());
    }

    #[test]
    fn seamless_reinstalls_keep_rollback_inode_and_refuse_unsafe_policy_names() {
        let config = Scratch::new();
        let state = Scratch::new();
        let path = &config.0;
        let (config, state) = (config.directory(), state.directory());
        replace(&config, GLOBAL, None, b"# user policy\nautomatic=0\n").unwrap();
        replace(&config, USERDATA, None, b"automatic=0\nvrr_min_hz=30\n").unwrap();
        assert_eq!(read_rollback(&config).unwrap(), Rollback::Enforced);
        set_rollback(&config, Rollback::Off).unwrap();
        let before = fs::metadata(path.join("rollback.conf")).unwrap();
        assert!(enable_seamless(&config, &state).unwrap());
        assert!(!enable_seamless(&config, &state).unwrap());
        assert_eq!(read_rollback(&config).unwrap(), Rollback::Off);
        assert_eq!(required(&config, USERDATA).unwrap(), b"automatic=1\nvrr_min_hz=30\n");
        assert_eq!(fs::metadata(path.join("rollback.conf")).unwrap().ino(), before.ino());

        replace(&config, GLOBAL, Some(ENABLED), b"# \xff\nautomatic=1\n").unwrap();
        assert!(!enable_seamless(&config, &state).unwrap());
        assert_eq!(required(&config, GLOBAL).unwrap(), b"# \xff\nautomatic=1\n");
        fs::remove_file(path.join("kernel-update.conf")).unwrap();
        symlink("userdata-update.conf", path.join("kernel-update.conf")).unwrap();
        assert!(enable_seamless(&config, &state).is_err());
    }
}
