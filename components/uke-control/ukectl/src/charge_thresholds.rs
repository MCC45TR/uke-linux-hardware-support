// SPDX-License-Identifier: MIT

pub(crate) fn valid_enabled_thresholds(start: u32, end: u32) -> bool {
    (50..=95).contains(&start) && (55..=100).contains(&end) && start < end
}

pub(crate) fn validate(start: &str, end: &str) -> Result<(u32, u32), String> {
    let percent = |value| crate::state::decimal(value).ok().and_then(|value| u32::try_from(value).ok());
    match (percent(start), percent(end)) {
        (Some(start), Some(end)) if valid_enabled_thresholds(start, end) => Ok((start, end)),
        _ => Err("Use a start threshold of 50..95 and an end threshold of 55..100, with start below end".into()),
    }
}
