// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Duration;

use super::{capabilities, collect, service, ModelSession};

const HELP: &str = "uke-battery [--inventory] [--watch 1..120] [--interval-seconds 5..60] [--sysfs-root DIR]\nuke-battery --capabilities | --daemon\nRead-only; no charging control. Default interval: 30 seconds.";

struct Options {
    root: PathBuf,
    samples: u32,
    interval: u32,
    inventory: bool,
    daemon: bool,
}

enum Request {
    Help, Capabilities, Run(Options),
}

fn parse(mut arguments: impl Iterator<Item = OsString>) -> io::Result<Request> {
    let mut options = Options { root: "/sys".into(), samples: 1, interval: 30, inventory: false, daemon: false };
    let count = |value: &OsStr, min, max, error| {
        value.to_str().filter(|value| !value.starts_with('+')).and_then(|value| value.parse::<u32>().ok())
            .filter(|value| (min..=max).contains(value)).ok_or_else(|| io::Error::other(error))
    };
    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--sysfs-root") => {
                options.root = arguments.next().ok_or_else(|| io::Error::other("unknown or incomplete option"))?.into();
            }
            Some("--watch") => {
                let value = arguments.next().ok_or_else(|| io::Error::other("unknown or incomplete option"))?;
                options.samples = count(&value, 1, 120, "watch count must be 1..120")?;
            }
            Some("--interval-seconds") => {
                let value = arguments.next().ok_or_else(|| io::Error::other("unknown or incomplete option"))?;
                options.interval = count(&value, 5, 60, "interval must be 5..60 seconds")?;
            }
            Some("--inventory") => options.inventory = true,
            Some("--daemon") => options.daemon = true,
            Some("--capabilities") => return Ok(Request::Capabilities),
            Some("--help") => return Ok(Request::Help),
            _ => return Err(io::Error::other("unknown or incomplete option")),
        }
    }
    if options.daemon && (options.root.as_os_str() != OsStr::new("/sys") || options.inventory
        || options.samples != 1 || options.interval != 30)
    {
        return Err(io::Error::other("daemon requires the real sysfs provider and fixed cadence"));
    }
    Ok(Request::Run(options))
}

fn execute(request: Request) -> io::Result<()> {
    let mut output = io::stdout().lock();
    match request {
        Request::Help => writeln!(output, "{HELP}"),
        Request::Capabilities => writeln!(output, "{}", capabilities()),
        Request::Run(options) if options.daemon => {
            drop(output);
            service::serve()
        }
        Request::Run(options) => {
            let mut models = ModelSession::new(None);
            let mut bytes = 0;
            for index in 0..options.samples {
                let record = collect(&options.root, &mut models, options.inventory)?.to_string();
                bytes += record.len() + 1;
                if bytes > 4 * 1024 * 1024 {
                    return Err(io::Error::other("session output limit reached"));
                }
                writeln!(output, "{record}")?;
                output.flush()?;
                if index + 1 < options.samples {
                    std::thread::sleep(Duration::from_secs(u64::from(options.interval)));
                }
            }
            Ok(())
        }
    }
}

pub fn run() -> u8 {
    if let Err(error) = parse(std::env::args_os().skip(1)).and_then(execute) {
        eprintln!("uke-battery: {error}");
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_read_only_cli_limits_and_daemon_admission() {
        let parse = |arguments: &[&str]| parse(arguments.iter().copied().map(OsString::from));
        assert!(matches!(parse(&["--watch", "120", "--interval-seconds", "5"]), Ok(Request::Run(_))));
        assert!(matches!(parse(&["--capabilities", "--unknown"]), Ok(Request::Capabilities)));
        for arguments in [
            &["--watch", "121"][..], &["--watch", "+2"], &["--interval-seconds", "4"],
            &["--sysfs-root"], &["--daemon", "--inventory"], &["--daemon", "--sysfs-root", "/sys/"],
        ] {
            assert!(parse(arguments).is_err());
        }
        assert!(matches!(parse(&["--daemon"]), Ok(Request::Run(Options { daemon: true, .. }))));
    }
}
