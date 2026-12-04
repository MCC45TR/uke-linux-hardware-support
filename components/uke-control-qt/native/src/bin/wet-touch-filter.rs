// SPDX-License-Identifier: MIT

use std::env;
use std::process::ExitCode;
use uke_control_qt_native::wet_touch;

fn main() -> ExitCode {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(2);
    }
    let enabled = match arguments.as_slice() {
        [value] if value == "0" => false,
        [value] if value == "1" => true,
        _ => return ExitCode::from(2),
    };
    match wet_touch::device().and_then(|path| wet_touch::apply(&path, enabled)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
