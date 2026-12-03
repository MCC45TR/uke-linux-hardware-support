// SPDX-License-Identifier: MIT

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(ukectl::usb_gadget::run(std::env::args_os().skip(1)))
}
