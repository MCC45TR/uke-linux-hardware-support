// SPDX-License-Identifier: MIT

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [] => ukectl::torch::prepare_access(false),
        [argument] if argument == "--remove" => ukectl::torch::prepare_access(true),
        _ => Err("Unexpected torch permission argument".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => { eprintln!("{error}"); ExitCode::FAILURE }
    }
}
