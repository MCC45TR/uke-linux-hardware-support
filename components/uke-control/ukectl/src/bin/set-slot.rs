// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    match ukectl::update_status::select(&arguments) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => { eprintln!("uke-control set-slot: {error}"); std::process::ExitCode::FAILURE }
    }
}
