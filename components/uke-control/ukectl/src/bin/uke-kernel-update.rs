// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(ukectl::kernel_update::run())
}
