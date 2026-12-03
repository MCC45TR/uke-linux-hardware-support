// SPDX-License-Identifier: MIT

use std::process::ExitCode;
use uke_control_qt_native::application::apply_application_preset;

fn main() -> ExitCode {
    unsafe { libc::alarm(30) };
    let arguments = std::env::args_os().skip(1).collect::<Vec<_>>();
    let [unit, invocation, fingerprint, preset] = arguments.as_slice() else { return ExitCode::from(64) };
    let result = apply_application_preset(
        &unit.to_string_lossy(), &invocation.to_string_lossy(), &fingerprint.to_string_lossy(), &preset.to_string_lossy(),
    );
    println!("{result}");
    ExitCode::from(if result["error"] == "" { 0 } else { 69 })
}
