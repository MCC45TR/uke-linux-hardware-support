// SPDX-License-Identifier: MIT

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [] => ukectl::led_broker::run(None),
        [mode] => ukectl::led_broker::run(Some(mode)),
        _ => Err("Unknown LED service mode".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => { eprintln!("{error}"); ExitCode::FAILURE }
    }
}
