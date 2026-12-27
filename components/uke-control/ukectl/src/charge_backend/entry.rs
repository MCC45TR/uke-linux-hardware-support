// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::media_signals::Signals;

use super::{night_hold, night_watch};
use super::platform::{self, lock, now, Sysfs};
use super::policy::{current_ceiling, inspect_admission, Automatic, Profile};
use super::profile::{resolve, review_identity};
use super::pump_observation;
use super::records::{
    parse_oem_usb_class, preconfigured_cap_context_matches, Context, MiFc2Observation, Protection, ProtectionCache,
    ProtocolInspection, ProtocolState, Settings, State,
};
use super::report;
use super::session::{apply_preconfigured_cap, Io, IoResult, Session};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    Help, Capabilities, Status, Admission, Protocols, ProtocolInspect, ProtocolMiFc2, Settings, Protection,
    ProtectionStatus, ProtectionServe, MoistureEnable, EnableCap80, ApplyCap80, ApplyCap80Online,
    Verify, Cap80, Band80To90, ThresholdOff, Pair, Night, NightCancelOwned, NightOwnership, NightRelease, NightWatch, Serve, Slow, Automatic, ProfileRestore,
    IdentityReview,
}

impl Command {
    fn parse(args: &[OsString]) -> IoResult<Self> {
        let name = args.first().ok_or("control_command_required")?;
        let expected = match name.to_str() {
            Some("pair") => 3,
            Some("identity-review" | "night" | "night-release") => 2,
            _ => 1,
        };
        if args.len() != expected { return Err("control_arguments_invalid".into()); }
        Ok(match name.to_str() {
            Some("--help") => Self::Help, Some("capabilities") => Self::Capabilities,
            Some("status") => Self::Status, Some("admission") => Self::Admission,
            Some("protocols") => Self::Protocols, Some("protocol-inspect") => Self::ProtocolInspect,
            Some("protocol-mi-fc2") => Self::ProtocolMiFc2,
            Some("settings") => Self::Settings, Some("protection") => Self::Protection,
            Some("protection-status") => Self::ProtectionStatus, Some("protection-serve") => Self::ProtectionServe,
            Some("moisture-enable") => Self::MoistureEnable, Some("enable-cap80") => Self::EnableCap80,
            Some("apply-cap80") => Self::ApplyCap80, Some("apply-cap80-online") => Self::ApplyCap80Online,
            Some("verify") => Self::Verify, Some("cap80") => Self::Cap80, Some("band80-90") => Self::Band80To90,
            Some("threshold-off") => Self::ThresholdOff, Some("pair") => Self::Pair, Some("serve") => Self::Serve,
            Some("night") => Self::Night,
            Some("night-release") => Self::NightRelease,
            Some("night-watch") => Self::NightWatch,
            Some("night-ownership") => Self::NightOwnership,
            Some("night-cancel-owned") => Self::NightCancelOwned,
            Some("slow") => Self::Slow, Some("automatic") => Self::Automatic, Some("profile-restore") => Self::ProfileRestore,
            Some("identity-review") => Self::IdentityReview,
            _ => return Err("control_command_unsupported".into()),
        })
    }

    fn current_action(self) -> bool {
        matches!(self, Self::Slow | Self::Automatic | Self::ProfileRestore)
    }

    fn cap_operation(self) -> &'static str {
        match self {
            Self::ApplyCap80Online => "apply_existing_70_80_online_once",
            Self::ApplyCap80 => "apply_existing_70_80_once",
            _ => "enable_existing_70_80",
        }
    }
}

fn emit(value: Value) {
    let mut output = io::stdout().lock();
    let _ = writeln!(output, "{value}");
    let _ = output.flush();
}

fn qualification(context: &Context) -> Profile {
    resolve(context, Path::new(platform::PROFILE), Path::new(platform::IDENTITY), 0)
}

fn quiescent(state: &State) -> bool {
    !(state.live || state.verified || state.current_verified)
}

fn protocol_inspect(io: &mut Sysfs) -> IoResult<Value> {
    let _owner = lock(false)?;
    let before = io.context()?;
    let sample = match io.optional(c"uke_charge_protocols")? {
        Some(combined) => ProtocolInspection::parse(&combined)?,
        None => {
            if !quiescent(&before.state) { return Err("protocol_inspection_control_active".into()); }
            ProtocolInspection {
                stamp: before.state.stamp,
                adapter_type: parse_oem_usb_class(&io.attribute(c"uke_oem_usb_adapter_type_raw")?)?,
                real_type: parse_oem_usb_class(&io.attribute(c"uke_oem_usb_real_type_raw")?)?,
                received_ns: now()?,
            }
        }
    };
    if !sample.matches(&before, &io.context()?) { return Err("protocol_inspection_epoch_or_time_changed".into()); }
    Ok(report::protocol_inspection(&sample))
}

fn protocol_mi_fc2(io: &mut Sysfs) -> IoResult<Value> {
    let _owner = lock(false)?;
    let before = io.context()?;
    let text = io.attribute(c"uke_mifc_session")?;
    let sample = MiFc2Observation::parse(&text)?;
    let after_mi = io.context()?;
    if !sample.matches(&before, &after_mi) { return Err("mi_fc2_source_or_time_changed".into()); }
    let mut result = report::protocol_mi_fc2(&sample);
    if sample.online {
        if let Some(pumps) = pump_observation::read(io, &before, &after_mi) {
            result["charge_pump_observation"] = report::charge_pumps(pumps);
        }
    }
    Ok(result)
}

fn identity_review(io: &mut Sysfs, review: &Path) -> IoResult<Value> {
    let _owner = lock(false)?;
    let before = io.context()?;
    let document = review_identity(&before, Path::new(platform::PROFILE), review, 0)?;
    let after = io.context()?;
    if before.boot_id != after.boot_id || before.kernel_release != after.kernel_release
        || before.state.stamp != after.state.stamp || before.state.invalidation_ns != after.state.invalidation_ns
    {
        return Err("control_review_context_changed".into());
    }
    platform::write_identity(document.as_bytes())?;
    let admitted = qualification(&io.context()?);
    if !admitted.qualified {
        let _ = std::fs::remove_file(platform::IDENTITY);
        return Err("control_identity_commit_became_invalid".into());
    }
    Ok(json!({
        "kind": "uke_charge_identity_review", "identity_installed": true, "expires_boottime_ns": admitted.expires_ns,
        "firmware_rpc_performed": false, "service_activation_performed": false, "applied": false,
    }))
}

fn sleep(signals: &Signals, duration: Duration) -> IoResult<()> {
    let deadline = Instant::now() + duration;
    let mut poll = libc::pollfd { fd: signals.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Ok(()); }
        let timeout = libc::timespec { tv_sec: remaining.as_secs() as libc::time_t, tv_nsec: remaining.subsec_nanos().into() };
        let result = unsafe { libc::ppoll(&mut poll, 1, &timeout, std::ptr::null()) };
        if result > 0 && poll.revents & libc::POLLIN != 0 { return Ok(()); }
        if result == 0 { continue; }
        let error = if result < 0 { io::Error::last_os_error().raw_os_error().unwrap_or(libc::EPROTO) } else { libc::EPROTO };
        if error != libc::EINTR { return Err(format!("control_wait_poll_errno_{error}")); }
    }
}

fn protection_read(io: &mut Sysfs, reason: &'static str) -> IoResult<(Protection, Context)> {
    let before = io.context()?;
    let result = Protection::parse(&io.attribute(c"uke_charge_protection")?)?;
    let after = io.context()?;
    if !result.matches(&before, &after) { return Err(reason.into()); }
    Ok((result, after))
}

fn protection_status(io: &Sysfs) -> IoResult<report::ProtectionStatus> {
    let cache = ProtectionCache::parse(&io.attribute(c"uke_charge_protection_state")?)?;
    Ok(report::protection_cache(&cache, now()?))
}

fn protection_serve(io: &mut Sysfs) -> IoResult<()> {
    let signals = Signals::new().map_err(|_| "control_wait_mask_failed")?;
    let mut previous = None;
    while !signals.requested() {
        let outcome = (|| -> IoResult<report::ProtectionStatus> {
            let _owner = lock(false)?;
            let (observation, after) = protection_read(io, "protection_epoch_or_time_changed")?;
            let profile = qualification(&after);
            if profile.qualified {
                let initialize_disconnected = !observation.enabled && !observation.moisture_reported
                    && io.input_disconnected();
                let mut guard = Session::new(io, profile, after.state);
                guard.protect(initialize_disconnected, now)?;
                guard.revoke()?;
            }
            protection_status(io)
        })();
        if previous.as_ref() != Some(&outcome) {
            match &outcome {
                Ok(value) => emit(value.json()),
                Err(reason) => eprintln!("protection observation: {}", report::identifier(reason)),
            }
            previous = Some(outcome);
        }
        sleep(&signals, Duration::from_secs(2))?;
    }
    Ok(())
}

fn preconfigured_cap(io: &mut Sysfs, command: Command) -> IoResult<Value> {
    let _owner = lock(false)?;
    let before = io.context()?;
    let online = command == Command::ApplyCap80Online;
    if command == Command::EnableCap80 {
        if !quiescent(&before.state) { return Err("preconfigured_cap_control_busy".into()); }
        io.write("uke_charge_enable_existing_cap", "1\n")?;
    } else {
        apply_preconfigured_cap(io, &before, online)?;
    }
    if !preconfigured_cap_context_matches(&before, &io.context()?) {
        return Err("preconfigured_cap_context_changed".into());
    }
    let operation = command.cap_operation();
    Ok(if command == Command::EnableCap80 {
        json!({
            "schema_version": 1, "kind": "uke_preconfigured_charge_cap", "operation": operation,
            "configuration_applied": true, "configuration_readback_verified": true,
            "reported_enabled": true, "reported_start_percent": 70, "reported_end_percent": 80,
            "general_control_admitted": false, "input_was_offline": true, "persistent_policy": false,
            "physical_charge_stopped": null, "battery_bypass_qualified": false,
        })
    } else {
        json!({
            "schema_version": 1, "kind": "uke_preconfigured_charge_cap", "operation": operation,
            "request_sent": true, "firmware_reply_received": true, "configuration_readback_verified": true,
            "reported_enabled": true, "reported_start_percent": 70, "reported_end_percent": 80,
            "applied": null, "control_outcome_unknown": true, "general_control_admitted": false,
            "input_was_offline": !online, "persistent_policy": false, "automatic_retry": false,
            "physical_charge_stopped": null, "battery_bypass_qualified": false,
        })
    })
}

fn settings_read(io: &mut Sysfs) -> IoResult<Value> {
    let _owner = lock(false)?;
    let before = io.context()?;
    if !quiescent(&before.state) { return Err("settings_recent_control_readback".into()); }
    let settings = Settings::parse(&io.attribute(c"uke_charge_settings")?)?;
    if !settings.matches(&before, &io.context()?) { return Err("settings_epoch_or_time_changed".into()); }
    Ok(report::settings(&settings))
}

fn percent(value: &OsStr) -> IoResult<u32> {
    let input = value.as_encoded_bytes();
    if input.is_empty() || !input.iter().all(u8::is_ascii_digit) {
        return Err("control_percentage_invalid".into());
    }
    value.to_str().and_then(|value| value.parse().ok()).filter(|number| *number <= 100)
        .ok_or_else(|| "control_percentage_invalid".into())
}

fn manual_pair_available(io: &Sysfs, state: &State, profile: &Profile) -> bool {
    profile.reason == "control_profile_unqualified"
        && quiescent(state)
        && matches!(io.optional(c"uke_charge_manual_pair"), Ok(Some(value)) if value == "1\n")
}

fn manual_pair(io: &mut Sysfs, args: &[OsString], uncertain: &mut bool) -> IoResult<Value> {
    let start = percent(&args[1])?;
    let end = percent(&args[2])?;
    if !crate::charge_thresholds::valid_enabled_thresholds(start, end) {
        return Err("control_threshold_pair_invalid".into());
    }
    let _owner = lock(false)?;
    let before = io.context()?;
    if !manual_pair_available(io, &before.state, &qualification(&before)) {
        return Err("manual_pair_unavailable".into());
    }
    platform::verify_o82_charging_firmware()?;
    let current = io.context()?;
    if current.boot_id != before.boot_id || current.state.stamp != before.state.stamp
        || !manual_pair_available(io, &current.state, &qualification(&current))
    {
        return Err("manual_pair_context_changed".into());
    }
    *uncertain = true;
    io.write("uke_charge_manual_pair", &format!("{start} {end}\n"))?;
    Ok(json!({
        "schema_version": 1, "kind": "uke_charge_control", "operation": "threshold_apply",
        "configuration_readback_verified": true, "reported_feature_enabled": true,
        "reported_start_percent": start, "reported_end_percent": end,
        "start_percent": start, "end_percent": end, "applied": true,
        "manual_firmware_pair": true, "physical_charge_stopped": null,
    }))
}

fn serve(session: &mut Session<'_, Sysfs>, profile: &Profile, automatic: bool) -> IoResult<()> {
    let signals = Signals::new().map_err(|_| "control_wait_mask_failed")?;
    let mut policy = Automatic::default();
    let interval = Duration::from_secs(profile.lease_ns / 3_000_000_000);
    while !signals.requested() {
        {
            let _owner = lock(false)?;
            let current = qualification(&session.backend().context()?);
            if !current.qualified || current.evidence != profile.evidence || current.expires_ns != profile.expires_ns {
                return Err("control_qualification_changed".into());
            }
            let mut result = session.refresh(now()?)?;
            let applied = if automatic {
                let proposal = policy.propose(profile, &result, now()?)?;
                if proposal != result.current_ua {
                    result = session.current(proposal, now()?)?;
                    true
                } else { false }
            } else { false };
            let operation = if automatic { "automatic_current" } else { "verified_refresh" };
            emit(report::state(&result, profile, operation, applied, true));
        }
        sleep(&signals, interval)?;
    }
    emit(report::release(session.revoke()?));
    Ok(())
}

fn one_action(session: &mut Session<'_, Sysfs>, profile: &Profile, command: Command, args: &[OsString]) -> IoResult<()> {
    let _owner = lock(false)?;
    if command == Command::MoistureEnable {
        session.enable_moisture(now()?)?;
        let why = "moisture_enable_readback_not_verified";
        let (result, _) = protection_read(session.backend(), why)?;
        if !result.enabled { return Err(why.into()); }
        emit(report::protection(&result, true));
        session.revoke()?;
        return Ok(());
    }
    let (result, operation) = match command {
        Command::Verify => (session.refresh(now()?)?, "verified_refresh"),
        Command::Slow | Command::ProfileRestore => {
            let observed = session.refresh(now()?)?;
            let ceiling = current_ceiling(profile, &observed, now()?)?;
            let (requested, operation) = if command == Command::Slow {
                (profile.slow_ua.min(ceiling).min(observed.current_ua), "slow_current")
            } else { (profile.restore_ua, "profile_current_restore") };
            if requested > ceiling { return Err("control_restore_exceeds_current_band".into()); }
            (session.current(requested, now()?)?, operation)
        }
        _ => {
            let (start, end) = match command {
                Command::Pair => (percent(&args[1])?, percent(&args[2])?),
                Command::Cap80 => (profile.cap_resume_percent, 80),
                Command::ThresholdOff => (0, 100),
                Command::Band80To90 => (80, 90),
                _ => return Err("control_command_unsupported".into()),
            };
            (session.thresholds(start, end, now()?)?, "threshold_apply")
        }
    };
    emit(report::state(&result, profile, operation, command != Command::Verify, true));
    Ok(())
}

fn run(command: Command, args: &[OsString], uncertain: &mut bool) -> IoResult<()> {
    if command == Command::Help {
        print!("{HELP}");
        return Ok(());
    }
    if command == Command::Capabilities {
        emit(report::capabilities());
        return Ok(());
    }
    if command == Command::NightOwnership {
        if unsafe { libc::geteuid() } != 0 { return Err("control_root_required".into()); }
        emit(night_hold::ownership()?);
        return Ok(());
    }
    let mut io = Sysfs::open()?;
    match command {
        Command::Status => {
            emit(report::state(&io.state()?, &Profile::default(), "metadata_only", false, false));
            return Ok(());
        }
        Command::ProtectionStatus => { emit(protection_status(&io)?.json()); return Ok(()); }
        Command::Protocols => {
            let observation = ProtocolState::parse(&io.attribute(c"uke_usb_source_state")?)?;
            emit(report::protocols(Some(&observation), "cached_legacy_wire6_not_protocol_qualification", now()?));
            return Ok(());
        }
        _ => {}
    }
    if unsafe { libc::geteuid() } != 0 { return Err("control_root_required".into()); }
    let result = match command {
        Command::NightWatch => return night_watch::run(io),
        Command::NightCancelOwned => return night_hold::stop_owned(&mut io),
        Command::ProtocolInspect => Some(protocol_inspect(&mut io)?),
        Command::ProtocolMiFc2 => Some(protocol_mi_fc2(&mut io)?),
        Command::IdentityReview => Some(identity_review(&mut io, Path::new(&args[1]))?),
        Command::ProtectionServe => return protection_serve(&mut io),
        Command::Protection => {
            let _owner = lock(false)?;
            Some(report::protection(&protection_read(&mut io, "protection_epoch_or_time_changed")?.0, false))
        }
        Command::ApplyCap80 | Command::ApplyCap80Online | Command::EnableCap80 => Some(preconfigured_cap(&mut io, command)?),
        Command::Settings => Some(settings_read(&mut io)?),
        Command::Night => Some(night_hold::manual(&mut io, &args[1], uncertain)?),
        Command::NightRelease => Some(night_hold::release(&mut io, &args[1], uncertain)?),
        _ => None,
    };
    if let Some(result) = result {
        emit(result);
        return Ok(());
    }
    let initial = io.context()?;
    let profile = qualification(&initial);
    let manual_ready = !profile.qualified && manual_pair_available(&io, &initial.state, &profile);
    if command == Command::Admission {
        let mut admitted = inspect_admission(&initial, &profile);
        if manual_ready {
            admitted.threshold_ready = true;
            admitted.reason = "manual_pair_preflight_passed";
        }
        emit(report::admission(Some(&admitted), admitted.reason));
        return Ok(());
    }
    if command == Command::Pair && manual_ready {
        emit(manual_pair(&mut io, args, uncertain)?);
        return Ok(());
    }
    if !profile.qualified { return Err(profile.reason.into()); }
    if command == Command::Serve && !profile.standard_clients { return Err("control_standard_clients_not_admitted".into()); }
    if command.current_action() && !profile.current_control { return Err("control_current_unqualified".into()); }
    let policy_lock = command.current_action().then(|| lock(true)).transpose()?;
    let mut session = Session::new(&mut io, profile.clone(), initial.state);
    let outcome = if matches!(command, Command::Serve | Command::Automatic) {
        serve(&mut session, &profile, command == Command::Automatic)
    } else {
        one_action(&mut session, &profile, command, args).and_then(|()| session.revoke().map(|_| ()))
    };
    *uncertain = session.write_attempted();
    if outcome.is_err() { drop(policy_lock); }
    drop(session);
    outcome
}

fn failure(command: Option<Command>, reason: &str, uncertain: bool) -> i32 {
    let reason = report::identifier(reason);
    let value = match command {
        Some(Command::Protection) => json!({
            "schema_version": 1, "kind": "uke_charge_protection", "firmware_get_complete": false, "reason": reason,
            "firmware_set_may_have_been_performed": false, "physical_charge_stopped": null,
        }),
        Some(command @ (Command::ApplyCap80 | Command::ApplyCap80Online)) => json!({
            "schema_version": 1, "kind": "uke_preconfigured_charge_cap", "operation": command.cap_operation(), "reason": reason,
            "request_sent": null, "firmware_reply_received": null, "applied": null, "control_outcome_unknown": true,
            "general_control_admitted": false, "automatic_retry": false, "physical_charge_stopped": null, "battery_bypass_qualified": false,
        }),
        Some(Command::EnableCap80) => json!({
            "schema_version": 1, "kind": "uke_preconfigured_charge_cap", "reason": reason, "configuration_applied": null,
            "general_control_admitted": false, "physical_charge_stopped": null, "battery_bypass_qualified": false,
        }),
        Some(Command::Settings) => json!({
            "schema_version": 1, "kind": "uke_charge_settings", "firmware_get_complete": false, "reason": reason,
            "firmware_set_performed": false, "applied": false, "physical_charge_stopped": null,
        }),
        Some(Command::ProtocolInspect) => json!({
            "schema_version": 1, "kind": "uke_protocol_inspection", "firmware_get_complete": false, "reason": reason,
            "firmware_set_performed": false, "negotiation_requested": false, "applied": false,
        }),
        Some(Command::Protocols) => report::protocols(None, &reason, now().unwrap_or(0)),
        Some(Command::Admission) => report::admission(None, &reason),
        _ => json!({
            "schema_version": 1, "kind": "uke_charge_control", "status": "failed", "reason": reason,
            "applied": if uncertain { Value::Null } else { Value::Bool(false) }, "write_delivery_may_be_uncertain": uncertain,
            "lease_release_restores_settings": false, "settings_may_persist_after_release": true, "physical_charge_stopped": null,
        }),
    };
    emit(value);
    if uncertain { 1 } else { 69 }
}

pub fn run_cli(args: &[OsString]) -> i32 {
    match Command::parse(args) {
        Ok(command) => {
            let mut uncertain = false;
            match run(command, args, &mut uncertain) {
                Ok(()) => 0,
                Err(error) => failure(Some(command), &error, uncertain),
            }
        }
        Err(error) => failure(None, &error, false),
    }
}

const HELP: &str = r#"uke-charge-control capabilities | status | admission | protocols | settings | protection | protection-status
uke-charge-control protection-serve  (fixed observations; inhibition requires qualification)
uke-charge-control verify | cap80 | band80-90 | threshold-off | pair START END | serve
uke-charge-control slow | automatic | profile-restore
uke-charge-control night on|off  (root; matching O82 firmware)
uke-charge-control night-watch  (root; power supply event service)
uke-charge-control identity-review REVIEW_FILE  (explicit expiring review; no charging SET)
uke-charge-control protocol-inspect  (root; default-off development ABI; two firmware GETs, no SET)
uke-charge-control enable-cap80 | apply-cap80 | apply-cap80-online
uke-charge-control moisture-enable  (qualified profile, offline, enable-only)
settings requires root and performs three diagnostic GETs without control permission.
enable-cap80 requires root and the matched offline-only existing70/80-cap interface.
apply-cap80 sends the already enabled70/80 target once, offline; firmware receipt is not charge-stop proof.
apply-cap80-online requires the matching kernel, online input and SOC at/above80; one fixed request, no retry.
General threshold/current actions require root, a reviewed control profile and matching per-boot evidence.
Positive FCC only; CV remains firmware-owned. No PD negotiation or electrical cutoff.
"#;
