// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    match ukectl::boot_notice::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("uke-boot-notify: {error}");
            ExitCode::FAILURE
        }
    }
}
