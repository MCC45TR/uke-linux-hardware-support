// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    ukectl::speaker_preflight::run_cli(&args).into()
}
