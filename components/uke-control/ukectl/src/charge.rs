// SPDX-License-Identifier: MIT

use crate::{boot, charge_thresholds::validate as validate_thresholds, overview, process, state};
use serde_json::{json, Value};
use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const HELPER: &str = "/usr/libexec/uke-charge-control";
const UNIT: &str = "uke-charge-automatic.service";
pub(crate) const THRESHOLD_BANDS: [(&str, u32, u32); 4] = [
    ("hold60-70", 60, 70), ("hold70-80", 70, 80),
    ("hold80-90", 80, 90), ("hold90-100", 90, 100),
];
const QUALIFIED_MODES: &[&str] = &[
    "charge80", "slow", "automatic", "profile-restore",
    "enable-cap80", "apply-cap80", "apply-cap80-online",
];
type Report = (u8, Vec<u8>);

fn helper_ready() -> Result<(), String> {
    if !matches!(fs::symlink_metadata(HELPER), Ok(metadata)
        if metadata.is_file() && metadata.uid() == 0 && metadata.mode() & 0o022 == 0) {
        return Err("Install the reviewed uke-charge-control backend".into());
    }
    Ok(())
}

fn execute(program: &str, args: &[&OsStr], seconds: u64, limit: usize) -> Report {
    process::report(Command::new(program).args(args), Duration::from_secs(seconds), limit)
}

fn helper(operation: &str, seconds: u64) -> Report {
    execute(HELPER, &[OsStr::new(operation)], seconds, 65_536)
}

pub fn query(operation: &str) -> Result<(u8, Vec<u8>), String> {
    if !matches!(operation, "status" | "admission" | "protocols" | "protocol-inspect" | "protocol-mi-fc2" | "capabilities"
        | "settings" | "protection" | "protection-status") {
        return Err("Unsupported charge-control query".into());
    }
    helper_ready()?;
    Ok(helper(operation, 10))
}

pub(crate) fn thresholds() -> Result<Vec<PathBuf>, String> {
    let mut candidates = Vec::new();
    let providers = match fs::read_dir("/sys/class/power_supply") {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(candidates),
        Err(error) => return Err(error.to_string()),
        Ok(providers) => providers,
    };
    for provider in providers {
        let attribute = provider.map_err(|error| error.to_string())?.path().join("charge_control_end_threshold");
        if attribute.try_exists().map_err(|error| error.to_string())? { candidates.push(attribute); }
    }
    Ok(candidates)
}

pub fn status() -> Result<Value, String> {
    if !matches!(fs::symlink_metadata(HELPER), Err(error) if error.kind() == ErrorKind::NotFound) {
        let (code, bytes) = query("status")?;
        if code != 0 {
            return Err(format!("Charge-control status unavailable:\n{}", String::from_utf8_lossy(&bytes)));
        }
        return overview::parse(&bytes);
    }
    let thresholds: Vec<_> = thresholds()?.into_iter().map(|path| {
        let bytes = state::read_bounded(&path, 64).unwrap_or_else(|_| b"unavailable\n".to_vec());
        json!({"path": path.to_string_lossy(), "value": String::from_utf8_lossy(&bytes)})
    }).collect();
    Ok(json!({"schema": "org.uke.control.charge.v1", "available": !thresholds.is_empty(), "thresholds": thresholds}))
}

fn charge_record(path: &Path) -> Result<Vec<u8>, String> {
    let file = match state::open_private(path, 0o777) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Cannot read saved charge intent".into()),
        Ok(file) => file,
    };
    let size = file.metadata().map_err(|_| "Untrusted saved charge policy")?.len();
    if !(1..=256).contains(&size) {
        return Err("Untrusted saved charge policy".into());
    }
    let mut record = Vec::new();
    file.take(257).read_to_end(&mut record).map_err(|_| "Incomplete saved charge policy")?;
    if record.len() as u64 != size {
        return Err("Incomplete saved charge policy".into());
    }
    Ok(record)
}

fn standard_intent(percent: u64) -> String {
    format!("format=1\nprovider=standard_threshold\nrequested={percent}\n")
}

fn qualified_intent(mode: &str) -> String {
    format!("format=1\nprovider=qualified\nrequested={mode}\n")
}

fn known_qualified_intent(mode: &str) -> bool {
    if QUALIFIED_MODES.contains(&mode) || THRESHOLD_BANDS.iter().any(|band| band.0 == mode) {
        return true;
    }
    let Some((start, end)) = mode.strip_prefix("thresholds:").and_then(|pair| pair.split_once(':')) else {
        return false;
    };
    validate_thresholds(start, end).is_ok_and(|(start, end)| mode == format!("thresholds:{start}:{end}"))
}

fn restore_legacy(intent: &[u8], standard: &str) -> Result<bool, String> {
    if intent.is_empty() || intent == standard.as_bytes() {
        return Ok(true);
    }
    if std::str::from_utf8(intent).ok()
        .and_then(|record| record.strip_prefix("format=1\nprovider=qualified\nrequested="))
        .and_then(|record| record.strip_suffix('\n'))
        .is_some_and(known_qualified_intent) {
        return Ok(false);
    }
    Err("Saved charge intent is unknown or differs from the legacy limit; restoration refused".into())
}

fn saved_limit(value: &[u8]) -> Result<u64, String> {
    let digits = value.strip_suffix(b"\n").unwrap_or(value);
    let percent = state::decimal(std::str::from_utf8(digits).map_err(|_| "Expected an unsigned integer")?)?;
    if !(1..=100).contains(&percent) {
        return Err("Invalid saved charge limit".into());
    }
    Ok(percent)
}

fn remember_qualified(directory: &Path, mode: &str) -> Result<(), String> {
    if !known_qualified_intent(mode) {
        return Err("Unsupported qualified charge intent".into());
    }
    let limit = directory.join("charge-limit");
    let previous = charge_record(&limit)?;
    if !previous.is_empty() {
        saved_limit(&previous)?;
        state::atomic_write(&directory.join("charge-limit.retired"), &previous)?;
    }
    // Persist the requested intent before calling the backend. It carries no hardware outcome.
    state::atomic_write(&directory.join("charge-intent"), qualified_intent(mode).as_bytes())?;
    if !previous.is_empty() {
        fs::remove_file(limit).map_err(|_| "Cannot retire legacy charge persistence")?;
        OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(directory).and_then(|file| file.sync_all()).map_err(|_| "Cannot sync charge persistence migration")?;
    }
    Ok(())
}

fn set_standard(directory: &Path, percent: u64) -> Result<(), String> {
    let candidates = thresholds()?;
    let [attribute] = candidates.as_slice() else {
        return Err("A unique standard charge threshold is required; no raw firmware writes are supported".into());
    };
    let writable = "Charge threshold is not writable";
    let mut file = OpenOptions::new().write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(attribute).map_err(|_| writable)?;
    let mut format = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // fstatfs validates that the descriptor came from the standard sysfs provider.
    if unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
        || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
    {
        return Err(writable.into());
    }
    file.write_all(percent.to_string().as_bytes()).map_err(|_| "Write failed")?;
    let readback = format!("{percent}\n");
    if !matches!(state::read_bounded(attribute, 64), Ok(bytes) if bytes == readback.as_bytes()) {
        return Err("Driver did not confirm the requested threshold".into());
    }
    state::atomic_write(&directory.join("charge-limit"), readback.as_bytes())?;
    state::atomic_write(&directory.join("charge-intent"), standard_intent(percent).as_bytes())?;
    Ok(())
}

pub(crate) fn restore_startup(directory: &Path) -> Result<&'static str, String> {
    let _lock = state::lock(directory, false)?;
    let limit = directory.join("charge-limit");
    if !limit.try_exists().map_err(|error| error.to_string())? {
        return Ok("not_configured");
    }
    let percent = saved_limit(&charge_record(&limit)?)?;
    if !restore_legacy(&charge_record(&directory.join("charge-intent"))?, &standard_intent(percent))? {
        return Ok("superseded_by_qualified_intent");
    }
    set_standard(directory, percent)?;
    Ok("restored")
}

pub fn set_limit(value: &str) -> Result<Report, String> {
    let percent = state::decimal(value).ok().filter(|percent| (1..=100).contains(percent))
        .ok_or("Charge limit must be 1..100 percent")?;
    if percent == 80 {
        return request("charge80");
    }
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    set_standard(directory, percent)?;
    Ok((0, status()?.to_string().into_bytes()))
}

fn refused(reason: &str) -> Report {
    (69, json!({"kind": "uke_charge_control_request", "applied": false, "effective": null, "reason": reason,
        "physical_charge_stopped": null}).to_string().into_bytes())
}

fn admission((code, bytes): Report, field: &str) -> bool {
    code == 0 && !bytes.contains(&0) && overview::parse(&bytes).is_ok_and(|result|
        result["kind"] == "uke_charge_control_admission" && result[field] == true)
}

fn request_threshold_pair(start: u32, end: u32, intent: &str) -> Result<Report, String> {
    state::require_root()?;
    boot::require_board()?;
    helper_ready()?;
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    if !admission(helper("admission", 10), "threshold_admission_ready") {
        return Ok(refused("charge_control_admission_not_ready"));
    }
    remember_qualified(directory, intent)?;
    let start = start.to_string();
    let end = end.to_string();
    Ok(execute(HELPER, &["pair", &start, &end].map(OsStr::new), 35, 65_536))
}

pub fn set_thresholds(start: &str, end: &str) -> Result<Report, String> {
    let (start, end) = validate_thresholds(start, end)?;
    request_threshold_pair(start, end, &format!("thresholds:{start}:{end}"))
}

pub fn set_night_mode(mode: &OsStr) -> Result<Report, String> {
    if !matches!(mode.to_str(), Some("on" | "off")) {
        return Err("Expected night mode on or off".into());
    }
    state::require_root()?;
    boot::require_board()?;
    helper_ready()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    Ok(execute(HELPER, &[OsStr::new("night"), mode], 15, 65_536))
}

pub fn night_schedule_status() -> Value {
    crate::charge_night::status()
}

pub fn configure_night_schedule(mode: &OsStr, wake: Option<&OsStr>) -> Result<Report, String> {
    crate::charge_night::configure(mode, wake)
}

pub fn request(mode: &str) -> Result<Report, String> {
    if let Some(&(_, start, end)) = THRESHOLD_BANDS.iter().find(|band| band.0 == mode) {
        return request_threshold_pair(start, end, mode);
    }
    state::require_root()?;
    boot::require_board()?;
    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    helper_ready()?;
    match mode {
        "firmware" => return Ok(refused("firmware_factory_restore_not_qualified")),
        "temporary-full" => return Ok(refused("temporary_full_autonomous_return_unqualified")),
        _ => remember_qualified(directory, mode)?,
    }
    Ok(match mode {
        "charge80" => helper("cap80", 35),
        "enable-cap80" | "apply-cap80" | "apply-cap80-online" => helper(mode, 12),
        "slow" | "automatic" | "profile-restore" => {
            let field = if mode == "automatic" { "automatic_admission_ready" } else { "profile_qualified" };
            if !admission(helper("admission", 10), field) {
                return Ok(refused("charge_control_admission_not_ready"));
            }
            let systemctl = "/usr/bin/systemctl";
            if mode != "automatic" {
                if execute(systemctl, &["stop", UNIT].map(OsStr::new), 40, 65_536).0 != 0 {
                    return Ok(refused("automatic_policy_stop_failed"));
                }
                return Ok(helper(mode, 35));
            }
            if execute(systemctl, &["start", UNIT].map(OsStr::new), 15, 65_536).0 != 0 {
                return Ok(refused("automatic_policy_start_failed"));
            }
            let (code, state) = execute(systemctl,
                &["show", "--property=ActiveState", "--property=SubState", UNIT].map(OsStr::new), 5, 4096);
            if code != 0 || !matches!(&state[..], b"ActiveState=active\nSubState=running\n" | b"SubState=running\nActiveState=active\n") {
                return Ok(refused("automatic_policy_not_running"));
            }
            (0, json!({"kind": "uke_charge_control_request", "requested": "automatic", "service_active": true,
                "applied": null, "effective": null, "physical_charge_stopped": null}).to_string().into_bytes())
        }
        _ => return Err("Unknown charge mode".into()),
    })
}

pub fn enable_moisture() -> Result<Report, String> {
    helper_ready()?;
    Ok(helper("moisture-enable", 20))
}

pub fn review(path: &OsStr) -> Result<Report, String> {
    state::require_root()?;
    boot::require_board()?;
    let _lock = state::lock(Path::new(state::DIRECTORY), false)?;
    helper_ready()?;
    if !Path::new(path).is_absolute() || path.as_bytes().len() > 4096 {
        return Err("Review file must use an absolute path".into());
    }
    Ok(execute(HELPER, &[OsStr::new("identity-review"), path], 10, 65_536))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_the_saved_standard_and_qualified_charge_contract() {
        let standard = "format=1\nprovider=standard_threshold\nrequested=80\n";
        assert_eq!(restore_legacy(b"", standard), Ok(true));
        assert_eq!(restore_legacy(standard.as_bytes(), standard), Ok(true));
        for mode in QUALIFIED_MODES.iter().copied().chain(THRESHOLD_BANDS.map(|band| band.0)).chain(["thresholds:69:81"]) {
            let qualified = format!("format=1\nprovider=qualified\nrequested={mode}\n");
            assert_eq!(restore_legacy(qualified.as_bytes(), standard), Ok(false));
        }
        assert!(restore_legacy(b"format=1\nprovider=standard_threshold\nrequested=81\n", standard).is_err());
        assert!(restore_legacy(b"format=1\nprovider=qualified\nrequested=\n", standard).is_err());
        assert!(restore_legacy(qualified_intent("thresholds:81:69").as_bytes(), standard).is_err());
        assert!(restore_legacy(qualified_intent("thresholds:069:81").as_bytes(), standard).is_err());
    }

    #[test]
    fn validates_the_pair_before_opening_any_provider() {
        assert_eq!(validate_thresholds("50", "55"), Ok((50, 55)));
        assert_eq!(validate_thresholds("95", "100"), Ok((95, 100)));
        assert_eq!(validate_thresholds("69", "81"), Ok((69, 81)));
        for (start, end) in [("0", "100"), ("49", "60"), ("51", "54"), ("96", "100"), ("90", "101"),
                             ("70", "70"), ("71", "70"), ("-1", "80"), ("70.5", "81"), ("70", "")] {
            assert!(validate_thresholds(start, end).is_err(), "{start}/{end}");
        }
    }

    #[test]
    fn accepts_only_explicit_admission_from_the_expected_backend_report() {
        let field = "automatic_admission_ready";
        let report = br#"{"kind":"uke_charge_control_admission","automatic_admission_ready":true}"#;
        assert!(admission((0, report.to_vec()), field));
        assert!(!admission((69, report.to_vec()), field));
        assert!(!admission((0, report.to_vec()), "profile_qualified"));
        assert!(!admission((0, br#"{"kind":"uke_charge_control_admission","automatic_admission_ready":1}"#.to_vec()), field));
        assert!(!admission((0, br#"{"kind":"uke_charge_control_admission","automatic_admission_ready":false,"automatic_admission_ready":true}"#.to_vec()), field));
        assert!(serde_json::from_slice::<Value>(&refused("unqualified").1).unwrap()["physical_charge_stopped"].is_null());
    }
}
