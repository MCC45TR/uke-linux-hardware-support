// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    match ukectl::touchpad::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Uke virtual touchpad: {error}");
            ExitCode::FAILURE
        }
    }
}
