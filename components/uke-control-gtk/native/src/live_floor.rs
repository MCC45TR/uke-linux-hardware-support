// SPDX-License-Identifier: MIT
//! The running driver advertises the active floor and its current upper
//! bound. This interface is distinct from the persisted ukectl setting.
use std::io::Read;

pub const NODE: &str = "/sys/class/misc/uke-keyboard-panel/vrr_floor";

fn parse(text: &str) -> Option<(u32, u32)> {
    let (current, maximum) = text.trim().split_once(' ')?;
    let current = current.parse::<u32>().ok()?;
    let maximum = maximum.parse::<u32>().ok()?;
    (maximum < 144 && (30..=maximum).contains(&current)).then_some((current, maximum))
}

pub fn read() -> Option<(u32, u32)> {
    let mut text = String::new();
    std::fs::File::open(NODE)
        .ok()?
        .take(32)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() < 32).then(|| parse(&text)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_active_driver_limits() {
        assert_eq!(parse("30 143\n"), Some((30, 143)));
        for bad in [
            "",
            "0 143",
            "29 90",
            "60 59",
            "30 144",
            "30 90 120",
            "30 20",
        ] {
            assert_eq!(parse(bad), None);
        }
    }
}
