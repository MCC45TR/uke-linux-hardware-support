// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::ExitCode;

use ukectl::super_swap::{Layout, Phase, SlotSelection, describe, early_role, inspect, install_name, map, prepare};

fn decimal(value: &OsStr, digits: usize) -> Option<u64> {
    let value = value.to_str()?;
    (!value.starts_with('0') && value.len() <= digits && value.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| value.parse().ok()).flatten()
}

fn render(value: serde_json::Value) -> Result<(), String> {
    println!("{}", serde_json::to_string_pretty(&value).map_err(|error| error.to_string())?);
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().collect();
    let (invoked, rest) = arguments.split_first().expect("process name");
    let path = Path::new(invoked).file_name().and_then(OsStr::to_str);
    let alias = match path {
        Some("inspect-fastboot-super.sh") => Some("inspect"),
        Some("early-super-policy.sh") => Some("policy"),
        Some("select-uke-super.sh") => Some("select"),
        Some("map-fastboot-swap.sh") => Some("map"),
        Some("prepare.sh") => Some("prepare"),
        _ => None,
    };
    let input: Vec<_> = alias.map(OsString::from).into_iter().chain(rest.iter().cloned()).collect();
    match run(&input) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            if !message.is_empty() {
                eprintln!("{message}");
            }
            ExitCode::from(code)
        }
    }
}

fn run(args: &[OsString]) -> Result<(), (u8, String)> {
    let [action, rest @ ..] = args else { return Err(usage()) };
    match action.to_str() {
        Some("inspect") => inspect_image(rest).map_err(|error| (1, format!("UKE_SUPER_REJECTED: {error}"))),
        Some("select") => physical(rest).map_err(|error| (1, format!("UKE_PHYSICAL_SUPER_REJECTED: {error}"))),
        Some("map") => mapped(rest).map_err(|error| (1, format!("UKE_SWAP_REJECTED: {error}"))),
        Some("prepare") => prepared(rest).map_err(|error| (1, format!("UKE_SUPER_SWAP_REJECTED: {error}"))),
        Some("policy") => {
            let [line] = rest else {
                return Err((1, "UKE_SUPER_ROLE_REJECTED: command line exceeds bounds".into()));
            };
            let role = line.to_str().ok_or("invalid command line").and_then(early_role)
                .map_err(|error| (1, format!("UKE_SUPER_ROLE_REJECTED: {error}")))?;
            println!("{}", role.name());
            Ok(())
        }
        Some("name") => {
            let [date] = rest else { return Err(usage()) };
            let archive = date.to_str().and_then(install_name).ok_or_else(invalid_layout)?;
            println!("{archive}");
            Ok(())
        }
        Some("layout") => {
            let (bytes, phase) = match rest {
                [bytes] => (bytes, Phase::Ready),
                [bytes, phase] => (bytes, phase.to_str().and_then(Phase::parse).ok_or_else(invalid_layout)?),
                _ => return Err(usage()),
            };
            let bytes = decimal(bytes, 13).ok_or_else(invalid_layout)?;
            let layout = Layout::new(bytes, phase).map_err(|_| invalid_layout())?;
            render(layout.json()).map_err(|error| (1, error))
        }
        Some("seed") => {
            let [rescue, minimum] = rest else { return Err(usage()) };
            let rescue = decimal(rescue, 12).ok_or_else(invalid_layout)?;
            let minimum = decimal(minimum, 13).ok_or_else(invalid_layout)?;
            let layout = Layout::seed(rescue, minimum).map_err(|_| invalid_layout())?;
            render(layout.json()).map_err(|error| (1, error))
        }
        _ => Err(usage()),
    }
}

fn invalid_layout() -> (u8, String) {
    (2, String::new())
}

fn usage() -> (u8, String) {
    (2, "Usage: uke-super-swap name DDMMYY | layout SUPER_BYTES [ready|seed|growing] | seed RESCUE_BYTES MINIMUM_SUPER_BYTES | inspect OPTIONS | policy CMDLINE | select OPTIONS | map OPTIONS | prepare OPTIONS".into())
}

fn physical(args: &[OsString]) -> Result<(), String> {
    let verify = match args {
        [option] if option == "--identity-only" => false,
        [option] if option == "--inspect-ready" => true,
        _ => return Err("expected --identity-only or --inspect-ready".into()),
    };
    render(describe(verify).map_err(|error| error.to_string())?)
}

fn mapped(args: &[OsString]) -> Result<(), String> {
    let (input, verify) = match args {
        [input] => (input, false),
        [option, input] if option == "--verify" => (input, true),
        _ => return Err("run as root with [--verify] and one super block device".into()),
    };
    render(map(Path::new(input), verify).map_err(|error| error.to_string())?)
}

fn prepared(args: &[OsString]) -> Result<(), String> {
    let candidate = match args {
        [option] if option == "--prepare" => None,
        [option, candidate] if option == "--verify" => Some(Path::new(candidate)),
        _ => return Err("expected --prepare or --verify DEVICE".into()),
    };
    if let Some(receipt) = prepare(candidate).map_err(|error| error.to_string())? {
        render(receipt)?;
    }
    Ok(())
}

fn inspect_image(args: &[OsString]) -> Result<(), String> {
    match args {
        [method, device] if method == "--block" => render(inspect::block(device).map_err(|error| error.to_string())?.json()),
        [method, capacity, file, optional @ ..] if method == "--image" && optional.len() <= 2 => {
            let capacity = decimal(capacity, 13).ok_or("unsupported capacity or phase")?;
            let phase = match optional.first() {
                Some(value) if !value.is_empty() => value.to_str().and_then(Phase::parse).ok_or("unsupported capacity or phase")?,
                _ => Phase::Ready,
            };
            let slots = match optional.get(1) {
                Some(value) if !value.is_empty() => value.to_str().and_then(SlotSelection::parse).ok_or("invalid slot selection")?,
                _ => SlotSelection::All,
            };
            render(inspect::image(file, capacity, phase, slots).map_err(|error| error.to_string())?.json())
        }
        _ => Err("usage: inspect --image SUPER_BYTES FILE | --block DEVICE".into()),
    }
}
