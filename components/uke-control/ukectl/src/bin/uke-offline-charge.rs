// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(ukectl::offline_charge::run())
}
