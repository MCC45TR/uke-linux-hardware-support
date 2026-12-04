// SPDX-License-Identifier: MIT

mod records;
mod entry;
pub use entry::run_cli;
mod night_alarm;
mod night_desktop_alarm;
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Stamp {
    instance: u64,
    generation: u32,
    firmware: u32,
    source: u32,
}
