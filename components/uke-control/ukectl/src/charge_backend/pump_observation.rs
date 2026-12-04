// SPDX-License-Identifier: MIT

use std::ffi::CStr;

use super::platform::Sysfs;
use super::records::{parse_oem_usb_class, same_running_system, Context};
use super::session::IoResult;

const WINDOW_NS: u64 = 3_000_000_000;
const FIELDS: [&CStr; 6] = [
    c"uke_oem_charge_pump_mode_raw",
    c"uke_oem_charge_pump_primary_raw",
    c"uke_oem_charge_pump_secondary_raw",
    c"uke_oem_charge_pump_primary_ibus_raw",
    c"uke_oem_charge_pump_secondary_ibus_raw",
    c"uke_oem_charge_pump_vbus_raw",
];

pub(super) struct PumpObservation {
    pub(super) values: [u32; 6],
    pub(super) window_ns: u64,
}

trait PumpSource {
    fn has_field(&self, name: &CStr) -> bool;
    fn read_field(&mut self, name: &CStr) -> IoResult<String>;
    fn context(&mut self) -> IoResult<Context>;
}

impl PumpSource for Sysfs {
    fn has_field(&self, name: &CStr) -> bool { self.has_attribute(name) }
    fn read_field(&mut self, name: &CStr) -> IoResult<String> { self.attribute(name) }
    fn context(&mut self) -> IoResult<Context> { Sysfs::context(self) }
}

fn observation_window(start: &Context, now: &Context, previous_ns: u64) -> Option<u64> {
    if !start.provider_verified || !now.provider_verified || !same_running_system(start, now)
        || start.state.stamp.instance == 0 || start.state.stamp != now.state.stamp
        || start.state.invalidation_ns != now.state.invalidation_ns || now.boottime_ns < previous_ns
    {
        return None;
    }
    let elapsed = now.boottime_ns - start.boottime_ns;
    (elapsed <= WINDOW_NS).then_some(elapsed)
}

fn collect(io: &mut impl PumpSource, before: &Context, after_mi: &Context) -> Option<PumpObservation> {
    let mut window_ns = observation_window(before, after_mi, before.boottime_ns)?;
    // Probe filenames without invoking firmware when any field is unsupported.
    if !FIELDS.iter().all(|field| io.has_field(field)) { return None; }

    let mut previous_ns = after_mi.boottime_ns;
    let mut values = [0; FIELDS.len()];
    for (index, field) in FIELDS.into_iter().enumerate() {
        if window_ns == WINDOW_NS { return None; }
        let value = parse_oem_usb_class(&io.read_field(field).ok()?).ok()?;
        if (matches!(index, 1 | 2) && value > 1) || value > i32::MAX as u32 {
            return None;
        }
        let after = io.context().ok()?;
        window_ns = observation_window(before, &after, previous_ns)?;
        values[index] = value;
        previous_ns = after.boottime_ns;
    }
    Some(PumpObservation { values, window_ns })
}

pub(super) fn read(io: &mut Sysfs, before: &Context, after_mi: &Context) -> Option<PumpObservation> {
    collect(io, before, after_mi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::charge_backend::{records::State, Stamp};

    #[derive(Default)]
    struct Fixture {
        reads: usize,
        missing: Option<usize>,
        source_changed_after: Option<usize>,
        stale_after: Option<usize>,
        invalidation_after: Option<usize>,
        bad_value: Option<(usize, &'static str)>,
    }

    fn context(boottime_ns: u64) -> Context {
        Context { provider_verified: true, kernel_release: "test".into(), boot_id: "boot".into(),
            state: State { stamp: Stamp { instance: 1, generation: 2, firmware: 3, source: 4 },
                ..State::default() }, boottime_ns }
    }

    impl PumpSource for Fixture {
        fn has_field(&self, name: &CStr) -> bool {
            self.missing.is_none_or(|index| name != FIELDS[index])
        }
        fn read_field(&mut self, name: &CStr) -> IoResult<String> {
            assert_eq!(name, FIELDS[self.reads]);
            let index = self.reads;
            self.reads += 1;
            Ok(self.bad_value.filter(|bad| bad.0 == index)
                .map_or_else(|| format!("{}\n", [2, 1, 0, 500, 0, 9000][index]), |bad| bad.1.into()))
        }
        fn context(&mut self) -> IoResult<Context> {
            let mut state = context(1000 + 100 * self.reads as u64);
            if self.source_changed_after == Some(self.reads) { state.state.stamp.source += 1; }
            if self.invalidation_after == Some(self.reads) { state.state.invalidation_ns += 1; }
            if self.stale_after == Some(self.reads) { state.boottime_ns += WINDOW_NS; }
            Ok(state)
        }
    }

    fn capture(io: &mut Fixture) -> Option<PumpObservation> {
        collect(io, &context(900), &context(1000))
    }

    #[test]
    fn whole_observation_contains_six_raw_fields_in_one_source_window() {
        let mut io = Fixture::default();
        let sample = capture(&mut io).unwrap();
        assert_eq!(io.reads, 6);
        assert_eq!(sample.values, [2, 1, 0, 500, 0, 9000]);
        assert_eq!(sample.window_ns, 700);
    }

    #[test]
    fn one_missing_field_skips_all_pump_firmware_reads() {
        for index in 0..FIELDS.len() {
            let mut io = Fixture { missing: Some(index), ..Fixture::default() };
            assert!(capture(&mut io).is_none());
            assert_eq!(io.reads, 0);
        }
    }

    #[test]
    fn source_loss_stops_after_the_first_observed_change() {
        for count in 1..=FIELDS.len() {
            let mut io = Fixture { source_changed_after: Some(count), ..Fixture::default() };
            assert!(capture(&mut io).is_none());
            assert_eq!(io.reads, count);
        }
    }

    #[test]
    fn invalid_typed_values_and_expired_windows_are_discarded() {
        for mut io in [
            Fixture { stale_after: Some(2), ..Fixture::default() },
            Fixture { invalidation_after: Some(2), ..Fixture::default() },
            Fixture { bad_value: Some((1, "4294967274\n")), ..Fixture::default() },
            Fixture { bad_value: Some((1, "2\n")), ..Fixture::default() },
        ] {
            assert!(capture(&mut io).is_none());
            assert_eq!(io.reads, 2);
        }
    }
}
