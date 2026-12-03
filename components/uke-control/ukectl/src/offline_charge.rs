// SPDX-License-Identifier: MIT

mod screen;
mod policy;
mod sampler;
mod input;
mod entry;

pub use entry::run;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Snapshot {
    valid: bool,
    input_known: bool,
    online: bool,
    power_estimated: bool,
    percent: i32,
    status: Vec<u8>,
    health: Vec<u8>,
    power_uw: Option<i64>,
    temperature_decic: Option<i64>,
    full_seconds: Option<i64>,
}
