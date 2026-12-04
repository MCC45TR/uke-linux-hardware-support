// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    std::process::ExitCode::from(ukectl::update_status::status(&arguments))
}
