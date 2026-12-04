// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::env;
use std::ffi::OsString;
use std::process::ExitCode;
use uke_control_qt_native::waydroid::{self, system};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Status,
    Version,
    Start(&'static str),
    Worker(&'static str),
    GoogleId,
}

fn action(words: &[OsString]) -> Result<Action, &'static str> {
    let variant = |value: &'_ OsString| -> Result<&'static str, &'static str> {
        match value.to_str() {
            Some("GAPPS") => Ok("GAPPS"),
            Some("VANILLA") => Ok("VANILLA"),
            _ => Err("invalid-request"),
        }
    };
    match words {
        [command] if command == "status" => Ok(Action::Status),
        [command] if command == "--version" => Ok(Action::Version),
        [command] if command == "google-id" => Ok(Action::GoogleId),
        [command, edition] if command == "start" => Ok(Action::Start(variant(edition)?)),
        [command, edition] if command == "worker" => Ok(Action::Worker(variant(edition)?)),
        _ => Err("invalid-request"),
    }
}

fn output(value: Value) {
    println!("{value}");
}

fn execute(action: Action) -> Result<bool, &'static str> {
    match action {
        Action::Status => {
            output(system::status());
            return Ok(true);
        }
        Action::Version => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            return Ok(true);
        }
        _ => (),
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err("administrator-required");
    }
    match action {
        Action::GoogleId => {
            output(system::google_id()?);
            Ok(true)
        }
        Action::Worker(edition) => {
            // The worker may start while the authorized invocation still has the lock.
            let _lock = system::lock(true)?;
            waydroid::install(&mut system::RealSystem(edition), edition)
        }
        Action::Start(edition) => {
            let _lock = system::lock(false)?;
            if system::busy() {
                output(json!({"started": false, "error": "installer-busy"}));
                return Ok(false);
            }
            let current = system::inspect();
            if !current.allows_variant(edition) {
                return Err("variant-conflict");
            }
            if !system::kernel_ready() || !system::profile_ready() {
                return Err("system-update-required");
            }
            if current.ready() {
                output(json!({"started": false, "already_ready": true}));
                return Ok(true);
            }
            if !current.managed {
                return Err("custom-installation");
            }
            system::start(edition)?;
            output(json!({"started": true}));
            Ok(true)
        }
        Action::Status | Action::Version => unreachable!(),
    }
}

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().skip(1).collect();
    match action(&words).and_then(execute) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            output(json!({"error": error}));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_only_the_existing_commands_and_edition_names() {
        assert_eq!(action(&["status".into()]), Ok(Action::Status));
        assert_eq!(action(&["--version".into()]), Ok(Action::Version));
        assert_eq!(action(&["start".into(), "GAPPS".into()]), Ok(Action::Start("GAPPS")));
        assert_eq!(action(&["worker".into(), "VANILLA".into()]), Ok(Action::Worker("VANILLA")));
        assert_eq!(action(&["google-id".into()]), Ok(Action::GoogleId));
        assert_eq!(action(&["start".into(), "gapps".into()]), Err("invalid-request"));
        assert_eq!(action(&["start".into(), "--now".into()]), Err("invalid-request"));
        assert_eq!(action(&["google-id".into(), "VANILLA".into()]), Err("invalid-request"));
    }
}
