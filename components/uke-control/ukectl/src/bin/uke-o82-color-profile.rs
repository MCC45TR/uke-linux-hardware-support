// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if let Err(error) = ukectl::o82_color::run(&args) {
        eprintln!("O82 profile: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
