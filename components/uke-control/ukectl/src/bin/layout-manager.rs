// SPDX-License-Identifier: MIT

use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).collect::<Vec<_>>();
    match ukectl::layout::helper(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("uke-control layout: {error}");
            ExitCode::FAILURE
        }
    }
}
