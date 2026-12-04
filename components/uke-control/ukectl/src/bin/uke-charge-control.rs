// SPDX-License-Identifier: MIT

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    std::process::exit(ukectl::charge_backend::run_cli(&args));
}
