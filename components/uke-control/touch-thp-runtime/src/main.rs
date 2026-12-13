// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::ExitCode;

use uke_touch_thp::{core::TouchCore, daemon};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match daemon::launch(&args, TouchCore::new) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
