// SPDX-License-Identifier: MIT

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [operation] => ukectl::brightness_curve::run(operation),
        _ => Err("Usage: brightness-curve OPERATION".into()),
    };
    match result {
        Ok(message) => { if let Some(message) = message { println!("{message}"); } ExitCode::SUCCESS }
        Err(error) => { eprintln!("uke-control brightness curve: {error}"); ExitCode::FAILURE }
    }
}
