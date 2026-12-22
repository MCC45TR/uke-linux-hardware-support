// SPDX-License-Identifier: MIT

pub(crate) mod disk;
mod sandbox;

use crate::boot;
use disk::Image;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{CStr, OsStr, OsString};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::process::Command;

const SCHEMA: &str = "org.uke.control.update-status.v1";
const ACTIVE: u64 = 1 << 50;
const SUCCESSFUL: u64 = 1 << 54;
const UNBOOTABLE: u64 = 1 << 55;
const STATE: &str = "/var/lib/senemos/kernel-update";

fn require(condition: bool, message: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message.into()) }
}

fn token(value: &str) -> bool {
    !value.is_empty() && value.len() <= 128 && !value.starts_with('.')
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn text(path: &Path, limit: usize) -> Result<String, String> {
    let file = disk::open_read(path).map_err(|_| "Cannot open a required status source")?;
    require(file.metadata().is_ok_and(|info| info.is_file()), "Status source is not a regular file")?;
    let mut value = String::new();
    file.take(limit as u64 + 1).read_to_string(&mut value).map_err(|_| "Cannot read status source")?;
    require(value.len() <= limit, "Status source exceeds its size bound")?;
    Ok(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotId { A, B }

impl SlotId {
    fn from_index(index: usize) -> Self { [Self::A, Self::B][index] }
    fn index(self) -> usize { if self == Self::A { 0 } else { 1 } }
    fn name(self) -> &'static str { if self == Self::A { "a" } else { "b" } }
    fn label(self) -> &'static str { if self == Self::A { "A" } else { "B" } }
    fn parse(value: &str) -> Option<Self> {
        match value { "a" => Some(Self::A), "b" => Some(Self::B), _ => None }
    }
}

#[derive(Default)]
struct Slot { boot: Option<Image>, flags: Option<u64> }

struct Saved<'a> { good: SlotId, release: &'a str, hash: &'a str, phase: &'a str,
    candidate: Option<&'a str>, failed: Option<&'a str>, approved: bool }

fn saved(text: &str) -> Result<Saved<'_>, String> {
    require(text.len() <= 8192, "Oversized kernel approval record")?;
    let mut fields = BTreeMap::new();
    for line in text.split_terminator('\n') {
        let (key, value) = line.split_once('=').ok_or("Malformed kernel approval record")?;
        require(fields.insert(key, value).is_none(), "Malformed kernel approval record")?;
    }
    let get = |key| fields.get(key).copied().ok_or("Missing kernel approval record field");
    let approved = match get("format")? {
        "1" if fields.len() == 9 => true,
        "2" if fields.len() == 10 && get("baseline_approved")? == "0" => false,
        _ => return Err("Unsupported kernel approval record".into()),
    };
    let good = match get("good_slot")? {
        "0" => SlotId::A, "1" => SlotId::B, _ => return Err("Unsupported kernel approval record".into()),
    };
    let (release, hash, phase) = (get("good_release")?, get("good_image")?, get("phase")?);
    require(token(release) && digest(hash), "Invalid accepted kernel identity")?;
    require(matches!(phase, "stable" | "staging" | "verified" | "trial" | "current-slot-trial"), "Unknown kernel update phase")?;
    require(approved || phase != "current-slot-trial", "Unapproved checkpoint cannot authorize an in-place trial")?;
    let optional = |key| -> Result<Option<&str>, String> {
        match get(key)? {
            "-" => Ok(None), value if token(value) => Ok(Some(value)),
            _ => Err("Invalid kernel release in approval record".into()),
        }
    };
    let (candidate, failed) = (optional("candidate")?, optional("failed")?);
    let (image, boot_id) = (get("candidate_image")?, get("staged_boot_id")?);
    if phase == "stable" {
        require(candidate.is_none() && image == "-" && boot_id == "-", "Inconsistent stable approval record")?;
    } else {
        require(candidate.is_some() && digest(image) && boot_id.len() == 36, "Incomplete candidate approval record")?;
    }
    Ok(Saved { good, release, hash, phase, candidate, failed, approved })
}

fn boot_slot(input: &str) -> Result<Option<SlotId>, String> {
    let mut declared = None;
    for value in input.split_ascii_whitespace().filter_map(|argument| argument.strip_prefix("androidboot.slot_suffix=")) {
        let slot = value.strip_prefix('_').and_then(SlotId::parse);
        require(declared.is_none() && slot.is_some(), "Malformed or duplicate bootloader slot")?;
        declared = slot;
    }
    Ok(declared)
}

fn boot_lun(value: &str) -> Result<SlotId, String> {
    let value = value.trim_matches([' ', '\t', '\n', '\r']);
    let value = value.strip_prefix('+').unwrap_or(value);
    let (digits, base) = if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        (hex, 16)
    } else if value.starts_with('0') { (value, 8) } else { (value, 10) };
    require(!digits.starts_with('+'), "Unsupported UFS boot LUN")?;
    match u32::from_str_radix(digits, base) {
        Ok(1) => Ok(SlotId::A), Ok(2) => Ok(SlotId::B), _ => Err("Unsupported UFS boot LUN".into()),
    }
}

fn unique_slot(a: bool, b: bool) -> Option<SlotId> {
    (a != b).then_some(if b { SlotId::B } else { SlotId::A })
}

fn report(slots: &[Slot; 2], running: &str, hash: Option<&str>, declared: Option<SlotId>, next: Option<SlotId>,
    saved: Option<&Saved<'_>>, mut issues: Vec<String>) -> Value {
    let matches = |slot: &Slot| hash.zip(slot.boot.as_ref()).is_some_and(|(hash, boot)| boot.kernel_hash == hash && boot.release == running);
    let current = if let Some(declared) = declared { matches(&slots[declared.index()]).then_some(declared) }
        else { unique_slot(matches(&slots[0]), matches(&slots[1])) };
    if current.is_none() { issues.push("The running slot cannot be proved from the bootloader and installed running Image.".into()); }
    let selected = slots[0].flags.zip(slots[1].flags).and_then(|(a, b)| unique_slot(a & ACTIVE != 0, b & ACTIVE != 0));
    let consistent = next.is_some() && next == selected;
    if !consistent { issues.push("UFS and GPT do not establish one consistent next boot slot.".into()); }
    let members = slots.iter().enumerate().map(|(index, slot)| json!({
        "slot": SlotId::from_index(index).name(), "kernel_release": slot.boot.as_ref().map(|boot| &boot.release),
        "kernel_source": if slot.boot.is_some() { "boot_image_linux_banner" } else { "unavailable" },
        "matches_running_kernel": slot.boot.as_ref().zip(hash).map(|(boot, hash)| boot.kernel_hash == hash),
        "boot_successful": slot.flags.map(|flags| flags & SUCCESSFUL != 0),
        "bootable": slot.flags.map(|flags| flags & UNBOOTABLE == 0),
        "selected_for_boot": slot.flags.map(|flags| flags & ACTIVE != 0),
    })).collect::<Vec<_>>();
    let mut approval = json!({"state": "unknown", "latest_update_approved": null, "running_kernel_approved": null,
        "accepted_kernel_verified": null, "history_note": null, "accepted_kernel": null, "accepted_slot": null,
        "candidate_kernel": null, "last_failed_kernel": null, "phase": null});
    if let Some(saved) = saved {
        let slot = &slots[saved.good.index()];
        let image_matches = slot.boot.as_ref().is_some_and(|boot| boot.release == saved.release && boot.boot_hash == saved.hash);
        let accepted = saved.approved && image_matches && slot.flags.is_some_and(|flags| flags & SUCCESSFUL != 0 && flags & UNBOOTABLE == 0);
        approval["baseline_approved"] = saved.approved.into();
        approval["baseline_kernel"] = saved.release.into();
        approval["baseline_slot"] = saved.good.name().into();
        if saved.approved {
            approval["accepted_kernel"] = saved.release.into();
            approval["accepted_slot"] = saved.good.name().into();
        }
        approval["candidate_kernel"] = json!(saved.candidate);
        approval["last_failed_kernel"] = json!(saved.failed);
        approval["phase"] = saved.phase.into();
        approval["accepted_kernel_verified"] = accepted.into();
        approval["running_kernel_approved"] = json!(current.map(|slot| accepted && slot == saved.good && running == saved.release));
        if saved.phase != "stable" {
            approval["state"] = "awaiting_confirmation".into();
            approval["latest_update_approved"] = false.into();
        } else if !saved.approved {
            approval["state"] = "development_checkpoint".into();
            approval["latest_update_approved"] = false.into();
            if !image_matches { issues.push("The unapproved development checkpoint does not match its recorded boot image.".into()); }
        } else if accepted {
            approval["state"] = "accepted".into();
            if saved.failed.is_none() { approval["latest_update_approved"] = true.into(); }
            else { approval["history_note"] = "A previous failed candidate is retained without an ordered attempt history. Current kernel approval and the previous failure are reported separately.".into(); }
        } else { issues.push("The accepted-kernel record does not match the boot image and successful-slot flags.".into()); }
    }
    let complete = issues.is_empty() && slots.iter().all(|slot| slot.boot.is_some()) && saved.is_some();
    json!({"schema": SCHEMA, "available": true, "read_only": true, "running_kernel": running,
        "current_slot": current.map(SlotId::name), "next_boot_slot": next.map(SlotId::name), "gpt_selected_slot": selected.map(SlotId::name),
        "current_slot_source": match (current, declared) { (Some(_), Some(_)) => "bootloader_and_kernel_hash",
            (Some(_), None) => "unique_running_kernel_hash", _ => "unknown" },
        "pending_slot_switch": current.filter(|_| consistent).map(|current| Some(current) != next),
        "slots": members, "kernel_approval": approval, "issues": issues, "complete": complete})
}

fn automatic(input: &str, userdata: bool) -> Result<bool, String> {
    let mut fields = BTreeMap::new();
    for line in input.split_terminator('\n').filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (key, value) = line.split_once('=').ok_or("Malformed or duplicate update policy field")?;
        require(!key.is_empty() && !value.is_empty() && fields.insert(key, value).is_none(), "Malformed or duplicate update policy field")?;
    }
    let status = match fields.get("automatic").copied() {
        Some("0") => false, Some("1") => true, _ => return Err("Invalid automatic staging policy".into()),
    };
    require(fields.len() == 1 || (userdata && fields.len() == 2 && matches!(fields.get("vrr_min_hz").copied(), Some("0" | "30"))),
        "Unknown automatic staging policy field")?;
    Ok(status)
}

fn observe<T>(result: Result<T, String>, issues: &mut Vec<String>, prefix: &str) -> Option<T> {
    match result { Ok(value) => Some(value), Err(error) => { issues.push(format!("{prefix}{error}")); None } }
}

fn policies(root: &Path, issues: &mut Vec<String>) -> Value {
    let global = observe(text(&root.join("kernel-update.conf"), 8192).and_then(|value| automatic(&value, false)), issues, "Global staging: ");
    let userdata = observe(text(&root.join("userdata-update.conf"), 8192).and_then(|value| automatic(&value, true)), issues, "Userdata staging: ");
    let mode = observe(text(&root.join("rollback.conf"), 8192).and_then(|value| match value.as_str() {
        "mode=enforced\n" => Ok("enforced"), "mode=permissive\n" => Ok("permissive"), "mode=off\n" => Ok("off"),
        _ => Err("Invalid rollback policy".into()),
    }), issues, "Rollback: ");
    let mut policy = json!({"automatic_global": global, "automatic_userdata": userdata, "rollback_mode": mode,
        "automatic_fallback": mode.map(|mode| mode != "off"), "automatic_staging": global.zip(userdata).map(|(a, b)| a && b)});
    if let Some(mode) = mode {
        policy["critical_fallback"] = (mode != "off").into();
        policy["ordinary_failure_fallback"] = (mode == "enforced").into();
    }
    policy
}

fn inspect() -> Result<Value, String> { inspect_locked().map(|(status, _)| status) }

// Cleanup holds the shared slot lock through its exact DNF replay.
pub(crate) fn inspect_locked() -> Result<(Value, fs::File), String> {
    boot::require_board()?;
    let mut uts = MaybeUninit::<libc::utsname>::uninit();
    require(unsafe { libc::uname(uts.as_mut_ptr()) } == 0, "Running kernel identity is unavailable")?;
    let uts = unsafe { uts.assume_init() };
    let running = unsafe { CStr::from_ptr(uts.release.as_ptr()) }.to_str().map_err(|_| "Running kernel identity is unavailable")?;
    require(token(running), "Running kernel identity is unavailable")?;
    let state = Path::new(STATE);
    let lock = disk::open_read(&state.join("lock")).map_err(|_| "Cannot open a required status source")?;
    require(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0,
        "A kernel update is in progress; retry status when it finishes")?;
    let mut issues = Vec::new();
    let mut slots = [Slot::default(), Slot::default()];
    let mut devices = [0; 2];
    for (index, slot) in slots.iter_mut().enumerate() {
        let id = SlotId::from_index(index);
        let result = (|| {
            let path = fs::canonicalize(Path::new("/dev/disk/by-partlabel").join(format!("boot_{}", id.name())))
                .map_err(|_| "Cannot resolve a boot partition")?;
            require(path.parent() == Some(Path::new("/dev")), "Unexpected boot partition path")?;
            let (file, device) = disk::read_block(&path)?;
            devices[index] = device;
            disk::image(&file, disk::BOOT_CAPACITY)
        })();
        slot.boot = observe(result, &mut issues, if index == 0 { "Slot A: " } else { "Slot B: " });
    }
    let flags = (|| {
        require(devices[0] != 0 && devices[1] != 0 && devices[0] != devices[1], "Two distinct boot partition devices are required")?;
        let parent = |device| -> Result<_, String> {
            let path = fs::canonicalize(format!("/sys/dev/block/{}:{}", libc::major(device), libc::minor(device)))
                .map_err(|_| "Cannot identify the UFS disk")?;
            path.parent().map(Path::to_path_buf).ok_or_else(|| "Cannot identify the UFS disk".into())
        };
        let disk = parent(devices[0])?;
        require(disk == parent(devices[1])?, "Boot slots are on different devices")?;
        let name = disk.file_name().and_then(OsStr::to_str).filter(|name| name.starts_with("sd") && name.len() <= 5
            && name.bytes().all(|byte| byte.is_ascii_lowercase())).ok_or("Unexpected UFS disk")?;
        let (file, _) = disk::read_block(&Path::new("/dev").join(name))?;
        disk::gpt_flags(&file)
    })();
    if let Some(flags) = observe(flags, &mut issues, "") {
        for (slot, flags) in slots.iter_mut().zip(flags) { slot.flags = Some(flags); }
    }
    let lun = text(Path::new("/sys/bus/platform/devices/1d84000.ufshc/attributes/boot_lun_enabled"), 8192)
        .and_then(|value| boot_lun(&value));
    let next = observe(lun, &mut issues, "");
    let declared = observe(text(Path::new("/proc/cmdline"), 65_536).and_then(|value| boot_slot(&value)), &mut issues, "");
    let hash = observe(disk::hash_running(&Path::new("/usr/lib/modules").join(running).join("vmlinuz")), &mut issues, "");
    let raw = observe(text(&state.join("userdata.state"), 8192), &mut issues, "");
    let receipt = raw.as_deref().and_then(|raw| observe(saved(raw), &mut issues, ""));
    let mut policy_issues = Vec::new();
    let policy = policies(Path::new("/etc/senemos"), &mut policy_issues);
    let mut result = report(&slots, running, hash.as_deref().filter(|_| declared.is_some()), declared.flatten(), next, receipt.as_ref(), issues);
    if !policy_issues.is_empty() {
        if let Some(issues) = result["issues"].as_array_mut() { issues.extend(policy_issues.into_iter().map(Value::String)); }
        result["complete"] = false.into();
    }
    result["update_policy"] = policy;
    Ok((result, lock))
}

fn display(value: &Value) -> &str {
    match value { Value::Bool(true) => "Yes", Value::Bool(false) => "No", _ => value.as_str().unwrap_or("Unknown") }
}

fn slot_label(value: &Value) -> &str { value.as_str().and_then(SlotId::parse).map_or("Unknown", SlotId::label) }

fn wrap(mut text: &str, width: usize) -> Vec<&str> {
    let mut result = Vec::new();
    while text.chars().count() > width {
        let offset = text.char_indices().nth(width).map_or(text.len(), |(offset, _)| offset);
        let end = if text.as_bytes().get(offset) == Some(&b' ') { offset }
            else { text[..offset].rfind(' ').filter(|&end| end != 0).unwrap_or(offset) };
        result.push(&text[..end]);
        text = text[end..].strip_prefix(' ').unwrap_or(&text[end..]);
    }
    result.push(text);
    result
}

fn human(value: &Value, width: usize) -> String {
    let mut fields = [
        ("Running kernel", display(&value["running_kernel"])),
        ("Current boot slot", slot_label(&value["current_slot"])),
        ("Next boot slot", slot_label(&value["next_boot_slot"])),
        ("Pending slot switch", display(&value["pending_slot_switch"])),
        ("Automatic staging", display(&value["update_policy"]["automatic_staging"])),
        ("Rollback mode", display(&value["update_policy"]["rollback_mode"])),
        ("Global automatic policy", display(&value["update_policy"]["automatic_global"])),
        ("Userdata automatic policy", display(&value["update_policy"]["automatic_userdata"])),
        ("Automatic fallback policy", display(&value["update_policy"]["automatic_fallback"])),
    ].map(|(label, value)| format!("{label}: {value}")).to_vec();
    for slot in value["slots"].as_array().into_iter().flatten() {
        let label = slot_label(&slot["slot"]);
        for (suffix, key) in [("kernel", "kernel_release"), ("bootable", "bootable"), ("bootloader successful", "boot_successful")] {
            fields.push(format!("Slot {label} {suffix}: {}", display(&slot[key])));
        }
    }
    let approval = &value["kernel_approval"];
    for (label, key) in [("Latest update approved", "latest_update_approved"), ("Running kernel approved", "running_kernel_approved"),
        ("Accepted image verified", "accepted_kernel_verified")] {
        fields.push(format!("{label}: {}", display(&approval[key])));
    }
    fields.push(format!("Accepted kernel: {} (slot {})", display(&approval["accepted_kernel"]), slot_label(&approval["accepted_slot"])));
    if approval["baseline_approved"].as_bool() == Some(false) {
        fields.push(format!("Unapproved checkpoint: {} (slot {})", display(&approval["baseline_kernel"]), slot_label(&approval["baseline_slot"])));
    }
    fields.push(format!("Kernel update phase: {}", display(&approval["phase"])));
    fields.push(format!("Pending candidate: {}", if approval["phase"] == "stable" && approval["candidate_kernel"].is_null() { "None" }
        else { display(&approval["candidate_kernel"]) }));
    fields.push(format!("Previous failed candidate: {}", if !approval["phase"].is_null() && approval["last_failed_kernel"].is_null()
        { "None recorded" } else { display(&approval["last_failed_kernel"]) }));
    let width = width.clamp(20, 240);
    let count = if width >= 120 { 3 } else if width >= 60 { 2 } else { 1 };
    let cell = (width - 2 * (count - 1)) / count;
    let mut result = String::from("Uke update status\n");
    for chunk in fields.chunks(count) {
        let lines: Vec<_> = chunk.iter().map(|text| wrap(text, cell)).collect();
        for row in 0..lines.iter().map(Vec::len).max().unwrap_or(0) {
            for (column, lines) in lines.iter().enumerate() {
                let text = lines.get(row).copied().unwrap_or("");
                result.push_str(text);
                if column + 1 < chunk.len() { result.extend(std::iter::repeat_n(' ', cell + 2 - text.chars().count())); }
            }
            result.push('\n');
        }
    }
    if let Some(note) = approval["history_note"].as_str() { let _ = writeln!(result, "Approval history: {note}"); }
    for issue in value["issues"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let _ = writeln!(result, "Status incomplete: {issue}");
    }
    result
}

fn write_status(value: &Value, json: bool) -> Result<(), String> {
    let mut out = io::stdout().lock();
    if json { return writeln!(out, "{value}").and_then(|_| out.flush()).map_err(|error| error.to_string()); }
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let width = if unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col != 0
        { usize::from(size.ws_col) } else { 80 };
    out.write_all(human(value, width).as_bytes()).and_then(|_| out.flush()).map_err(|error| error.to_string())
}

pub fn status(args: &[OsString]) -> u8 {
    let json = args.len() == 1 && args[0] == "--json";
    let result = require(args.is_empty() || json, "Usage: update-status [--json]")
        .and_then(|_| require(unsafe { libc::geteuid() } == 0, "Use uke-control update status from an active local session, or with sudo"))
        .and_then(|_| sandbox::install())
        .and_then(|_| inspect()).and_then(|value| write_status(&value, json));
    if let Err(error) = result {
        if json { let _ = write_status(&json!({"schema": SCHEMA, "available": false, "error": error}), true); }
        else { eprintln!("uke-control update status: {error}"); }
        return 1;
    }
    0
}

pub fn select(args: &[OsString]) -> Result<(), String> {
    let (target, preview) = match args {
        [target] => (target, false), [target, option] if option == "--dry-run" => (target, true),
        _ => return Err("Usage: uke-control set-slot a|b|next [--dry-run]".into()),
    };
    let request = target.to_str().filter(|target| *target == "next" || SlotId::parse(target).is_some()).ok_or("Choose slot a, b or next")?;
    require(unsafe { libc::geteuid() } == 0, "Administrator access is required: sudo uke-control set-slot a|b|next")?;
    let status = inspect()?;
    let current = status["current_slot"].as_str().and_then(SlotId::parse).ok_or("Current and next boot slots must be provable; inspect uke-control update status")?;
    require(!status["next_boot_slot"].is_null(), "Current and next boot slots must be provable; inspect uke-control update status")?;
    let target = SlotId::parse(request).unwrap_or_else(|| SlotId::from_index(1 - current.index()));
    let release = status["slots"][target.index()]["kernel_release"].as_str().ok_or("Target slot kernel cannot be identified")?;
    let helper = |operation| {
        let result = Command::new("/usr/bin/uke-kernel-update").args([operation, target.name(), release]).status()
            .map_err(|_| "Cannot launch the guarded boot helper")?;
        require(result.success(), "The guarded boot helper refused or could not finish selection; inspect its explanation and update status before retrying")
    };
    write_status(&status, false)?;
    let label = target.label();
    println!("\nRequested next boot: slot {label} with kernel {release}\nChecking the existing image, installed bundle and recovery state…");
    helper("check-select-slot")?;
    if preview { println!("Preview only. No slot was changed and no reboot was requested."); return Ok(()); }
    if inspect()?["next_boot_slot"] == target.name() {
        println!("Slot {label} is already selected. No change or reboot.");
        return Ok(());
    }
    require(io::stdin().is_terminal() && io::stdout().is_terminal(), "Slot changes require an interactive terminal; use --dry-run to inspect them")?;
    let confirmation = format!("SLOT {label}");
    print!("\nThis selects the next boot. Later package policy may stage another kernel.\nThe command will not reboot the device.\nType {confirmation} to select this kernel, or press Enter to cancel: ");
    io::stdout().flush().map_err(|error| error.to_string())?;
    let mut answer = String::new();
    io::stdin().lock().take(128).read_line(&mut answer).map_err(|_| "Slot selection cancelled; no change was requested")?;
    require(answer.strip_suffix('\n') == Some(confirmation.as_str()), "Slot selection cancelled; no change was requested")?;
    helper("select-slot")?;
    println!();
    write_status(&inspect()?, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::os::unix::fs::FileExt;

    #[test]
    fn identifies_a_kernel_only_android_image_and_refuses_an_ambiguous_banner() {
        const CAPACITY: u64 = 1 << 20;
        const SANDBOX_IMAGE: &str = "UKE_STATUS_SANDBOX_IMAGE";
        if let Some(path) = std::env::var_os(SANDBOX_IMAGE) {
            sandbox::install().unwrap();
            let image = disk::open_read(Path::new(&path)).unwrap();
            let good = disk::image(&image, CAPACITY).unwrap();
            assert_eq!(good.release, "7.3.6-41-unstable");
            assert!(digest(&good.kernel_hash) && digest(&good.boot_hash));
            assert_eq!(OpenOptions::new().write(true).open(path).unwrap_err().raw_os_error(), Some(libc::EPERM));
            return;
        }
        let path = std::env::temp_dir().join(format!("uke-slot-status-fixture-{}", std::process::id()));
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
        file.set_len(CAPACITY).unwrap();
        let mut header = [0u8; 4096];
        header[..8].copy_from_slice(b"ANDROID!");
        header[8..12].copy_from_slice(&(100_000u32).to_le_bytes());
        header[20..24].copy_from_slice(&1584u32.to_le_bytes());
        header[40..44].copy_from_slice(&4u32.to_le_bytes());
        file.write_all_at(&header, 0).unwrap();
        file.write_all_at(b"MZ", 4096).unwrap();
        file.write_all_at(b"ARMd", 4096 + 56).unwrap();
        file.write_all_at(b"Linux version 7.3.6-41-unstable \0", 4096 + 65_530).unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "update_status::tests::identifies_a_kernel_only_android_image_and_refuses_an_ambiguous_banner"])
            .env(SANDBOX_IMAGE, &path).output();
        fs::remove_file(&path).unwrap();
        let child = child.unwrap();
        assert!(child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "isolated status test: {}\n{}\n{}", child.status,
            String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
        file.write_all_at(b"Linux version 7.3.6-42-unstable \0", 4096 + 70_000).unwrap();
        assert!(disk::image(&file, CAPACITY).is_err());
    }

    #[test]
    fn distinguishes_accepted_and_unapproved_baselines_with_exact_slot_evidence() {
        let digest = "b".repeat(64);
        let profile = format!("good_slot=1\ngood_release=7.3.6-41-unstable\ngood_image={digest}\nphase=stable\ncandidate=-\ncandidate_image=-\nfailed=-\nstaged_boot_id=-\n");
        let accepted = format!("format=1\n{profile}");
        let checkpoint = format!("format=2\nbaseline_approved=0\n{profile}");
        let kernel = "7.3.6-41-unstable";
        let boots = [Slot::default(), Slot { boot: Some(Image { release: kernel.into(), kernel_hash: "a".repeat(64), boot_hash: digest }),
            flags: Some(ACTIVE | SUCCESSFUL) }];
        let mut boots = boots;
        boots[0].flags = Some(SUCCESSFUL);
        let hash = "a".repeat(64);
        for (record, expected) in [(accepted, "accepted"), (checkpoint, "development_checkpoint")] {
            let record = saved(&record).unwrap();
            let value = report(&boots, kernel, Some(&hash), Some(SlotId::B), Some(SlotId::B), Some(&record), Vec::new());
            assert_eq!(value["current_slot"], "b");
            assert_eq!(value["pending_slot_switch"], false);
            assert_eq!(value["kernel_approval"]["state"], expected);
            let inconsistent = report(&boots, kernel, Some(&hash), Some(SlotId::A), Some(SlotId::A), Some(&record), Vec::new());
            assert!(inconsistent["current_slot"].is_null() && inconsistent["pending_slot_switch"].is_null());
        }
        assert_eq!(boot_slot("quiet androidboot.slot_suffix=_b").unwrap(), Some(SlotId::B));
        assert!(boot_slot("androidboot.slot_suffix=_a androidboot.slot_suffix=_a").is_err());
        assert!(boot_lun("0x2\n").is_ok() && boot_lun("2 1").is_err());
    }

    #[test]
    fn reads_gpt_slot_bits_without_changing_the_disposable_fixture() {
        let Some(path) = std::env::var_os("UKE_UPDATE_GPT_FIXTURE") else { return };
        let file = disk::open_read(Path::new(&path)).unwrap();
        let mut before = [0u8; 4096];
        file.read_exact_at(&mut before, 0).unwrap();
        assert_eq!(disk::gpt_flags(&file).unwrap(), [SUCCESSFUL, ACTIVE | UNBOOTABLE]);
        let mut after = [0u8; 4096];
        file.read_exact_at(&mut after, 0).unwrap();
        assert_eq!(before, after);
        println!("PASS: Rust update status read exact flags from the disposable GPT");
    }
}
