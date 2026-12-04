// SPDX-License-Identifier: GPL-2.0-only

fn main() -> std::process::ExitCode {
    match uke_speaker_runtime::cache::run_cli() {
        Ok(message) => {
            println!("{message}");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
