// SPDX-License-Identifier: GPL-2.0-or-later

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(ukectl::selinux_abi::run(std::env::args_os().skip(1)))
}
