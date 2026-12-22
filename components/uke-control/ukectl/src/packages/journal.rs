// SPDX-License-Identifier: MIT

use super::{repository_selection::{commit, trusted_directory, CriticalSignals}, saved_channel, CHANNELS};
use crate::{boot, output, resize::maintenance, state};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase { Prepared, Repositories, RpmStarted, RpmComplete, BootStarted, BootComplete, Selected, Complete }

impl Phase {
    const ALL: [Self; 8] = [Self::Prepared, Self::Repositories, Self::RpmStarted, Self::RpmComplete,
        Self::BootStarted, Self::BootComplete, Self::Selected, Self::Complete];

    fn name(self) -> &'static str {
        match self {
            Self::Prepared => "prepared", Self::Repositories => "repositories", Self::RpmStarted => "rpm_started",
            Self::RpmComplete => "rpm_complete", Self::BootStarted => "boot_started", Self::BootComplete => "boot_complete",
            Self::Selected => "selected", Self::Complete => "complete",
        }
    }

    fn resume(self) -> &'static str {
        match self {
            Self::Prepared | Self::Repositories => "review_new_plan",
            Self::RpmStarted => "inspect_rpm_history_no_automatic_retry",
            Self::RpmComplete | Self::BootStarted => "resume_boot_finalization",
            Self::BootComplete | Self::Selected => "resume_selection_finalization",
            Self::Complete => "none",
        }
    }
}

#[derive(Debug)]
pub(super) struct Record {
    id: String,
    channel: String,
    phase: Phase,
    kernel: String,
    boot_required: bool,
    mode: String,
}

impl Record {
    pub(super) fn phase(&self) -> Phase { self.phase }
    pub(super) fn mode(&self) -> &str { &self.mode }
    pub(super) fn channel(&self) -> &str { &self.channel }
    pub(super) fn id(&self) -> &str { &self.id }

    pub(super) fn prepare(previous: Option<&Self>, channel: &str, mode: &str, kernel: Option<&str>) -> Result<Self, String> {
        let id = if let Some(previous) = previous { previous.id.clone() } else {
            let mut random = [0u8; 16];
            File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut random))
                .map_err(|_| "Cannot allocate package operation identity")?;
            random.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().concat()
        };
        Ok(Self { id, channel: channel.into(), phase: Phase::Prepared, kernel: kernel.unwrap_or_default().into(),
            boot_required: kernel.is_some(), mode: mode.into() })
    }

    pub(super) fn checkpoint(&mut self, phase: Phase, directory: &Path, dir: &File) -> Result<(), String> {
        self.phase = phase;
        commit(&directory.join("channel-operation"), dir, &self.encode(), 0o600)
    }

    pub(super) fn decode(text: &str) -> Result<Self, String> {
        if text.len() > 512 || !text.ends_with('\n') { return Err("Incomplete package operation record".into()); }
        let mut fields = BTreeMap::new();
        for line in text.split_terminator('\n') {
            let (name, value) = line.split_once('=').ok_or("Malformed package operation record")?;
            if fields.insert(name, value).is_some() { return Err("Malformed package operation record".into()); }
        }
        let get = |key| fields.get(key).copied().ok_or("Unsupported package operation record");
        let mode = match (get("format")?, fields.len()) {
            ("1", 6) => "sync", ("2", 7) => get("mode")?,
            _ => return Err("Unsupported package operation record".into()),
        };
        let (id, channel, kernel, boot) = (get("id")?, super::stored_name(get("channel")?), get("kernel")?, get("boot_required")?);
        if !matches!(boot, "0" | "1") || id.len() != 32
            || !id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || !CHANNELS.iter().any(|(name, _)| *name == channel)
            || kernel.len() > 256 || (boot == "1" && (kernel.is_empty() || matches!(kernel, "." | "..")))
            || !kernel.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+~-".contains(&byte))
            || !matches!(mode, "sync" | "set" | "update")
        {
            return Err("Invalid package operation identity".into());
        }
        let phase = get("phase")?;
        let phase = Phase::ALL.into_iter().find(|candidate| candidate.name() == phase).ok_or("Unknown package operation phase")?;
        Ok(Self { id: id.into(), channel: channel.into(), phase, kernel: kernel.into(), boot_required: boot == "1", mode: mode.into() })
    }

    fn encode(&self) -> String {
        format!("format=2\nid={}\nchannel={}\nphase={}\nkernel={}\nboot_required={}\nmode={}\n",
            self.id, self.channel, self.phase.name(), self.kernel, u8::from(self.boot_required), self.mode)
    }

    pub(super) fn read(path: &Path) -> Result<Option<Self>, String> {
        let file = match state::open_private(path, 0o777) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Untrusted package operation record".into()),
        };
        let mut text = String::new();
        file.take(513).read_to_string(&mut text).map_err(|_| "Invalid package operation size")?;
        Self::decode(&text).map(Some)
    }

    // Ordinary updates may finish a confirmed update offline, but cannot
    // take over a channel switch, a downgrade or a pending boot operation.
    pub(super) fn update_can_finish(&self) -> bool {
        self.mode == "update" && match self.phase {
            Phase::RpmComplete | Phase::BootStarted => !self.boot_required && self.kernel.is_empty(),
            Phase::BootComplete | Phase::Selected | Phase::Complete => true,
            _ => false,
        }
    }

    // RPM may have finished staging before the manager was interrupted.
    // The guard must live until the receipt is committed under confirmation.
    pub(super) fn completed_boot(&self) -> Result<Option<File>, String> {
        if self.mode != "update" || !self.boot_required || !matches!(self.phase, Phase::RpmComplete | Phase::BootStarted) {
            return Ok(None);
        }
        let (status, lock) = crate::update_status::inspect_locked()?;
        if !active_target(&status, &self.kernel) { return Ok(None); }
        crate::kernel_update::bundle::verify_active(&self.kernel)?;
        Ok(Some(lock))
    }

    pub(super) fn acknowledge_boot(&mut self, _slot_lock: &File) {
        self.phase = Phase::BootComplete;
    }

    pub(super) fn report(&self) -> Value {
        json!({"schema": "org.uke.control.operation.v1", "operation_id": self.id, "kind": "packages",
            "phase": self.phase.name(), "needs_recovery": self.phase == Phase::RpmStarted,
            "update_can_finalize": self.update_can_finish(),
            "resume_action": if self.update_can_finish() && matches!(self.phase, Phase::RpmComplete | Phase::BootStarted) {
                "resume_selection_finalization"
            } else { self.phase.resume() }, "mode": self.mode, "physical_boot_verified": null})
    }

    fn finish(&mut self, mut perform: impl FnMut(Finalize<'_>) -> Result<(), String>) -> Result<(), String> {
        match self.phase {
            Phase::Prepared | Phase::Repositories | Phase::RpmStarted => return Err("RPM completion is not verified; finalization is refused".into()),
            Phase::RpmComplete | Phase::BootStarted => {
                self.phase = Phase::BootStarted;
                perform(Finalize::Checkpoint(self))?;
                if self.boot_required { perform(Finalize::Boot(&self.kernel))?; }
                self.phase = Phase::BootComplete;
                perform(Finalize::Checkpoint(self))?;
            }
            Phase::BootComplete | Phase::Selected | Phase::Complete => (),
        }
        if self.phase == Phase::BootComplete {
            perform(Finalize::Select(&self.channel))?;
            self.phase = Phase::Selected;
            perform(Finalize::Checkpoint(self))?;
        }
        if self.phase != Phase::Complete {
            self.phase = Phase::Complete;
            perform(Finalize::Checkpoint(self))?;
        }
        perform(Finalize::Clear)
    }

    pub(super) fn finalize(&mut self, directory: &Path, state_dir: &File, config: &Path, config_dir: &File,
        as_json: bool) -> Result<(), String> {
        self.finish(|step| match step {
            Finalize::Checkpoint(record) => commit(&directory.join("channel-operation"), state_dir, &record.encode(), 0o600),
            Finalize::Boot(release) => kernel_transaction(release, as_json),
            Finalize::Select(channel) => commit(&config.join("channel"), config_dir, &format!("{channel}\n"), 0o644),
            Finalize::Clear => {
                match fs::remove_file(directory.join("channel-pending")) {
                    Ok(()) => (),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                    Err(_) => return Err("Cannot clear finalized channel journal".into()),
                }
                state_dir.sync_all().map_err(|_| "Cannot sync finalized journal".into())
            }
        })
    }
}

fn active_target(status: &Value, target: &str) -> bool {
    let approval = &status["kernel_approval"];
    status["complete"] == true && status["running_kernel"] == target && status["pending_slot_switch"] == false
        && matches!(status["current_slot"].as_str(), Some("a" | "b"))
        && status["current_slot"] == status["next_boot_slot"] && status["current_slot"] == status["gpt_selected_slot"]
        && approval["phase"] == "stable" && approval["accepted_slot"] == status["current_slot"]
        && approval["running_kernel_approved"] == true && approval["accepted_kernel_verified"] == true
        && approval["accepted_kernel"] == target && approval["last_failed_kernel"] != target
        && approval["candidate_kernel"].is_null()
}

enum Finalize<'a> { Checkpoint(&'a Record), Boot(&'a str), Select(&'a str), Clear }

fn kernel_transaction(release: &str, as_json: bool) -> Result<(), String> {
    let path = Path::new("/usr/bin/uke-kernel-update");
    let info = fs::symlink_metadata(path).map_err(|_| "Install the reviewed uke-kernel-update helper")?;
    if !info.is_file() || info.uid() != 0 || info.nlink() != 1 || info.mode() & 0o022 != 0 || info.mode() & 0o111 == 0 {
        return Err("Install the reviewed uke-kernel-update helper".into());
    }
    let mut command = Command::new(path);
    command.arg("transaction").arg(Path::new("/usr/lib/senemos/kernel-updates").join(release));
    if as_json { command.stdout(Stdio::from(io::stderr().as_fd().try_clone_to_owned().map_err(|_| "Cannot redirect kernel updater output")?)); }
    if !command.status().is_ok_and(|status| status.success()) {
        return Err("Packages are installed but kernel boot selection failed. Pending channel retained; inspect updater output before channel sync. Do not reboot".into());
    }
    Ok(())
}

fn formatted(record: &Record, as_json: bool, title: &str) -> Result<String, String> {
    let output = output::result(record.report().to_string().as_bytes(), as_json)?;
    Ok(if as_json { output } else { format!("{title}\n{output}") })
}

pub(super) const UNKNOWN_RPM: &str = "RPM outcome is incomplete or unknown. No automatic replay. Inspect sudo dnf5 history info last and uke-control channel status before recovery";

pub fn resume_sync(flags: &[OsString], as_json: bool) -> Result<Option<String>, (String, u8)> {
    let (mut dry, mut yes) = (false, false);
    for flag in flags {
        match flag.to_str() {
            Some("--dry-run") if !dry => dry = true,
            Some("--yes") if !yes => yes = true,
            Some("--dry-run") => return Err(("Duplicate preview option".into(), 2)),
            Some("--yes") => return Err(("Duplicate --yes".into(), 2)),
            _ => return Err((format!("Unknown package option: {}", flag.to_string_lossy()), 2)),
        }
    }
    if as_json && !dry && !yes {
        return Err(("--json package changes require --yes; use --dry-run or --check for a preview".into(), 2));
    }
    let resume = || -> Result<Option<String>, String> {
        state::require_root()?;
        boot::require_board()?;
        let directory = Path::new(state::DIRECTORY);
        let _manager = state::lock(directory, false)?;
        let pending_path = directory.join("channel-pending");
        let Some(pending) = saved_channel(&pending_path)? else { return Ok(None) };
        if directory.join("channel-operation.new").try_exists().map_err(|_| "Cannot inspect operation record")? {
            return Err("An interrupted operation-record write exists; inspect it before another mutation".into());
        }
        let operation = directory.join("channel-operation");
        let mut record = Record::read(&operation)?.ok_or("The pending transaction predates phase receipts; inspect RPM history and boot state before any retry")?;
        if record.channel != pending { return Err("Pending channel and operation identity differ".into()); }
        if dry { return formatted(&record, as_json, "Pending package operation").map(Some); }
        match record.phase {
            Phase::Prepared | Phase::Repositories => return Ok(None),
            Phase::RpmStarted => return Err(UNKNOWN_RPM.into()),
            _ => (),
        }
        resume_finalization(&mut record, yes, as_json).map(Some)
    };
    resume().map_err(|error| (error, 1))
}

// Both entry points retain the manager lock while checking the receipt and finalizing.
pub(super) fn resume_finalization(record: &mut Record, yes: bool, as_json: bool) -> Result<String, String> {
    let directory = Path::new(state::DIRECTORY);
    let _maintenance = maintenance::lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    for request in ["/run/initramfs/etc/uke-layout/request.json", "/run/initramfs/etc/uke-resize-system.request"] {
        if Path::new(request).try_exists().map_err(|_| "Cannot inspect offline maintenance state")? {
            return Err("Resolve prepared offline maintenance before finalizing packages".into());
        }
    }
    if !yes {
        print!("Resume verified package finalization without replaying RPM? [y/N] ");
        io::stdout().flush().map_err(|_| "Cannot display package confirmation")?;
        let mut answer = String::new();
        io::stdin().lock().take(8).read_line(&mut answer).map_err(|_| "Cancelled")?;
        if !matches!(answer.as_str(), "y\n" | "Y\n" | "y" | "Y") { return Err("Cancelled".into()); }
    }
    let state_dir = trusted_directory(directory)?;
    let config = Path::new("/etc/uke-control");
    let config_dir = trusted_directory(config)?;
    let _signals = CriticalSignals::block()?;
    record.finalize(directory, &state_dir, config, &config_dir, as_json)?;
    formatted(record, as_json, "Package finalization completed")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(phase: &str) -> Record {
        Record::decode(&format!("format=2\nid=0123456789abcdef0123456789abcdef\nchannel=unstable\nphase={phase}\nkernel=7.3.6-41-unstable\nboot_required=1\nmode=update\n")).unwrap()
    }

    #[test]
    fn completed_boot_requires_exact_verified_running_and_selected_target() {
        let target = "7.3.9-63-unstable";
        let status = json!({"complete":true,"running_kernel":target,"current_slot":"a","next_boot_slot":"a",
            "gpt_selected_slot":"a","pending_slot_switch":false,"kernel_approval":{"phase":"stable","accepted_slot":"a",
            "running_kernel_approved":true,"accepted_kernel_verified":true,"accepted_kernel":target,
            "last_failed_kernel":"7.3.9-42-unstable","candidate_kernel":null}});
        assert!(active_target(&status, target));
        assert!(!active_target(&status, "7.3.9-42-unstable"));
        for key in ["current_slot", "next_boot_slot", "gpt_selected_slot", "complete", "pending_slot_switch"] {
            let mut mismatch = status.clone();
            mismatch[key] = Value::Null;
            assert!(!active_target(&mismatch, target));
        }
        for key in ["phase", "accepted_slot", "running_kernel_approved", "accepted_kernel_verified", "accepted_kernel"] {
            let mut mismatch = status.clone();
            mismatch["kernel_approval"][key] = Value::Null;
            assert!(!active_target(&mismatch, target));
        }
    }

    #[test]
    fn ordinary_update_only_finalizes_known_safe_receipts() {
        for phase in Phase::ALL {
            let mut receipt = record(phase.name());
            assert_eq!(receipt.update_can_finish(), matches!(phase, Phase::BootComplete | Phase::Selected | Phase::Complete));
            receipt.boot_required = false;
            receipt.kernel.clear();
            assert_eq!(receipt.update_can_finish(), !matches!(phase, Phase::Prepared | Phase::Repositories | Phase::RpmStarted));
            let mut copy = Record::decode(&receipt.encode()).unwrap();
            if copy.update_can_finish() {
                copy.finish(|step| { assert!(!matches!(step, Finalize::Boot(_))); Ok(()) }).unwrap();
                assert_eq!(copy.phase, Phase::Complete);
            }
            for mode in ["sync", "set"] {
                receipt.mode = mode.into();
                assert!(!receipt.update_can_finish());
            }
        }
    }

    #[test]
    fn finished_rpm_restarts_only_the_boot_and_selection_checkpoints() {
        let mut operation = record("rpm_complete");
        let mut calls = Vec::new();
        operation.finish(|step| {
            calls.push(match step {
                Finalize::Checkpoint(record) => record.phase.name(),
                Finalize::Boot("7.3.6-41-unstable") => "boot",
                Finalize::Select("dev") => "select",
                Finalize::Clear => "clear",
                _ => panic!("wrong recorded identity"),
            });
            Ok(())
        }).unwrap();
        assert_eq!(calls, ["boot_started", "boot", "boot_complete", "select", "selected", "complete", "clear"]);
        assert_eq!(Record::decode(&operation.encode()).unwrap().phase, Phase::Complete);
        assert!(record("rpm_started").finish(|_| panic!("must refuse unknown RPM outcome")).is_err());
        let mut retry = record("rpm_complete");
        assert!(retry.finish(|step| if matches!(step, Finalize::Boot(_)) { Err("boot failed".into()) } else { Ok(()) }).is_err());
        assert_eq!(retry.phase, Phase::BootStarted);
    }
}
