// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    ExitCode::from(ukectl::pogo_desktop::run(&arguments))
}
