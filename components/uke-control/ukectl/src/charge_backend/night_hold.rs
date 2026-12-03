// SPDX-License-Identifier: MIT

use std::ffi::OsStr;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::night_alarm;
use super::platform::{self, lock, Sysfs};
use super::records::Context;
use super::session::{Io, IoResult};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Hold {
    deadline: u64,
    boot_deadline_ns: u64,
    boot: String,
    provider: u64,
    firmware: u32,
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

pub(super) fn begin_automatic(io: &mut Sysfs, deadline: u64) -> IoResult<Value> {
    let mut uncertain = false;
    let _owner = lock(false)?;
    if !automatic_start_ready(io)? {
        return Ok(json!({"schema_version":1, "kind":"uke_charge_night_mode",
            "reason":"night_start_waiting_for_blank_and_charging"}));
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

    let remaining = night_alarm::lead_time(deadline, night_alarm::unix_seconds()?)?;
    let hold = Hold::new(deadline, remaining, &current)?;
    night_alarm::arm(deadline, remaining)?;
    let prewrite = (|| -> IoResult<()> {
        // Retain the record only if the transport later cannot say whether
        // the write reached ADSP. It precedes the last identity/readback check.
        hold.save()?;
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
        let _ = night_alarm::disarm(deadline);
        return Err(reason);
    }
    set(io, true, &mut uncertain)?;
    Ok(report(true, Some(deadline)))
}

// Called on an orderly stop by the opt-in night observer. A direct manual
// night setting stays outside the observer's ownership.
pub(super) fn stop_owned(io: &mut Sysfs) -> IoResult<()> {
    let _owner = lock(false)?;
    let Some(hold) = Hold::load()? else { return Ok(()); };
    let before = authenticated_context(io)?;
    if !hold.owns(&before) {
        return Err("night_hold_provider_changed".into());
    }
    let (enabled, _) = night_state(io, &before)?;
    if enabled {
        set(io, false, &mut false)?;
    }
    platform::remove_night_hold()?;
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
    let Some(hold) = Hold::load()?.filter(|hold| hold.deadline == deadline) else {
        return Ok(json!({"schema_version": 1, "kind": "uke_charge_night_mode",
            "scheduled_release_unix": deadline, "reason": "night_hold_no_matching_owner"}));
    };
    let before = authenticated_context(io)?;
    if !hold.owns(&before) {
        return Err("night_hold_provider_changed".into());
    }
    let (enabled, current) = night_state(io, &before)?;
    if !hold.expired(night_alarm::unix_seconds()?, current.boottime_ns) {
        return Err("night_alarm_triggered_early".into());
    }
    if enabled {
        set(io, false, uncertain)?;
    }
    Ok(finish_disabled(&hold, false))
}

fn finish_disabled(hold: &Hold, cancel_timer: bool) -> Value {
    let mut result = report(false, None);
    result["ownership_cleanup_pending"] = json!(platform::remove_night_hold().is_err());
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
