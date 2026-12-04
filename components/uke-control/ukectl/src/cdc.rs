// SPDX-License-Identifier: MIT

use crate::{boot, process, state};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const HELPER: &str = "/usr/libexec/senemos-uke/uke-usb-network";
const OWNER: &str = "/run/senemos-uke/usb-gadget-profile";
const UDC: &str = "/sys/kernel/config/usb_gadget/uke_debug/UDC";
const UNIT: &str = "uke-control-cdc.service";

fn read(path: &str, limit: u64) -> Vec<u8> {
    state::read_bounded(Path::new(path), limit).unwrap_or_else(|_| b"unavailable\n".to_vec())
}

fn validate() -> Result<(), String> {
    boot::require_board()?;
    let mut profile = read("/sys/firmware/devicetree/base/chosen/senemos,usb-profile", 64);
    while matches!(profile.last(), Some(b'\n' | b'\0')) { profile.pop(); }
    if profile != b"typec-v1" {
        return Err("Manual CDC requires the matched full Type-C boot/root profile".into());
    }
    if !process::rpm_api("uke-usb-manual-cdc-api", "2") {
        return Err("Install the matched one-shot manual CDC support package".into());
    }
    if !fs::symlink_metadata(HELPER).is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0) {
        return Err("Untrusted manual CDC helper".into());
    }
    Ok(())
}

fn owned() -> bool {
    read(OWNER, 64) == b"manual-acm\n"
}

fn binding_confirmed(owner: bool, udc: &[u8]) -> bool {
    owner && !matches!(udc, b"" | b"\n" | b"unavailable\n")
}

fn intent(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

fn observation(enabled: bool, owner: bool, udc: &[u8]) -> (u8, Value) {
    let bound = binding_confirmed(owner, udc);
    let converged = if enabled { owner && bound } else { !owner && !bound };
    let effective = match (converged, enabled) {
        (false, _) => "unconfirmed",
        (true, false) => "disabled",
        (true, true) => "exported_not_host_verified",
    };
    (if converged { 0 } else { 74 }, json!({"requested_cdc": intent(enabled), "scope": "project_manual_acm",
        "execution": "one_shot", "policy_saved": false, "service_required": false, "automatic_startup_requested": false,
        "gadget_bound_observed": bound, "request_converged": converged, "effective_state": effective,
        "enumeration": "inspect_usb_status", "root_shell": false, "network_export": false}))
}

fn change(enabled: bool) -> Result<(u8, String), String> {
    validate()?;
    let action = if enabled { "manual-on" } else { "manual-off" };
    let (code, output) = process::report(Command::new(HELPER).arg(action), Duration::from_secs(20), 4096);
    if code != 0 {
        return Ok((code, format!("Manual CDC request refused or failed:\n{}", String::from_utf8_lossy(&output))));
    }
    let (code, report) = observation(enabled, owned(), &read(UDC, 256));
    Ok((code, report.to_string()))
}

pub(crate) fn saved(path: &Path) -> Result<bool, String> {
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("Cannot inspect persistent CDC policy".into()),
    };
    if !file.metadata().is_ok_and(|meta| meta.is_file() && meta.uid() == 0 && meta.nlink() == 1 && meta.mode() & 0o077 == 0) {
        return Err("Untrusted persistent CDC policy".into());
    }
    let mut contents = Vec::new();
    file.take(8).read_to_end(&mut contents).map_err(|_| "Invalid persistent CDC policy")?;
    if contents != b"on\n" {
        return Err("Invalid persistent CDC policy".into());
    }
    Ok(true)
}

pub fn apply() -> Result<(u8, String), String> {
    let directory = Path::new(state::DIRECTORY);
    let _manager = state::lock(directory, true)?;
    boot::require_board()?;
    if !saved(&directory.join("cdc-on"))? {
        return Ok((0, json!({"persistent_cdc": "off", "applied": false}).to_string()));
    }
    let result = change(true)?;
    if result.0 != 69 {
        return Ok(result);
    }
    // A later Type-C, role, or UDC event rechecks readiness.
    if owned() {
        let cleanup = change(false)?;
        if cleanup.0 != 0 {
            return Ok(cleanup);
        }
    }
    Ok((0, json!({"persistent_cdc": "on", "applied": false, "state": "waiting_for_device_role"}).to_string()))
}

fn systemctl(arguments: &[&str]) -> (u8, Vec<u8>) {
    process::report(Command::new("/usr/bin/systemctl").args(arguments), Duration::from_secs(130), 16384)
}

fn persistent(enabled: bool, directory: &Path) -> Result<(u8, String), String> {
    // Service callbacks take the manager lock. A separate lock orders changes to preference.
    let _coordinator = state::named_lock(directory, "cdc-policy.lock", true)?;
    {
        let _manager = state::lock(directory, true)?;
        boot::require_board()?;
        if enabled { validate()?; }
        let policy = directory.join("cdc-on");
        let current = saved(&policy)?;
        if enabled {
            state::atomic_write(&policy, b"on\n")?;
        } else if current {
            fs::remove_file(&policy).map_err(|_| "Cannot disable persistent CDC policy")?;
            OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(directory)
                .and_then(|parent| parent.sync_all()).map_err(|_| "Cannot sync persistent CDC policy")?;
        }
    }
    let (mut code, mut output) = if enabled { systemctl(&["enable", UNIT]) }
        else { systemctl(&["disable", "--now", UNIT]) };
    if code == 0 {
        if enabled {
            let (applied, receipt) = systemctl(&["reload-or-restart", UNIT]);
            code = applied;
            output.extend_from_slice(&receipt);
        } else {
            let _manager = state::lock(directory, true)?;
            let (disabled, receipt) = change(false)?;
            code = disabled;
            output = receipt.into_bytes();
        }
    }
    Ok((code, json!({"requested_cdc": intent(enabled), "execution": "persistent", "policy_saved": true,
        "automatic_startup_requested": enabled, "operation_completed": code == 0, "root_shell": false,
        "network_export": false, "detail": String::from_utf8_lossy(&output)}).to_string()))
}

pub fn set(enabled: bool, keep: bool) -> Result<(u8, String), String> {
    let directory = Path::new(state::DIRECTORY);
    if keep {
        return persistent(enabled, directory);
    }
    one_shot(enabled, false)
}

pub(crate) fn one_shot(enabled: bool, wait: bool) -> Result<(u8, String), String> {
    let _manager = state::lock(Path::new(state::DIRECTORY), wait)?;
    change(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_binding_without_claiming_host_enumeration_or_other_exports() {
        let (code, result) = observation(true, true, b"a600000.dwc3\n");
        assert_eq!(code, 0);
        assert_eq!(result["effective_state"], "exported_not_host_verified");
        assert_eq!(result["root_shell"], false);
        assert_eq!(result["network_export"], false);
        assert_eq!(observation(true, false, b"foreign\n").0, 74);
        assert_eq!(observation(true, true, b"unavailable\n").0, 74);
        assert_eq!(observation(false, false, b"foreign\n").1["effective_state"], "disabled");
        assert_eq!(observation(false, true, b"").0, 74);
    }
}
