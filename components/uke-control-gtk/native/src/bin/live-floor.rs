// SPDX-License-Identifier: MIT
//! Same driver transaction as Uke Control Qt 1.84.0. Only the live setting
//! is exposed here. The kernel rechecks timing and the old value under lock.
use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, process::ExitCode};
use uke_gtk_providers::live_floor::{read, NODE};

fn valid(state: Option<(u32, u32)>, old: u32, maximum: u32, hz: u32) -> bool {
    state == Some((old, maximum)) && old != hz && (30..=maximum).contains(&hz)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [old, maximum, hz] = args.as_slice() else {
        return ExitCode::from(64);
    };
    let parse = |arg: &std::ffi::OsString| arg.to_str()?.parse::<u32>().ok();
    let (Some(old), Some(maximum), Some(hz)) = (parse(old), parse(maximum), parse(hz)) else {
        return ExitCode::from(64);
    };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(77);
    }
    if !valid(read(), old, maximum, hz) {
        return ExitCode::FAILURE;
    }
    let Ok(mut node) = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(NODE)
    else {
        return ExitCode::FAILURE;
    };
    let request = format!("{old} {hz}\n");
    if node.write(request.as_bytes()).ok() == Some(request.len()) && read() == Some((hz, maximum)) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_unchanged_mode_and_fresh_explicit_request() {
        let state = Some((60, 119));
        assert!(valid(state, 60, 119, 30));
        assert!(valid(state, 60, 119, 119));
        assert!(!valid(None, 60, 119, 90));
        assert!(!valid(state, 59, 119, 90));
        assert!(!valid(state, 60, 120, 90));
        for hz in [29, 60, 120, 144] {
            assert!(!valid(state, 60, 119, hz));
        }
    }
}
