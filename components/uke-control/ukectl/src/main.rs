// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::OsStr;
use std::process::ExitCode;
use ukectl::{boot, output, root_capacity};

fn main() -> ExitCode {
    let mut operands = env::args_os().skip(1);
    let result = match (operands.next().as_deref(), operands.next()) {
        (None, None) => boot::run().map(|()| output::STARTUP_HUMAN.into()),
        (Some(arg), None) if arg == OsStr::new("verify-root-capacity") => root_capacity::verify(),
        _ => {
            output::error("Usage: ukectl [verify-root-capacity]", false, 64);
            return ExitCode::from(64);
        }
    };

    match result {
        Ok(receipt) => {
            println!("{receipt}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            output::error(&error, false, 1);
            ExitCode::FAILURE
        }
    }
}
