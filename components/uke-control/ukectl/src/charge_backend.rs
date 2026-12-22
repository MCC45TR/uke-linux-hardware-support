// SPDX-License-Identifier: MIT

mod records;
mod entry;
pub use entry::run_cli;
mod night_alarm;
mod night_desktop_alarm;
mod session_alarm;
pub use session_alarm::report as session_alarm_report;
mod night_hold;
mod night_schedule;
mod night_watch;
mod policy;
mod profile;
mod platform;
mod pump_observation;
mod report;
mod session;

type Result<T> = std::result::Result<T, &'static str>;

impl From<crate::battery_collector::Epoch> for Stamp {
    fn from(epoch: crate::battery_collector::Epoch) -> Self {
        Self { instance: epoch.instance, generation: epoch.generation, firmware: epoch.firmware, source: epoch.source }
    }
}

pub(crate) fn offline_charge_limits(text: &[u8], epoch: crate::battery_collector::Epoch) -> Option<(u8, u8)> {
    let settings = records::Settings::parse(std::str::from_utf8(text).ok()?).ok()?;
    let age = platform::now().ok()?.checked_sub(settings.received_ns)?;
    if settings.stamp != Stamp::from(epoch) || !settings.enabled || age > 5_000_000_000
        || !crate::charge_thresholds::valid_enabled_thresholds(settings.start, settings.end)
    {
        return None;
    }
    Some((settings.start as u8, settings.end as u8))
}

pub(crate) fn offline_charge_source(text: &[u8], epoch: crate::battery_collector::Epoch) -> Option<&'static str> {
    let report = records::ProtocolInspection::parse(std::str::from_utf8(text).ok()?).ok()?;
    let age = platform::now().ok()?.checked_sub(report.received_ns)?;
    (report.stamp == Stamp::from(epoch) && age <= 3_000_000_000)
        .then(|| records::oem_usb_type_name(report.real_type))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Stamp {
    instance: u64,
    generation: u32,
    firmware: u32,
    source: u32,
}
