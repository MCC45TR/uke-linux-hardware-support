// SPDX-License-Identifier: MIT

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::night_alarm;
use super::platform::{self, lock, Sysfs};
use super::records::{Context, WiredRechargeObservation};
use super::session::{Io, IoResult};

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    deadline: u64,
    boot_deadline_ns: u64,
    boot: String,
    provider: u64,
    firmware: u32,
}

#[derive(Clone, Copy)]
pub(super) struct ReleasePlan {
    pub(super) deadline: u64,
    pub(super) fast_deadline: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WiredDelay {
    early: u64,
    early_boot_ns: u64,
    late: u64,
    late_boot_ns: u64,
    source: u32,
}

impl WiredDelay {
    fn new(hold: &Hold, late: u64, source: u32) -> Option<Self> {
        let seconds = late.checked_sub(hold.deadline)?;
        if !(1..=3600).contains(&seconds) {
            return None;
        }
        Some(Self {
            early: hold.deadline,
            early_boot_ns: hold.boot_deadline_ns,
            late,
            late_boot_ns: hold.boot_deadline_ns.checked_add(seconds * 1_000_000_000)?,
            source,
        })
    }

    fn load() -> Option<Self> {
        let data = platform::night_fast().ok()??;
        let record: Self = serde_json::from_slice(&data).ok()?;
        let seconds = record.late.checked_sub(record.early)?;
        (record.early != 0 && record.early_boot_ns != 0 && (1..=3600).contains(&seconds)
            && record.early_boot_ns.checked_add(seconds * 1_000_000_000) == Some(record.late_boot_ns))
            .then_some(record)
    }

    fn store(&self) -> IoResult<()> {
        let data = serde_json::to_vec(self).map_err(|_| "night_wired_recharge_record_invalid")?;
        platform::set_night_fast(&data)
    }

    fn at_checkpoint(&self, hold: &Hold) -> bool {
        hold.deadline == self.early && hold.boot_deadline_ns == self.early_boot_ns
    }

    fn extended(&self, hold: &Hold) -> bool {
        hold.deadline == self.late && hold.boot_deadline_ns == self.late_boot_ns
    }

    fn remaining(&self, wall: u64, boot_ns: u64) -> Option<u64> {
        let wall_left = self.late.checked_sub(wall)?;
        let boot_left = self.late_boot_ns.checked_sub(boot_ns)?.div_ceil(1_000_000_000);
        let seconds = wall_left.min(boot_left);
        // Reuse the timer's minimum lead check on the tighter of the clocks.
        night_alarm::lead_time(wall.checked_add(seconds)?, wall).ok()
    }
}

impl Hold {
    fn new(deadline: u64, remaining: u64, context: &Context) -> IoResult<Self> {
        let boot_deadline_ns = context.boottime_ns.checked_add(remaining * 1_000_000_000)
            .ok_or("night_alarm_deadline_out_of_range")?;
        Ok(Self { deadline, boot_deadline_ns, boot: context.boot_id.clone(),
            provider: context.state.stamp.instance, firmware: context.state.stamp.firmware })
    }

    fn load() -> IoResult<Option<Self>> {
        platform::night_hold()?.as_deref().map(|bytes| {
            serde_json::from_slice(bytes).map_err(|_| "night_hold_invalid".into())
        }).transpose()
    }

    fn save(&self) -> IoResult<()> {
        let bytes = serde_json::to_vec(self).map_err(|_| "night_hold_invalid")?;
        platform::set_night_hold(&bytes)
    }

    fn owns(&self, context: &Context) -> bool {
        !self.boot.is_empty() && self.boot == context.boot_id
            && self.provider != 0 && self.provider == context.state.stamp.instance
            && self.firmware == context.state.stamp.firmware
    }

    fn expired(&self, now: u64, boottime_ns: u64) -> bool {
        now >= self.deadline || boottime_ns >= self.boot_deadline_ns
    }
}

pub(super) fn ownership() -> IoResult<Value> {
    let _owner = lock(false)?;
    Ok(json!({"schema_version":1, "kind":"uke_charge_night_ownership", "owned":Hold::load()?.is_some()}))
}

pub(super) fn release_pending() -> bool {
    Hold::load().is_ok_and(|hold| hold.is_some())
}

fn context_idle(context: &Context) -> bool {
    let state = &context.state;
    !(state.live || state.verified || state.current_verified)
}

fn same_context(before: &Context, after: &Context) -> bool {
    before.boot_id == after.boot_id && before.state.stamp == after.state.stamp
        && context_idle(after)
}

fn night_state(io: &mut Sysfs, before: &Context) -> IoResult<(bool, Context)> {
    let enabled = match io.attribute(c"uke_oem_night_charging_raw")?.as_str() {
        "0\n" => false,
        "1\n" => true,
        _ => return Err("night_mode_readback_invalid".into()),
    };
    let after = io.context()?;
    if !same_context(before, &after) {
        return Err("night_mode_context_changed".into());
    }
    Ok((enabled, after))
}

fn authenticated_context(io: &mut Sysfs) -> IoResult<Context> {
    let before = io.context()?;
    if !context_idle(&before) {
        return Err("night_mode_control_active".into());
    }
    platform::verify_o82_charging_firmware()?;
    let after = io.context()?;
    if !same_context(&before, &after) {
        return Err("night_mode_context_changed".into());
    }
    Ok(after)
}

fn wired_observation(io: &mut Sysfs, context: &Context) -> Option<WiredRechargeObservation> {
    let before = io.context().ok()?;
    if !same_context(context, &before) {
        return None;
    }
    let text = io.optional(c"uke_wired_recharge_eligibility").ok()??;
    let observation = WiredRechargeObservation::parse(&text).ok()?;
    let after = io.context().ok()?;
    observation.matches(&before, &after).then_some(observation)
}

fn set(io: &mut Sysfs, enabled: bool, uncertain: &mut bool) -> IoResult<()> {
    *uncertain = true;
    io.write("uke_charge_night_mode", if enabled { "1\n" } else { "0\n" })?;
    *uncertain = false;
    Ok(())
}

fn report(enabled: bool, deadline: Option<u64>) -> Value {
    json!({
        "schema_version": 1, "kind": "uke_charge_night_mode", "enabled": enabled,
        "configuration_readback_verified": true, "charge_range_preserved": true,
        "scheduled_release_unix": deadline,
        "physical_charge_stopped": null,
    })
}

pub(super) fn manual(io: &mut Sysfs, value: &OsStr, uncertain: &mut bool) -> IoResult<Value> {
    let enabled = match value.to_str() {
        Some("on") => true,
        Some("off") => false,
        _ => return Err("night_mode_expected_on_or_off".into()),
    };
    let _owner = lock(false)?;
    let hold = Hold::load()?;
    if enabled && hold.is_some() {
        return Err("night_hold_already_owned".into());
    }
    let _ = authenticated_context(io)?;
    set(io, enabled, uncertain)?;
    Ok(match hold {
        Some(hold) => finish_disabled(&hold, true),
        None => report(enabled, None),
    })
}

fn deadline(value: &OsStr) -> IoResult<u64> {
    value.to_str().filter(|arg| !arg.is_empty() && arg.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|arg| arg.parse().ok()).ok_or_else(|| "night_alarm_deadline_invalid".into())
}

pub(super) fn confirmed_screen_blank(text: &str) -> bool {
    let mut fields = text.split_ascii_whitespace();
    fields.next() == Some("1") && fields.next() == Some("2")
        && fields.next().and_then(|value| value.parse::<u64>().ok()).is_some_and(|value| value != 0)
        && fields.next().and_then(|value| value.parse::<u64>().ok()).is_some_and(|value| value != 0)
        && fields.next().is_none()
}

fn automatic_start_ready(io: &Sysfs) -> IoResult<bool> {
    Ok(confirmed_screen_blank(&io.attribute(c"uke_charge_screen")?)
        && io.attribute(c"power_supply/qcom-battmgr-bat/status")? == "Charging\n"
        && crate::drm::external_display_active() == Some(false))
}

pub(super) fn begin_automatic(io: &mut Sysfs, plan: impl FnOnce() -> Option<ReleasePlan>) -> IoResult<()> {
    let mut uncertain = false;
    let _owner = lock(false)?;
    if !automatic_start_ready(io)? {
        return Ok(());
    }
    if Hold::load()?.is_some() {
        return Err("night_hold_already_owned".into());
    }
    let before = authenticated_context(io)?;
    if io.attribute(c"power_supply/qcom-battmgr-usb/online")? != "1\n" {
        return Err("night_hold_requires_online_source".into());
    }
    let (enabled, current) = night_state(io, &before)?;
    if enabled {
        return Err("night_hold_manual_mode_active".into());
    }

    let Some(plan) = plan() else { return Ok(()); };
    let deadline = plan.deadline;
    let remaining = night_alarm::lead_time(deadline, night_alarm::unix_seconds()?)?;
    let hold = Hold::new(deadline, remaining, &current)?;
    platform::remove_night_fast()?;
    let fast = plan.fast_deadline.and_then(|late| {
        let record = WiredDelay::new(&hold, late, current.state.stamp.source)?;
        wired_observation(io, &current).filter(|sample| sample.actively_charging)?;
        Some(record)
    });
    night_alarm::arm(deadline, remaining)?;
    let prewrite = (|| -> IoResult<()> {
        // Retain the record only if the transport later cannot say whether
        // the write reached ADSP. It precedes the last identity/readback check.
        hold.save()?;
        if let Some(record) = fast {
            // A lost optional proof leaves the verified early alarm in place.
            let _ = record.store();
        }
        if io.attribute(c"power_supply/qcom-battmgr-usb/online")? != "1\n" {
            return Err("night_hold_requires_online_source".into());
        }
        let (enabled, current) = night_state(io, &current)?;
        if enabled {
            return Err("night_hold_manual_mode_active".into());
        }
        if hold.expired(night_alarm::unix_seconds()?, current.boottime_ns) {
            return Err("night_alarm_deadline_elapsed".into());
        }
        if !automatic_start_ready(io)? {
            return Err("night_start_display_or_battery_changed".into());
        }
        Ok(())
    })();
    if let Err(reason) = prewrite {
        let _ = platform::remove_night_hold();
        let _ = platform::remove_night_fast();
        let _ = night_alarm::disarm(deadline);
        return Err(reason);
    }
    set(io, true, &mut uncertain)
}

// Called on an orderly stop by the opt-in night observer. A direct manual
// night setting stays outside the observer's ownership.
pub(super) fn stop_owned(io: &mut Sysfs) -> IoResult<()> {
    let _owner = lock(false)?;
    let Some(hold) = Hold::load()? else { return Ok(()); };
    let before = authenticated_context(io)?;
    stop_hold(io, &hold, &before)
}

pub(super) fn stop_if_wired_source_changed(io: &mut Sysfs) -> IoResult<()> {
    let _owner = lock(false)?;
    let Some(window) = WiredDelay::load() else { return Ok(()); };
    let Some(hold) = Hold::load()?.filter(|hold| window.extended(hold)) else { return Ok(()); };
    if io.state()?.stamp.source == window.source {
        return Ok(());
    }
    let before = authenticated_context(io)?;
    stop_hold(io, &hold, &before)
}

fn stop_hold(io: &mut Sysfs, hold: &Hold, before: &Context) -> IoResult<()> {
    if !hold.owns(before) {
        return Err("night_hold_provider_changed".into());
    }
    let (enabled, _) = night_state(io, before)?;
    if enabled {
        set(io, false, &mut false)?;
    }
    platform::remove_night_hold()?;
    let _ = platform::remove_night_fast();
    let _ = night_alarm::disarm(hold.deadline);
    Ok(())
}

fn prewrite_retryable(reason: &str) -> bool {
    matches!(reason, "control_operation_busy" | "control_transport_not_admitted" |
        "night_mode_control_active" | "night_mode_context_changed" | "charging_adsp_unavailable")
        || reason.starts_with("control_metadata_read_failed_uke_oem_night_charging_raw_errno_")
}

pub(super) fn release(io: &mut Sysfs, value: &OsStr, uncertain: &mut bool) -> IoResult<Value> {
    let deadline = deadline(value)?;
    let until = Instant::now() + Duration::from_secs(12);
    loop {
        let result = release_once(io, deadline, uncertain);
        match &result {
            Err(reason) if !*uncertain && prewrite_retryable(reason) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(250));
            }
            _ => return result,
        }
    }
}

fn release_once(io: &mut Sysfs, deadline: u64, uncertain: &mut bool) -> IoResult<Value> {
    let _owner = lock(false)?;
    let Some(hold) = Hold::load()? else {
        return Ok(json!({"schema_version": 1, "kind": "uke_charge_night_mode",
            "scheduled_release_unix": deadline, "reason": "night_hold_no_matching_owner"}));
    };
    let window = WiredDelay::load().filter(|window| window.at_checkpoint(&hold));
    // A verified late alarm can still release the earlier hold if publishing
    // the extended record was interrupted. That path never extends again.
    let interrupted = window.as_ref().filter(|window| deadline != hold.deadline && deadline == window.late);
    if deadline != hold.deadline && interrupted.is_none() {
        return Ok(json!({"schema_version": 1, "kind": "uke_charge_night_mode",
            "scheduled_release_unix": deadline, "reason": "night_hold_no_matching_owner"}));
    }
    let before = authenticated_context(io)?;
    if !hold.owns(&before) {
        return Err("night_hold_provider_changed".into());
    }
    let (enabled, current) = night_state(io, &before)?;
    let wall = night_alarm::unix_seconds()?;
    let expired = interrupted.map_or_else(|| hold.expired(wall, current.boottime_ns), |window| {
        wall >= window.late || current.boottime_ns >= window.late_boot_ns
    });
    if !expired {
        return Err("night_alarm_triggered_early".into());
    }
    let mut enabled = enabled;
    if enabled {
        if let Some(window) = window.filter(|_| deadline == hold.deadline) {
            if extend_wired_hold(io, &hold, &current, window) {
                return Ok(json!({"schema_version": 1, "kind": "uke_charge_night_mode",
                    "enabled": true, "reason": "night_wired_recharge_revalidated"}));
            }
            let before = authenticated_context(io)?;
            if !hold.owns(&before) {
                return Err("night_hold_provider_changed".into());
            }
            (enabled, _) = night_state(io, &before)?;
        }
    }
    if enabled {
        set(io, false, uncertain)?;
    }
    Ok(finish_disabled(&hold, false))
}

fn extend_wired_hold(io: &mut Sysfs, hold: &Hold, context: &Context, window: WiredDelay) -> bool {
    if window.source != context.state.stamp.source
        || !wired_observation(io, context).is_some_and(|sample| sample.source_eligible)
    {
        return false;
    }
    let Some(remaining) = night_alarm::unix_seconds().ok().and_then(|wall| {
        platform::now().ok().and_then(|boot_ns| window.remaining(wall, boot_ns))
    }) else { return false; };
    if night_alarm::arm(window.late, remaining).is_err() {
        return false;
    }
    let extended = Hold { deadline: window.late, boot_deadline_ns: window.late_boot_ns,
        ..hold.clone() };
    if !io.context().is_ok_and(|after| {
        same_context(context, &after)
            && night_alarm::unix_seconds().is_ok_and(|wall| !extended.expired(wall, after.boottime_ns))
    }) || extended.save().is_err() {
        let _ = night_alarm::disarm(window.late);
        return false;
    }
    true
}

fn finish_disabled(hold: &Hold, cancel_timer: bool) -> Value {
    let mut result = report(false, None);
    let hold_removed = platform::remove_night_hold().is_ok();
    let fast_removed = platform::remove_night_fast().is_ok();
    result["ownership_cleanup_pending"] = json!(!(hold_removed && fast_removed));
    if cancel_timer {
        result["alarm_stopped"] = json!(night_alarm::disarm(hold.deadline));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charge_backend::{records::State, Stamp};

    #[test]
    fn only_a_confirmed_current_panel_blank_can_open_night_admission() {
        assert!(confirmed_screen_blank("1 2 42 1000000\n"));
        for invalid in ["1 0 0 0", "1 1 42 1000000", "1 2 0 1000000",
            "1 2 42 0", "1 2 42 1000000 1", "2 2 42 1000000"] {
            assert!(!confirmed_screen_blank(invalid), "{invalid}");
        }
    }

    #[test]
    fn release_authority_survives_resume_and_usb_events_but_not_provider_restart() {
        let mut context = Context { boot_id: "first".into(), boottime_ns: 2_000_000_000,
            state: State { stamp: Stamp { instance: 9, generation: 2, firmware: 4, source: 5 },
                ..State::default() }, ..Context::default() };
        let hold = Hold::new(100, 60, &context).unwrap();
        context.state.stamp.source += 1;
        context.state.stamp.generation += 2;
        assert!(hold.owns(&context));
        context.state.stamp.firmware += 1;
        assert!(!hold.owns(&context));
        context.state.stamp.firmware -= 1;
        context.state.stamp.instance += 1;
        assert!(!hold.owns(&context));
        context.state.stamp.instance -= 1;
        context.boot_id = "second".into();
        assert!(!hold.owns(&context));
    }

    #[test]
    fn either_clock_can_end_a_hold_when_the_other_has_not_reached_its_deadline() {
        let context = Context { boottime_ns: 2_000_000_000, ..Context::default() };
        let hold = Hold::new(100, 60, &context).unwrap();
        assert!(!hold.expired(99, 61_999_999_999));
        assert!(hold.expired(100, 20_000_000_000));
        assert!(hold.expired(20, 62_000_000_000));
    }
}
