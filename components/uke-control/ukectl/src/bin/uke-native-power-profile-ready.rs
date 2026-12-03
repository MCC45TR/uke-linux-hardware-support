// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    match ukectl::power_profile_ready::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Native profile handoff: {error}");
            ExitCode::FAILURE
        }
    }
}
