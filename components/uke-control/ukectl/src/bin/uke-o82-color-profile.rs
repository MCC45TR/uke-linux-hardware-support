// SPDX-License-Identifier: MIT

fn main() -> std::process::ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if matches!(args.first().and_then(|arg| arg.to_str()),
        Some("--check-factory" | "--factory-icc-preview" | "--factory-gamut-preview"))
    {
        use std::os::unix::process::CommandExt;
        let error = std::process::Command::new("/usr/libexec/uke-control/o82-factory-profile").args(&args).exec();
        eprintln!("O82 factory profile: {error}");
        return std::process::ExitCode::FAILURE;
    }
    if let Err(error) = ukectl::o82_color::run(&args) {
        eprintln!("O82 profile: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}
