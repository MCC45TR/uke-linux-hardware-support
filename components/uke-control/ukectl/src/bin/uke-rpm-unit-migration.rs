// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match ukectl::rpm_unit_migration::run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Uke Control service migration: {error}");
            ExitCode::FAILURE
        }
    }
}
