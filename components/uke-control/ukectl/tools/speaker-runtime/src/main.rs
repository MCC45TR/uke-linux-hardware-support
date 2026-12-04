// SPDX-License-Identifier: GPL-2.0-only

fn main() {
    std::process::exit(uke_speaker_runtime::run_cli(std::env::args_os().skip(1)));
}
