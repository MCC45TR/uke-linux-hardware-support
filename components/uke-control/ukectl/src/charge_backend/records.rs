// SPDX-License-Identifier: MIT

use std::str::FromStr;

use super::{Result, Stamp};

fn row<'a, const N: usize>(
    text: &'a str, limit: usize, reject_nul: bool, size: &'static str, missing: &'static str,
) -> Result<([&'a str; N], bool)> {
    if text.len() > limit || (reject_nul && text.as_bytes().contains(&0)) {
        return Err(size);
    }
    let mut input = text.split(|character: char| character.is_ascii_whitespace() || character == '\x0b')
        .filter(|word| !word.is_empty());
    let mut words = [""; N];
    for word in &mut words {
        *word = input.next().ok_or(missing)?;
    }
    Ok((words, input.next().is_some()))
}

fn decimal<T: FromStr>(value: &str) -> Result<T> {
    if value.starts_with('+') {
        return Err("control_state_number_invalid");
    }
    value.parse().map_err(|_| "control_state_number_invalid")
}

pub(super) fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn flag(value: &str, invalid: &'static str) -> Result<bool> {
    match decimal::<u32>(value)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid),
    }
}

fn timestamp(words: &[&str; 4]) -> Result<Stamp> {
    Ok(Stamp { instance: decimal(words[0])?, generation: decimal(words[1])?,
        firmware: decimal(words[2])?, source: decimal(words[3])? })
}

#[derive(Clone, Debug, Default)]
pub(super) struct State {
    pub(super) protection_compiled: bool,
    pub(super) compiled: bool,
    pub(super) live: bool,
    pub(super) enabled: bool,
    pub(super) verified: bool,
    pub(super) standard_clients: bool,
    pub(super) current_compiled: bool,
    pub(super) current_admitted: bool,
    pub(super) current_verified: bool,
    pub(super) measurement_valid: bool,
    pub(super) stamp: Stamp,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) current_ua: u32,
    pub(super) voltage_uv: u32,
    pub(super) temperature_decic: i32,
    pub(super) measured_current_ua: i32,
    pub(super) expires_ns: u64,
    pub(super) verified_ns: u64,
    pub(super) current_verified_ns: u64,
    pub(super) measurement_ns: u64,
    pub(super) invalidation_ns: u64,
    pub(super) error: i32,
    pub(super) evidence: String,
}

impl State {
    pub(super) fn parse(text: &str) -> Result<Self> {
        const INVALID: &str = "control_state_invalid";
        let (words, extra) = row::<27>(text, 4096, false, "control_state_size_invalid", "control_state_fields_missing")?;
        let version = decimal::<u32>(words[0])?;
        let state = Self {
            protection_compiled: version == 2,
            compiled: flag(words[1], INVALID)?, live: flag(words[2], INVALID)?,
            stamp: Stamp { instance: decimal(words[6])?, generation: decimal(words[3])?,
                firmware: decimal(words[4])?, source: decimal(words[5])? },
            expires_ns: decimal(words[7])?, enabled: flag(words[8], INVALID)?,
            start: decimal(words[9])?, end: decimal(words[10])?, verified: flag(words[11], INVALID)?,
            verified_ns: decimal(words[12])?, error: decimal(words[13])?, standard_clients: flag(words[14], INVALID)?,
            evidence: words[15].to_owned(), current_compiled: flag(words[16], INVALID)?,
            current_admitted: flag(words[17], INVALID)?, current_ua: decimal(words[18])?,
            current_verified: flag(words[19], INVALID)?, current_verified_ns: decimal(words[20])?,
            temperature_decic: decimal(words[21])?, voltage_uv: decimal(words[22])?,
            measured_current_ua: decimal(words[23])?, measurement_ns: decimal(words[24])?,
            measurement_valid: flag(words[25], INVALID)?, invalidation_ns: decimal(words[26])?,
        };
        if !matches!(version, 1 | 2) || state.current_ua > i32::MAX as u32 || state.start > 100 || state.end > 100
            || extra || (state.evidence != "none" && !digest(&state.evidence))
        {
            return Err(INVALID);
        }
        if (state.live || state.verified) && (!state.compiled || state.stamp.instance == 0 || !digest(&state.evidence)) {
            return Err("control_state_binding_invalid");
        }
        if (state.current_admitted && !state.current_compiled)
            || (state.current_verified && (!state.current_admitted || state.current_ua == 0 || state.current_verified_ns == 0))
            || (state.measurement_valid && state.measurement_ns == 0)
        {
            return Err("control_current_state_invalid");
        }
        Ok(state)
    }
}

#[derive(Debug, Default)]
pub(super) struct ProtocolState {
    pub(super) stamp: Stamp,
    pub(super) received_ns: u64,
    pub(super) raw: u32,
    pub(super) standard_type: u32,
    pub(super) sample_generation: u32,
    pub(super) sample_firmware: u32,
    pub(super) sample_source: u32,
    pub(super) cache_matches_epochs: bool,
}

impl ProtocolState {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let (words, extra) = row::<12>(text, 4096, false, "protocol_state_size_invalid", "protocol_state_fields_missing")?;
        let version = decimal::<u32>(words[0])?;
        let state = Self {
            stamp: timestamp((&words[1..5]).try_into().unwrap())?, cache_matches_epochs: flag(words[5], "protocol_state_invalid")?,
            raw: decimal(words[6])?, standard_type: decimal(words[7])?, received_ns: decimal(words[8])?,
            sample_generation: decimal(words[9])?, sample_firmware: decimal(words[10])?, sample_source: decimal(words[11])?,
        };
        let normalized = if state.raw <= 8 { state.raw } else { 0 };
        if version != 1 || extra || state.standard_type != normalized {
            return Err("protocol_state_invalid");
        }
        if state.cache_matches_epochs && (state.stamp.instance == 0 || state.received_ns == 0
            || state.sample_generation != state.stamp.generation || state.sample_firmware != state.stamp.firmware
            || state.sample_source != state.stamp.source)
        {
            return Err("protocol_state_epoch_invalid");
        }
        Ok(state)
    }
}

#[derive(Debug, Default)]
pub(super) struct ProtocolInspection {
    pub(super) stamp: Stamp,
    pub(super) received_ns: u64,
    pub(super) adapter_type: u32,
    pub(super) real_type: u32,
}

impl ProtocolInspection {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let (words, extra) = row::<8>(text, 512, true, "protocol_inspection_size_invalid", "protocol_inspection_fields_missing")?;
        let version = decimal::<u32>(words[0])?;
        let result = Self { stamp: timestamp((&words[1..5]).try_into().unwrap())?, received_ns: decimal(words[5])?,
            adapter_type: decimal(words[6])?, real_type: decimal(words[7])? };
        if version != 1 || result.stamp.instance == 0 || result.received_ns == 0 || extra {
            return Err("protocol_inspection_invalid");
        }
        Ok(result)
    }
}

pub(super) struct WiredRechargeObservation {
    stamp: Stamp,
    received_ns: u64,
    pub(super) source_eligible: bool,
    pub(super) actively_charging: bool,
}

impl WiredRechargeObservation {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let (words, extra) = row::<8>(text, 512, true, "wired_recharge_size_invalid",
            "wired_recharge_fields_missing")?;
        let observation = Self {
            stamp: timestamp((&words[1..5]).try_into().unwrap())?,
            received_ns: decimal(words[5])?,
            source_eligible: flag(words[6], "wired_recharge_source_invalid")?,
            actively_charging: flag(words[7], "wired_recharge_status_invalid")?,
        };
        if words[0] != "1" || extra || observation.stamp.instance == 0
            || observation.received_ns == 0
            || (observation.actively_charging && !observation.source_eligible)
        {
            return Err("wired_recharge_observation_invalid");
        }
        Ok(observation)
    }

    pub(super) fn matches(&self, before: &Context, after: &Context) -> bool {
        let admitted = |context: &Context| {
            context.provider_verified && context.state.compiled && quiescent(&context.state)
                && context.state.stamp == self.stamp
        };
        admitted(before) && admitted(after) && in_window(self.received_ns, before, after)
            && after.boottime_ns - before.boottime_ns <= 3_000_000_000
    }
}

#[derive(Debug)]
pub(super) struct MiFc2Observation {
    stamp: Stamp,
    pub(super) received_ns: u64,
    pub(super) online: bool,
    pub(super) real_type: u32,
    pub(super) second_pdo: bool,
    pub(super) pd_state: u32,
    pub(super) uvdm_state: u32,
    pub(super) svid: u16,
    pub(super) verify_cache: Option<bool>,
    pub(super) firmware_verified: Option<bool>,
}

impl MiFc2Observation {
    pub(super) fn parse(text: &str) -> Result<Self> {
        const ERROR: &str = "mi_fc2_observation_invalid";
        let (words, extra) = row::<15>(text, 512, true, ERROR, ERROR)?;
        let stamp = timestamp((&words[1..5]).try_into().unwrap())?;
        let received_ns = decimal(words[5])?;
        let online = flag(words[6], ERROR)?;
        let real_type = decimal(words[7])?;
        let second_pdo = decimal::<u32>(words[8])? != 0;
        let pd_state = decimal(words[9])?;
        let uvdm_state = decimal(words[10])?;
        let svid = decimal(words[11])?;
        // Adapter ID can identify an attached object. Check its representation.
        let adapter_id = decimal::<u32>(words[12])?;
        let verify_cache = flag(words[13], ERROR)?;
        let firmware_verified = flag(words[14], ERROR)?;
        let pd = (6..=8).contains(&real_type);
        let uvdm = online && pd && second_pdo && pd_state == 32 && uvdm_state != 0;
        let matches_adapter = uvdm && svid == 0x2717;

        if words[0] != "1" || extra || stamp.instance == 0 || received_ns == 0
            || (!online && real_type != 0)
            || ((!online || !pd) && second_pdo)
            || (!second_pdo && pd_state != 0)
            || (pd_state != 32 && uvdm_state != 0) || uvdm_state > 9
            || (!uvdm && svid != 0)
            || (!matches_adapter && (adapter_id != 0 || verify_cache || firmware_verified))
        {
            return Err(ERROR);
        }
        Ok(Self { stamp, received_ns, online, real_type, second_pdo, pd_state, uvdm_state, svid,
            verify_cache: matches_adapter.then_some(verify_cache),
            firmware_verified: matches_adapter.then_some(firmware_verified) })
    }

    pub(super) fn matches(&self, before: &Context, after: &Context) -> bool {
        before.provider_verified && after.provider_verified && same_running_system(before, after)
            && before.state.stamp == self.stamp && after.state.stamp == self.stamp
            && (before.boottime_ns..=after.boottime_ns).contains(&self.received_ns)
    }
}

pub(super) fn parse_oem_usb_class(text: &str) -> Result<u32> {
    if !(2..=11).contains(&text.len()) {
        return Err("protocol_inspection_class_invalid");
    }
    decimal(text.strip_suffix('\n').ok_or("protocol_inspection_class_invalid")?)
}

pub(super) fn oem_usb_type_name(kind: u32) -> &'static str {
    match kind {
        0 => "Unknown",
        1 => "SDP",
        2 => "DCP",
        3 => "CDP",
        4 => "ACA",
        5 => "Type-C",
        6 => "PD",
        7 => "PD_DRP",
        8 => "PD_PPS",
        9 => "Apple_Brick_ID",
        0x80 => "HVDCP",
        0x81 => "HVDCP_3",
        0x82 => "HVDCP_3P5",
        0x83 => "USB_FLOAT",
        0x84 => "HVDCP_3_CLASSB",
        _ => "Unrecognized",
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Context {
    pub(super) provider_verified: bool,
    pub(super) kernel_release: String,
    pub(super) boot_id: String,
    pub(super) state: State,
    pub(super) boottime_ns: u64,
}

pub(super) fn same_running_system(before: &Context, after: &Context) -> bool {
    !before.boot_id.is_empty() && before.boot_id == after.boot_id
        && !before.kernel_release.is_empty() && before.kernel_release == after.kernel_release
        && before.boottime_ns != 0 && before.boottime_ns <= after.boottime_ns
}

fn in_window(received_ns: u64, before: &Context, after: &Context) -> bool {
    received_ns != 0 && same_running_system(before, after)
        && (before.boottime_ns..=after.boottime_ns).contains(&received_ns)
}

fn quiescent(state: &State) -> bool {
    !state.live && !state.verified && !state.current_verified
}

impl ProtocolInspection {
    pub(super) fn matches(&self, before: &Context, after: &Context) -> bool {
        let admitted = |context: &Context| {
            context.provider_verified && quiescent(&context.state) && context.state.stamp == self.stamp
        };
        self.stamp.instance != 0 && admitted(before) && admitted(after) && in_window(self.received_ns, before, after)
            && after.boottime_ns - before.boottime_ns <= 3_000_000_000
    }
}

#[derive(Debug)]
pub(super) struct Settings {
    pub(super) stamp: Stamp,
    pub(super) received_ns: u64,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) enabled: bool,
}

impl Settings {
    pub(super) fn parse(text: &str) -> Result<Self> {
        let (words, extra) = row::<9>(text, 4096, false, "settings_size_invalid", "settings_fields_missing")?;
        let version = decimal::<u32>(words[0])?;
        let settings = Self {
            stamp: timestamp((&words[1..5]).try_into().unwrap())?, received_ns: decimal(words[5])?,
            enabled: flag(words[6], "settings_invalid")?, start: decimal(words[7])?, end: decimal(words[8])?,
        };
        if version != 1 || extra || settings.stamp.instance == 0 || settings.received_ns == 0
            || settings.start > settings.end || settings.end > 100
        {
            return Err("settings_invalid");
        }
        Ok(settings)
    }

    pub(super) fn matches(&self, before: &Context, after: &Context) -> bool {
        let admitted = |context: &Context| {
            context.provider_verified && context.state.compiled && quiescent(&context.state) && context.state.stamp == self.stamp
        };
        self.stamp.instance != 0 && admitted(before) && admitted(after) && in_window(self.received_ns, before, after)
            && after.boottime_ns - self.received_ns <= 5_000_000_000
    }
}

#[derive(Debug)]
pub(super) struct Protection {
    pub(super) stamp: Stamp,
    pub(super) received_ns: u64,
    pub(super) enabled: bool,
    pub(super) moisture_reported: bool,
}

impl Protection {
    fn parse_words(words: &[&str; 8], invalid: &'static str) -> Result<(u32, Self)> {
        let version = decimal(words[0])?;
        let meta = Self {
            stamp: timestamp((&words[1..5]).try_into().unwrap())?, received_ns: decimal(words[5])?,
            enabled: flag(words[6], invalid)?, moisture_reported: flag(words[7], invalid)?,
        };
        Ok((version, meta))
    }

    pub(super) fn parse(text: &str) -> Result<Self> {
        let (words, extra) = row::<8>(text, 4096, false, "protection_size_invalid", "protection_fields_missing")?;
        let (version, protection) = Self::parse_words(&words, "protection_invalid")?;
        if version != 1 || extra || protection.stamp.instance == 0 || protection.received_ns == 0 {
            return Err("protection_invalid");
        }
        Ok(protection)
    }

    pub(super) fn matches(&self, before: &Context, after: &Context) -> bool {
        let admitted = |context: &Context| {
            context.provider_verified && context.state.protection_compiled && context.state.stamp == self.stamp
        };
        self.stamp.instance != 0 && admitted(before) && admitted(after) && in_window(self.received_ns, before, after)
            && after.boottime_ns - self.received_ns <= 5_000_000_000
    }
}

#[derive(Debug)]
pub(super) struct ProtectionCache {
    pub(super) protection: Protection,
    pub(super) faults: u32,
    pub(super) valid: bool,
    pub(super) wet_latched: bool,
    pub(super) input_suspend_readback: bool,
}

impl ProtectionCache {
    pub(super) fn parse(text: &str) -> Result<Self> {
        const INVALID: &str = "protection_cache_invalid";
        let (words, extra) = row::<13>(text, 4096, false, "protection_cache_size_invalid", "protection_cache_fields_missing")?;
        let (version, protection) = Protection::parse_words((&words[..8]).try_into().unwrap(), INVALID)?;
        let cache = Self {
            protection, faults: decimal(words[12])?, valid: flag(words[8], INVALID)?,
            wet_latched: flag(words[9], INVALID)?, input_suspend_readback: flag(words[10], INVALID)?,
        };
        // The kernel owns the dry interval. Validate its timestamp without
        // using it to infer permission to resume charging.
        decimal::<u64>(words[11])?;
        if version != 1 || extra || cache.protection.stamp.instance == 0 || cache.faults > 15
            || (cache.valid && cache.protection.received_ns == 0)
            || (cache.input_suspend_readback && (!cache.valid || (!cache.wet_latched && cache.faults == 0)))
        {
            return Err(INVALID);
        }
        Ok(cache)
    }
}

pub(super) fn preconfigured_cap_context_matches(before: &Context, after: &Context) -> bool {
    let admitted = |context: &Context| {
        context.provider_verified && context.state.compiled && quiescent(&context.state) && context.state.stamp.instance != 0
    };
    admitted(before) && admitted(after) && same_running_system(before, after) && before.state.stamp == after.state.stamp
        && after.boottime_ns - before.boottime_ns <= 10_000_000_000
        && after.state.enabled && after.state.start == 70 && after.state.end == 80
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mi_fc2_reports_shadow_values_without_promoting_them_to_authentication() {
        let sample = MiFc2Observation::parse("1 50 17 4 11 1000 1 8 9 32 4 10007 1234567 1 1\n").unwrap();
        assert_eq!(sample.verify_cache, Some(true));
        let report = super::super::report::protocol_mi_fc2(&sample);
        assert_eq!(report["matching_adapter_session_observed"], true);
        assert_eq!(report["firmware_pd_verified_reported"], true);
        assert!(report["authentication_completed"].is_null());
        assert!(report["negotiated_power_uw"].is_null());
        assert!(report.get("adapter_id").is_none());
        assert!(!report.to_string().contains("1234567"));

        let offline = MiFc2Observation::parse("1 50 17 4 11 1000 0 0 0 0 0 0 0 0 0\n").unwrap();
        assert_eq!(offline.verify_cache, None);
        assert_eq!(super::super::report::protocol_mi_fc2(&offline)["matching_adapter_session_observed"], false);
        for invalid in [
            "1 50 17 4 11 1000 0 8 9 32 4 10007 0 0 0",
            "1 50 17 4 11 1000 1 8 0 32 4 10007 0 0 0",
            "1 50 17 4 11 1000 1 8 9 32 10 10007 0 0 0",
            "1 50 17 4 11 1000 1 8 9 32 4 10007 0 2 0",
            "1 50 17 4 11 1000 1 8 9 32 4 4660 0 0 1",
            "1 50 17 4 11 1000 1 8 9 32 4 10007 0 0 0 \0",
            "1 50 17 4 11 1000 1 8 9 32 4 10007 0 0 0 1",
        ] {
            assert!(MiFc2Observation::parse(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn mi_fc2_result_refuses_reattach_firmware_restart_and_expired_samples() {
        let sample = MiFc2Observation::parse("1 50 17 4 11 1000 1 8 9 32 4 10007 0 1 0").unwrap();
        let before = Context { provider_verified: true, kernel_release: "test".into(), boot_id: "one".into(),
            state: State { stamp: sample.stamp, ..State::default() }, boottime_ns: 990 };
        let mut after = Context { boottime_ns: 1020, ..before.clone() };
        assert!(sample.matches(&before, &after));
        after.state.stamp.source += 1;
        assert!(!sample.matches(&before, &after));
        after.state.stamp = sample.stamp;
        after.state.stamp.firmware += 1;
        assert!(!sample.matches(&before, &after));
        after.state.stamp = sample.stamp;
        after.boottime_ns = 995;
        assert!(!sample.matches(&before, &after));
    }

    const QUIET: &str = "2 1 0 5 6 7 3 0 1 70 80 0 0 -5 0 none 1 0 0 0 0 250 4000000 -500000 0 0 1";

    #[test]
    fn keeps_both_state_versions_and_refuses_unbound_live_or_invalid_measurement_flags() {
        let state = State::parse(QUIET).unwrap();
        assert!(state.protection_compiled && state.compiled && !state.live && state.enabled);
        assert_eq!(state.stamp, Stamp { instance: 3, generation: 5, firmware: 6, source: 7 });
        assert_eq!((state.start, state.end, state.measured_current_ua), (70, 80, -500_000));
        assert!(!State::parse(&format!("1{}", &QUIET[1..])).unwrap().protection_compiled);
        let with = |index, value| {
            let mut tokens: Vec<_> = QUIET.split_ascii_whitespace().collect();
            tokens[index] = value;
            tokens.join(" ")
        };
        assert_eq!(State::parse(&with(2, "1")).err(), Some("control_state_binding_invalid"));
        assert_eq!(State::parse(&with(25, "1")).err(), Some("control_current_state_invalid"));
        assert_eq!(State::parse(&with(9, "101")).err(), Some("control_state_invalid"));
        assert_eq!(State::parse(&with(3, "+5")).err(), Some("control_state_number_invalid"));
    }

    #[test]
    fn preserves_separate_cached_standard_and_oem_protocol_values() {
        let cache = ProtocolState::parse("1 3 5 6 7 1 8 8 2000000000 5 6 7").unwrap();
        assert!(cache.cache_matches_epochs);
        assert_eq!((cache.raw, cache.standard_type), (8, 8));
        let unsupported = ProtocolState::parse("1 3 5 6 7 0 128 0 0 0 0 0").unwrap();
        assert!(!unsupported.cache_matches_epochs);
        assert_eq!(unsupported.raw, 0x80);
        assert!(ProtocolState::parse("1 3 5 6 7 1 8 8 2000000000 5 6 8").is_err());
        assert!(ProtocolState::parse("1 3 5 6 7 0 128 128 0 0 0 0").is_err());
        assert_eq!(parse_oem_usb_class("129\n").unwrap(), 0x81);
        assert!(parse_oem_usb_class("129").is_err());
        assert_eq!(oem_usb_type_name(0x81), "HVDCP_3");
        assert_eq!(oem_usb_type_name(9), "Apple_Brick_ID");
        assert_eq!(oem_usb_type_name(10), "Unrecognized");
    }

    #[test]
    fn requires_bound_and_fresh_readbacks_for_protocol_settings_and_protection() {
        let before = Context { provider_verified: true, kernel_release: "fixture".into(), boot_id: "boot".into(),
            state: State::parse(QUIET).unwrap(), boottime_ns: 1_000_000_000 };
        let mut after = Context { boottime_ns: 3_000_000_000, ..before.clone() };
        let protocol = ProtocolInspection::parse("1 3 5 6 7 2000000000 128 130").unwrap();
        let settings = Settings::parse("1 3 5 6 7 2000000000 1 70 80").unwrap();
        let protection = Protection::parse("1 3 5 6 7 2000000000 1 0").unwrap();
        assert_eq!((protocol.adapter_type, protocol.real_type), (128, 130));
        assert!(settings.enabled && protection.enabled && !protection.moisture_reported);
        assert!(protocol.matches(&before, &after));
        assert!(settings.matches(&before, &after));
        assert!(protection.matches(&before, &after));
        assert!(preconfigured_cap_context_matches(&before, &after));
        after.state.live = true;
        assert!(!settings.matches(&before, &after) && !protocol.matches(&before, &after));
        assert!(protection.matches(&before, &after));
        assert!(!preconfigured_cap_context_matches(&before, &after));
        after.state.live = false;
        after.boottime_ns = 7_000_000_001;
        assert!(!settings.matches(&before, &after) && !protection.matches(&before, &after));
        let cached = ProtectionCache::parse("1 3 5 6 7 2000000000 1 1 1 1 1 0 0").unwrap();
        assert!(cached.valid && cached.wet_latched && cached.input_suspend_readback);
        for invalid in ["-1", "+1", "invalid", "18446744073709551616"] {
            assert!(ProtectionCache::parse(&format!("1 3 5 6 7 2000000000 1 1 1 1 1 {invalid} 0")).is_err());
        }
        assert!(ProtectionCache::parse("1 3 5 6 7 2000000000 1 1 1 0 1 0 0").is_err());
    }
}
