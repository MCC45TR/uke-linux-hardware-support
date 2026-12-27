// SPDX-License-Identifier: MIT

mod terminal;
mod keyboard_panel;
mod keep_windows;
mod projection;
mod fade;

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};
use serde_json::json;
use ukectl::{actions, arguments, audio_monitor, battery, boot, cdc, charge, charge_notice, charge_preview, cpu_boost, cvt, desktop, diagnostic, display, firmware, front_color, hardware, hdr_convert, help, nfc, output, overview,
    io_budget, iris_record, layout, lights, link, microphone, packages, plasma, plymouth, pm_qos, refresh, report, resize, rollback, root_capacity, roots, sensors, setup_cdc, ssc, swap, test_commands, thp, typec, update_status, usb, uvc_webcam, vrr, wake};

fn run(words: Vec<OsString>) -> Result<u8, (String, bool, u8)> {
    if let [group, action, rest @ ..] = words.as_slice() {
        let handler: Option<fn(&[OsString]) -> Result<u8, String>> = match (group.to_str(), action.to_str()) {
            (Some("display"), Some("external")) => Some(refresh::external::command),
            (Some("video"), Some("iris-240")) => Some(iris_record::high_rate::command),
            (Some("wifi"), Some("peak")) => Some(ukectl::wifi::peak::command),
            (Some("audio"), Some("share")) => Some(audio_monitor::share::command),
            _ => None,
        };
        if let Some(run) = handler { return run(rest).map_err(|e| (e, false, 1)); }
    }
    if words.first().is_some_and(|word| word == "mobile") && !matches!(words.get(1).and_then(|s| s.to_str()), Some("--help" | "-h")) {
        return ukectl::mobile::run(&words[1..]).map_err(|err| (err, false, 1));
    }
    if words.first().is_some_and(|word| word == "projection") {
        return projection::run(&words[1..]);
    }
    if let [group, action, file] = words.as_slice() {
        if group == "firmware" && action == "stage" && !file.as_encoded_bytes().starts_with(b"-") {
            let err = std::process::Command::new("/usr/libexec/uke-control/firmware-import")
                .env_clear().arg(file).exec();
            return Err((err.to_string(), false, 1));
        }
    }
    if let [group, action, ..] = words.as_slice() {
        if group == "usb" && matches!(action.to_str(), Some("mode" | "auto" | "lock" | "adb" | "serial" | "profile" | "trusted" | "capabilities" | "diagnose" | "default" | "share" | "image")) {
            let error = Command::new("/usr/libexec/uke-control/usb-session").args(&words[1..]).exec();
            return Err((error.to_string(), arguments::json_requested(&words), 1));
        }
    }
    if let [group, action, rest @ ..] = words.as_slice() {
        if group == "display" && action == "keep-windows-inside" {
            return keep_windows::command(rest).map_err(|error| (error, arguments::json_requested(&words), 1));
        }
    }
    if let [group, action, rest @ ..] = words.as_slice() {
        if group == "led" && action == "notifications" {
            return ukectl::led_notifications::command(rest).map(|_| 0).map_err(|err| (err, false, 1));
        }
    }
    if words.first().is_some_and(|word| word == "media") {
        return uke_immersive::command(&words[1..]).map_err(|message| (message, false, 1));
    }
    if let [group, action, rest @ ..] = words.as_slice() {
        if group == "display" && action == "fade" {
            return fade::command(rest).map_err(|error| (error.to_string(), arguments::json_requested(&words), 1));
        }
        if group == "display" && action == "keyboard-panel" {
            return keyboard_panel::command(rest).map_err(|error| (error.to_string(), arguments::json_requested(&words), 1));
        }
        if group == "display" && action == "content-refresh" && rest.first().is_none_or(|word| !matches!(word.to_str(), Some("--help" | "-h"))) {
            return refresh::command(rest).map_err(|(error, code)| (error, false, code));
        }
        if group == "video" && action == "hdr-to-sdr" {
            return hdr_convert::command(rest).map_err(|(error, code)| (error, false, code));
        }
        if group == "video" && action == "iris-record" {
            return iris_record::command(rest).map_err(|(error, code)| (error, false, code));
        }
        if group == "audio" && action == "monitor" {
            return audio_monitor::command(rest).map_err(|(error, code)| (error, false, code));
        }
        if group == "video" && action == "usb-webcam" {
            return uvc_webcam::command(rest).map_err(|(error, code)| (error, false, code));
        }
        if group == "thp" && action == "run" {
            if let Some((mode, program, args)) = thp::invocation(rest) {
                return thp::exec(mode, program, args).map_err(|message| (message, false, 1));
            }
        }
        if group == "cpu-boost" {
            if let Some((hint, program, args)) = cpu_boost::invocation(rest) {
                match action.to_str() {
                    Some("run") => return cpu_boost::launch(hint, program, args).map_err(|err| (err, false, 1)),
                    Some("in-unit") => return cpu_boost::in_unit(hint, program, args).map_err(|err| (err, false, 1)),
                    _ => {}
                }
            }
        }
    }
    if let [group, operation, rest @ ..] = words.as_slice() {
        if group == "io-budget" {
            if operation == "copy" {
                if let Some(result) = io_budget::copy(rest) {
                    return result.map_err(|message| (message, false, 1));
                }
            }
            if let Some(invocation) = io_budget::invocation(rest) {
                match operation.to_str() {
                    Some("run") => return io_budget::run(invocation).map_err(|message| (message, false, 1)),
                    Some("exec-in-scope") => {
                        return io_budget::exec_in_scope(invocation).map_err(|message| (message, false, 1));
                    }
                    Some("copy-in-scope") => {
                        return io_budget::copy_in_scope(invocation).map_err(|message| (message, false, 1));
                    }
                    _ => {}
                }
            }
        }
    }
    let json = arguments::json_requested(&words);
    let args = arguments::Arguments::parse(words).map_err(|error| (error.into(), json, 64))?;
    let usage = |message: String| (message, args.json, 64);
    let failed = |message: String| (message, args.json, 1);
    let version = env!("CARGO_PKG_VERSION");
    let command = args.words.first().map(|word| word.to_string_lossy());
    let group = command.as_deref().unwrap_or("");

    if args.version {
        if args.json {
            println!(r#"{{"program":"uke-control","version":"{version}","license":"MIT"}}"#);
        } else {
            println!("uke-control {version}\nLicense: MIT");
        }
        return Ok(0);
    }
    if args.help {
        print!("{}", help::render(group).map_err(usage)?);
        return Ok(0);
    }
    let group = if args.words.is_empty() {
        if args.json {
            return Err(usage("select a command for JSON output; use actions --json for frontend metadata".into()));
        }
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            print!("{}", help::render("").map_err(usage)?);
            return Ok(0);
        }
        "tui"
    } else {
        group
    };
    args.validate_operands().map_err(usage)?;
    let emit = |value: serde_json::Value| -> Result<(), (String, bool, u8)> {
        print!("{}", output::result(value.to_string().as_bytes(), args.json).map_err(failed)?);
        Ok(())
    };

    match group {
        "actions" => print!("{}", actions::command(&args.words[1..], args.json).map_err(usage)?),
        "audio" => return Err(usage(audio_monitor::USAGE.into())),
        "io-budget" => return Err(usage(io_budget::USAGE.into())),
        "cpu-boost" => return Err(usage(cpu_boost::USAGE.into())),
        "pm-qos" => match args.words.as_slice() {
            [_, action] if action == "status" => emit(pm_qos::status().map_err(failed)?)?,
            [_, action, operands @ ..] if action == "hold" => {
                let request = pm_qos::request(operands).ok_or_else(|| usage(pm_qos::USAGE.into()))?;
                emit(pm_qos::hold(request).map_err(failed)?)?;
            }
            _ => return Err(usage(pm_qos::USAGE.into())),
        },
        "thp" => match args.words.as_slice() {
            [_, action] if action == "status" => emit(thp::status().map_err(failed)?)?,
            [_, action, size, policy] if action == "set-size" => {
                let size = size.to_str().and_then(|size| size.parse::<u64>().ok())
                    .ok_or_else(|| usage(thp::USAGE.into()))?;
                let policy = policy.to_str().filter(|policy| matches!(*policy, "madvise" | "never"))
                    .ok_or_else(|| usage(thp::USAGE.into()))?;
                emit(thp::set_size(size, policy).map_err(failed)?)?;
            }
            _ => return Err(usage(thp::USAGE.into())),
        },
        "setup-cdc" => return setup_cdc::command(&args.words[1..]).map_err(failed),
        "--self-test" if args.words.len() == 1 => {
            swap::self_test().map_err(failed)?;
            emit(json!({"backend_self_test_passed": true, "device_access": false}))?;
        }
        "status" if args.words.len() == 1 => emit(overview::device_status().map_err(failed)?)?,
        "hardware" if args.words.len() == 2 && args.words[1] == "status" => {
            emit(hardware::snapshot(Path::new("/")).map_err(failed)?)?;
        }
        "hardware" if args.words.len() == 2 && args.words[1] == "variant" => {
            emit(hardware::variant::snapshot(Path::new("/")).map_err(failed)?)?;
        }
        "hardware" if (4..=5).contains(&args.words.len()) && args.words[1] == "runtime-pm" => {
            let interval = args.words.get(4).map(|word| word.to_str().and_then(|text| text.parse::<u32>().ok())
                .ok_or_else(|| usage("Invalid runtime PM sampling interval".into()))).transpose()?;
            emit(hardware::runtime_pm::snapshot(Path::new("/"), args.words[2].to_str().unwrap_or(""),
                args.words[3].to_str().unwrap_or(""), interval).map_err(failed)?)?;
        }
        "diagnostics" if args.words.len() == 2 && args.words[1] == "boot-events" => {
            let body = diagnostic::event_summary().map_err(failed)?;
            print!("{}", output::result(body.as_bytes(), args.json).map_err(failed)?);
        }
        "hardware" if args.words.len() == 2 && args.words[1] == "ufs-health" => {
            emit(hardware::ufs::health(Path::new("/")).map_err(failed)?)?;
        }
        "hardware" if args.words.len() == 4 && args.words[1] == "ufs-health" && args.words[2] == "sample" => {
            let interval = args.words[3].to_str().and_then(|text| text.parse::<u32>().ok())
                .ok_or_else(|| usage("Invalid UFS sampling interval".into()))?;
            emit(hardware::ufs::sample(Path::new("/"), interval).map_err(failed)?)?;
        }
        "diagnostics" => {
            if let Some(path) = diagnostic::command(&args.words[1..]).map_err(failed)? {
                print!("{}", output::result(path.as_bytes(), args.json).map_err(failed)?);
            }
        }
        "report" => match args.words.as_slice() {
            [_] => {
                let path = report::collect().map_err(failed)?;
                print!("{}", output::result(path.to_string_lossy().as_bytes(), args.json).map_err(failed)?);
            }
            [_, operation, directory] if operation == "show" => {
                emit(report::show(Path::new(directory)).map_err(failed)?)?;
            }
            [_, operation, before, after] if operation == "compare" => {
                emit(report::compare(Path::new(before), Path::new(after)).map_err(failed)?)?;
            }
            [_, destination, directory, target] if destination == "github" => {
                if args.json {
                    return Err(usage("--json supports local report commands. GitHub submission prints its issue URL".into()));
                }
                let result = report::submit(directory, target.to_str().unwrap_or("")).map_err(failed)?;
                print!("{}", String::from_utf8_lossy(&result));
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control report --help'".into())),
        },
        "display" => match args.words.as_slice() {
            [_, operation, rest @ ..] if operation == "cvt-rb3" => {
                let mode = cvt::rb3(rest).map_err(usage)?;
                if args.json {
                    println!("{mode}");
                } else {
                    println!("{}", mode["modeline"].as_str().expect("modeline is a string"));
                }
            }
            [_, operation] if operation == "sensor" => emit(front_color::status())?,
            [_, operation] if operation == "bits" => emit(display::bits(Path::new("/")).map_err(failed)?)?,
            [_, operation] if operation == "profiles" => emit(display::profiles(Path::new("/")).map_err(failed)?)?,
            [_, operation, words @ ..] if operation == "plan" => {
                let (bpc, excluded) = display::plan::arguments(words).map_err(|error| usage(error.into()))?;
                emit(display::plan::snapshot(bpc, &excluded).map_err(failed)?)?;
            }
            [_, operation, profile] if operation == "profile" => {
                let (status, receipt) = typec::profile(&profile.to_string_lossy()).map_err(failed)?;
                emit(receipt)?;
                return Ok(status);
            }
            [_, operation] if operation == "compression" => {
                emit(display::compression_status(Path::new("/")).map_err(failed)?)?;
            }
            [_, operation, value] if operation == "lane-limit" || operation == "compression" => {
                emit(display::set_link_control(operation.to_str().unwrap_or(""), value.to_str().unwrap_or(""))
                    .map_err(failed)?)?;
            }
            [_, operation] if operation == "vrr-min" => emit(vrr::status().map_err(failed)?)?,
            [_, operation, command] if operation == "vrr-min" && command == "status" => {
                emit(vrr::status().map_err(failed)?)?;
            }
            [_, operation, command] if operation == "vrr-min" && command == "configured" => {
                emit(vrr::configured().map_err(failed)?)?;
            }
            [_, operation, command, hz] if operation == "vrr-min" && command == "set" => {
                vrr::set(hz.to_str().unwrap_or("")).map_err(failed)?;
                emit(vrr::status().map_err(failed)?)?;
                eprintln!("Saved for the next boot. Restart to apply a changed minimum.");
            }
            [_, operation, ..] if operation == "vrr-min" => {
                return Err(failed("Usage: uke-control display vrr-min [status|set HZ]".into()));
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control display --help'".into())),
        },
        "sensors" => sensors::run(&args.words[1..], args.json).map_err(failed)?,
        "microphone" => {
            let (code, status) = microphone::command(&args.words[1..]).map_err(|(code, message)| (message, args.json, code))?;
            emit(status)?;
            return Ok(code);
        }
        "flashlight" | "led" => {
            let rgb = group == "led";
            let report = lights::query(rgb, &args.words[1..]).map_err(failed)?;
            if !args.json { println!("{}", if rgb { "Notification LED" } else { "Flashlight" }); }
            print!("{}", output::result(report.as_bytes(), args.json).map_err(failed)?);
        }
        "ethernet" => match args.words.as_slice() {
            [_, operation, name] if operation == "status" => {
                emit(link::ethernet_status(name.to_str().unwrap_or("")).map_err(failed)?)?;
            }
            [_, operation, name, profile] if operation == "profile" => {
                let (status, output) = link::ethernet_profile(name.to_str().unwrap_or(""), profile.to_str().unwrap_or(""))
                    .map_err(failed)?;
                print!("{}", output::result(output.as_bytes(), args.json).map_err(failed)?);
                return Ok(status);
            }
            [_, operation, name, seconds] if operation == "autosuspend" => {
                let seconds = seconds.to_str().and_then(|value| value.parse::<u32>().ok())
                    .ok_or_else(|| failed("Invalid Ethernet autosuspend duration".into()))?;
                emit(link::ethernet_autosuspend(name.to_str().unwrap_or(""), seconds).map_err(failed)?)?;
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control ethernet --help'".into())),
        },
        "cdc" => {
            let result = match args.words.as_slice() {
                [_, operation] if operation == "apply" => cdc::apply(),
                [_, operation, suffix @ ..] if suffix.len() <= 1 => {
                    let enabled = match operation.to_str() {
                        Some("on") => true,
                        Some("off") => false,
                        _ => return Err(usage("CDC setting must be on or off".into())),
                    };
                    if suffix.first().is_some_and(|option| option != "--persistent") {
                        return Err(usage("expected --persistent".into()));
                    }
                    cdc::set(enabled, !suffix.is_empty())
                }
                _ => return Err(usage("unknown command or arguments; see 'uke-control cdc --help'".into())),
            };
            let (code, report) = result.map_err(failed)?;
            print!("{}", output::result(report.as_bytes(), args.json).map_err(failed)?);
            return Ok(code);
        }
        "desktop" => match args.words.as_slice() {
            [_, operation] if operation == "status" => emit(desktop::status().map_err(failed)?)?,
            [_, operation] if operation == "plasma" => emit(plasma::status())?,
            [_, operation, value] if operation == "brightness-curve" => {
                let _ = Command::new("/usr/libexec/uke-control/brightness-curve").arg(value).exec();
                return Err(failed("The native brightness preference helper is missing".into()));
            }
            [_, feature, value] => {
                let (status, bytes) = plasma::set(feature.to_str().unwrap_or(""), value.to_str().unwrap_or(""))
                    .map_err(failed)?;
                print!("{}", output::result(&bytes, args.json).map_err(failed)?);
                return Ok(status);
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control desktop --help'".into())),
        },
        "channel" if args.words.get(1).is_some_and(|word| word == "status") && args.words.len() == 2 => {
            print!("{}", packages::channel_status(args.json).map_err(failed)?);
        }
        "channel" if args.words.get(1).is_some_and(|word| word == "select") => {
            let receipt = packages::select_repository(&args.words[2..], args.json)
                .map_err(|(message, code)| (message, args.json, code))?;
            print!("{receipt}");
        }
        "update" if args.words.get(1).is_some_and(|word| word == "health") => {
            let previous = match &args.words[2..] {
                [] => false,
                [boot] if boot == "current" => false,
                [boot] if boot == "previous" => true,
                _ => return Err(usage("Use update health [current|previous] [--json]".into())),
            };
            emit(diagnostic::boot_health(previous))?;
        }
        "update" if args.words.get(1).is_some_and(|word| word == "status") => {
            if args.words.len() != 2 { return Err(usage("status accepts no transaction options".into())); }
            let mut options = Vec::new();
            if args.json { options.push("--json".into()); }
            if unsafe { libc::geteuid() } == 0 { return Ok(update_status::status(&options)); }
            let _ = Command::new("/usr/bin/pkexec").arg("/usr/libexec/uke-control/update-status").args(options).exec();
            return Err(failed("The update-status helper is unavailable; install the matched uke-control package".into()));
        }
        "update" if args.words.get(1).is_some_and(|word| word == "select-slot") => {
            let [_, _, target, rest @ ..] = args.words.as_slice() else {
                return Err(usage("set-slot requires a, b or next".into()));
            };
            if !matches!(target.to_str(), Some("a" | "b" | "next")) { return Err(usage("Slot must be a, b or next".into())); }
            if args.json || rest.iter().any(|option| option == "--yes") {
                return Err(usage("set-slot uses human terminal output and explicit confirmation; JSON and --yes are not supported".into()));
            }
            if !matches!(rest, [] | [_]) || rest.first().is_some_and(|option| option != "--dry-run") {
                return Err(usage("Use set-slot a|b|next [--dry-run]".into()));
            }
            update_status::select(&args.words[2..]).map_err(failed)?;
        }
        "channel" | "update" => {
            if group == "channel" && args.words.get(1).is_some_and(|word| word == "sync") {
                if let Some(receipt) = packages::resume_sync(&args.words[2..], args.json)
                    .map_err(|(message, code)| (message, args.json, code))?
                {
                    print!("{receipt}");
                    return Ok(0);
                }
            }
            let receipt = packages::run_transaction(group, &args.words[1..], args.json)
                .map_err(|(message, code)| (message, args.json, code))?;
            print!("{receipt}");
        }
        "test" => {
            return test_commands::run(&args.words[1..], args.json).map_err(|(error, code)| (error, args.json, code));
        }
        "singleboot" | "multiboot" if args.words.len() == 2 && args.words[1] == "status" => {
            print!("{}", layout::status(args.json).map_err(failed)?);
        }
        "singleboot" | "multiboot" => {
            let dry_run = match args.words.as_slice() {
                [_] => false,
                [_, option] if option == "--dry-run" => true,
                _ => return Err(usage(format!("Expected {group} [status | --dry-run]"))),
            };
            if args.json { return Err(usage("--json requires singleboot status or multiboot status; the wizard is interactive".into())); }
            layout::run(group == "singleboot", dry_run).map_err(failed)?;
        }
        "resize" => {
            let mut command = match args.words.as_slice() {
                [_, object, option] if object == "system" && option == "--check" => vec!["--check".into()],
                [_, object] if object == "system" && !args.json => vec!["--interactive".into()],
                [_, object] if object == "system" => return Err(usage("--json requires resize system --check; preparation requires an interactive terminal".into())),
                _ => return Err(usage("expected resize system [--check]".into())),
            };
            if args.json {
                command.push("--json".into());
            }
            return Ok(resize::command(&command));
        }
        "wake" => match args.words.as_slice() {
            [_, operation] if operation == "check" => return Ok(u8::from(!wake::applicable())),
            [_, operation] if operation == "status" => emit(wake::status(Path::new("/sys"), None).map_err(failed)?)?,
            [_, operation, source] if operation == "status" => {
                let source = source.to_str().ok_or_else(|| failed("Unknown wake source".into()))?;
                emit(wake::status(Path::new("/sys"), Some(source)).map_err(failed)?)?;
            }
            [_, operation] if operation == "apply" => wake::apply().map_err(failed)?,
            [_, operation, source, state] if operation == "set" => {
                let enabled = match state.to_str() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(failed("Wake permission must be on or off".into())),
                };
                let source = source.to_str().ok_or_else(|| failed("Unknown wake source".into()))?;
                wake::set(source, enabled).map_err(failed)?;
                emit(wake::status(Path::new("/sys"), None).map_err(failed)?)?;
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control wake --help'".into())),
        },
        "cec" => {
            let syntax = "expected cec status|power-status|tv-name|audio-status|source-status|wake|active-source|standby /dev/cecN";
            let [_, operation, device] = args.words.as_slice() else {
                return Err(usage(syntax.into()));
            };
            let action = operation.to_str().and_then(ukectl::cec::Action::parse)
                .ok_or_else(|| usage(syntax.into()))?;
            emit(ukectl::cec::run(action, Path::new(device)).map_err(failed)?)?;
        }
        "wifi" => {
            let [_, operation, station, access_point, ssid] = args.words.as_slice() else {
                return Err(usage("expected wifi hotspot-profile STATION AP_INTERFACE SSID".into()));
            };
            let (Some(station), Some(access_point), Some(ssid)) =
                (station.to_str(), access_point.to_str(), ssid.to_str())
            else {
                return Err(usage("Wi-Fi profile arguments must be UTF-8".into()));
            };
            if operation != "hotspot-profile" {
                return Err(usage("expected wifi hotspot-profile STATION AP_INTERFACE SSID".into()));
            }
            let profile = ukectl::wifi::hotspot_profile(station, access_point, ssid).map_err(failed)?;
            if args.json {
                emit(serde_json::json!({
                    "schema": "org.uke.control.wifi-hotspot-profile.v1",
                    "channel": profile.channel,
                    "frequency_mhz": profile.frequency,
                    "matching_beacon_interval": profile.matching_beacon_interval,
                    "keyfile": profile.keyfile,
                }))?;
            } else {
                print!("{}", profile.keyfile);
            }
        }
        "usb" => match args.words.as_slice() {
            [_, operation, action, hub] if operation == "host-policy" => {
                let syntax = "expected usb host-policy status|block-new|restore usbN";
                let action = action.to_str().and_then(usb::host_policy::Action::parse)
                    .ok_or_else(|| usage(syntax.into()))?;
                let hub = hub.to_str().ok_or_else(|| usage(syntax.into()))?;
                emit(usb::host_policy::run(action, hub).map_err(failed)?)?;
            }
            [_, operation, state] if operation == "maintenance" => {
                let enabled = match state.to_str() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(usage("expected usb maintenance on|off".into())),
                };
                emit(ukectl::usb_gadget::set_maintenance(enabled).map_err(failed)?)?;
            }
            [_, operation, state] if operation == "webcam" => {
                let enabled = match state.to_str() {
                    Some("on") => true,
                    Some("off") => false,
                    _ => return Err(usage("expected usb webcam on|off".into())),
                };
                emit(ukectl::usb_gadget::set_webcam(enabled).map_err(failed)?)?;
            }
            [_, operation, device] if operation == "pen-share" => {
                ukectl::usb_gadget::share_pen(Path::new(device)).map_err(failed)?;
            }
            [_, operation] if operation == "status" => emit(usb::snapshot(Path::new("/")).map_err(failed)?)?,
            [_, operation, role] if operation == "role" => {
                let (status, receipt) = typec::role(&role.to_string_lossy()).map_err(failed)?;
                emit(receipt)?;
                return Ok(status);
            }
            [_, operation, command] if operation == "transition" && command == "status" => {
                emit(typec::transition_status().map_err(failed)?)?;
            }
            [_, operation, command] if operation == "transition" && command == "recover" => {
                emit(typec::transition_recover().map_err(failed)?)?;
            }
            [_, operation, name, policy] if operation == "power" => {
                emit(link::usb_power(name.to_str().unwrap_or(""), policy.to_str().unwrap_or(""))
                    .map_err(failed)?)?;
            }
            [_, operation] if operation == "watch" => usb::watch(30, args.json).map_err(failed)?,
            [_, operation, seconds] if operation == "watch" => {
                let seconds = seconds.to_str().filter(|seconds| seconds.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|seconds| seconds.parse::<u32>().ok())
                    .ok_or_else(|| failed("Invalid USB watch duration".into()))?;
                usb::watch(seconds.into(), args.json).map_err(failed)?;
            }
            _ => return Err(usage("unknown command or arguments; see 'uke-control usb --help'".into())),
        },
        "charge" => {
            let report = match args.words.as_slice() {
                [_, operation] if operation == "status" => return emit(charge::status().map_err(failed)?).map(|()| 0),
                [_, operation] if operation == "device-status" => return emit(charge_notice::device_status()).map(|()| 0),
                [_, operation] if operation == "notifications" => return charge_notice::run().map(|()| 0).map_err(failed),
                [_, operation] if operation == "modes" => {
                    if !args.json { println!("Charging modes"); }
                    return emit(charge_preview::modes()).map(|()| 0);
                }
                [_, operation, mode, optional @ ..] if operation == "plan" && optional.len() <= 1 => {
                    let plan = charge_preview::plan(mode.to_str().unwrap_or(""), optional.first()).map_err(failed)?;
                    if !args.json { println!("Charging plan"); }
                    return emit(plan).map(|()| 0);
                }
                [_, operation, probe] if operation == "protocol-inspect" && probe == "mi-fc2" =>
                    charge::query("protocol-mi-fc2"),
                [_, operation, value] if operation == "mode" => charge::request(value.to_str().unwrap_or("")),
                [_, operation, value] if operation == "limit" => charge::set_limit(value.to_str().unwrap_or("")),
                [_, operation, value] if operation == "night" => charge::set_night_mode(value),
                [_, operation, mode, optional @ ..] if operation == "night-schedule" && optional.len() <= 1 =>
                    charge::configure_night_schedule(mode, optional.first().map(OsString::as_os_str)),
                [_, operation, optional @ ..] if operation == "next-alarm" && optional.len() <= 1 => {
                    let value = optional.first().map(|v| v.to_str().ok_or_else(|| usage("Use HH:MM or clear".into()))).transpose()?;
                    return emit(ukectl::charge_backend::session_alarm_report(value).map_err(failed)?).map(|()| 0);
                }
                [_, operation] if operation == "night-status" =>
                    return emit(charge::night_schedule_status()).map(|()| 0),
                [_, operation, start, end] if operation == "thresholds" =>
                    charge::set_thresholds(start.to_str().unwrap_or(""), end.to_str().unwrap_or("")),
                [_, operation, path] if operation == "review" => charge::review(path),
                [_, operation] => match operation.to_str() {
                    Some("restore-current") => charge::request("profile-restore"),
                    Some("moisture-enable") => charge::enable_moisture(),
                    Some(mode @ ("enable-cap80" | "apply-cap80" | "apply-cap80-online")) => charge::request(mode),
                    Some(query @ ("admission" | "protocols" | "protocol-inspect" | "capabilities"
                        | "settings" | "protection" | "protection-status")) => charge::query(query),
                    _ => return Err(usage("unknown command or arguments; see 'uke-control charge --help'".into())),
                },
                _ => return Err(usage("unknown command or arguments; see 'uke-control charge --help'".into())),
            };
            let (status, bytes) = report.map_err(failed)?;
            print!("{}", output::result(&bytes, args.json).map_err(failed)?);
            return Ok(status);
        }
        "overview" if args.words.len() == 3 && args.words[1] == "--fixture" => {
            emit(overview::fixture(Path::new(&args.words[2])).map_err(failed)?)?;
        }
        "overview" => {
            let result = match args.words.as_slice() {
                [_] => overview::live(None, None),
                [_, domain] => overview::live(Some(domain.to_str().ok_or_else(|| failed("Unknown overview component".into()))?), None),
                [_, save, file] if save == "save" => overview::live(None, Some(Path::new(file))),
                [_, save, file, domain] if save == "save" => overview::live(
                    Some(domain.to_str().ok_or_else(|| failed("Unknown overview component".into()))?), Some(Path::new(file))),
                _ => return Err(usage("Invalid overview, capabilities, compare, support or roots arguments; see --help".into())),
            };
            emit(result.map_err(failed)?)?;
        }
        "compare" if args.words.len() == 3 => {
            emit(overview::compare(Path::new(&args.words[1]), Path::new(&args.words[2])).map_err(failed)?)?;
        }
        "support" if args.words.len() == 4 && args.words[1] == "export" => {
            emit(overview::export_support(Path::new(&args.words[2]), Path::new(&args.words[3])).map_err(failed)?)?;
        }
        "roots" => {
            let result = match args.words.as_slice() {
                [_, operation] if operation == "list" => roots::list(),
                [_, operation, uuid] if operation == "inspect" => {
                    let uuid = uuid.to_str().ok_or_else(|| failed("Use an exact partition UUID from roots list".into()))?;
                    roots::inspect(uuid)
                }
                _ => return Err(usage("Invalid overview, capabilities, compare, support or roots arguments; see --help".into())),
            };
            emit(result.map_err(failed)?)?;
        }
        "boot" if args.words.len() == 1 => {
            boot::run().map_err(failed)?;
            println!("{}", if args.json { output::STARTUP_JSON } else { output::STARTUP_HUMAN });
        }
        "verify-root-capacity" if args.words.len() == 1 => {
            let receipt = root_capacity::verify().map_err(failed)?;
            print!("{}", output::result(receipt.as_bytes(), args.json).map_err(failed)?);
        }
        "tui" => {
            if args.json {
                return Err(usage("tui requires a terminal; use actions --json for frontend metadata".into()));
            }
            return Ok(terminal::run(args.words.get(1..).unwrap_or_default()));
        }
        "swap" => {
            match args.words.get(1).and_then(|word| word.to_str()) {
                Some("status") if args.words.len() == 2 => {}
                Some("apply") if args.words.len() == 2 => swap::apply().map_err(failed)?,
                Some("ready") if args.words.len() == 2 => swap::ready().map_err(failed)?,
                Some("set") if args.words.len() == 3 => {
                    let policy = args.words[2].to_str().ok_or_else(|| failed("Expected an unsigned integer".into()))?;
                    swap::set(policy).map_err(failed)?;
                }
                _ => return Err(usage("unknown command or arguments; see 'uke-control swap --help'".into())),
            }
            print!("{}", swap::status(args.json).map_err(failed)?);
        }
        "inventory" => {
            let save = match args.words.as_slice() {
                [_] => false,
                [_, option] if option == "--refresh" => true,
                _ => return Err(usage("unknown command or arguments; see 'uke-control inventory --help'".into())),
            };
            let bytes = boot::inventory(save).map_err(failed)?;
            print!("{}", output::result(&bytes, args.json).map_err(failed)?);
        }
        "firmware" => {
            let result = match args.words.as_slice() {
                [_, operation] if operation == "status" => firmware::snapshot(Path::new("/")),
                [_, operation] if operation == "cdsp-probe" => firmware::cdsp_probe(),
                _ => return Err(usage("unknown command or arguments; see 'uke-control firmware --help'".into())),
            }.map_err(failed)?;
            print!("{}", output::result(result.to_string().as_bytes(), args.json).map_err(failed)?);
        }
        "battery" => {
            if let [_, operation] = args.words.as_slice() {
                if operation == "pen" {
                    emit(charge_notice::pen_snapshot().map_err(failed)?)?;
                    return Ok(0);
                }
                if operation == "gauge" {
                    emit(ukectl::battery_collector::read_fuel_gauge().map_err(|error| failed(error.to_string()))?)?;
                    return Ok(0);
                }
                if operation == "pen-dock" {
                    emit(ukectl::pen_dock::read(Path::new("/sys")).map_err(failed)?)?;
                    return Ok(0);
                }
            }
            let operation = match args.words.as_slice() {
                [_, operation] if operation == "status" => battery::View::Status,
                [_, operation] if operation == "health" => battery::View::Health,
                [_, operation] if operation == "cells" => battery::View::Cells,
                [_, operation] if operation == "protocol" => battery::View::Protocol,
                _ => return Err(usage("expected battery status|health|cells|protocol|pen|pen-dock|gauge".into())),
            };
            let (result, status) = battery::query(operation, args.json).map_err(failed)?;
            print!("{result}");
            return Ok(status);
        }
        "nfc" => {
            match args.words.as_slice() {
                [_, operation] if operation == "status" => {}
                [_, operation] if operation == "on" => nfc::set(true).map_err(failed)?,
                [_, operation] if operation == "off" => nfc::set(false).map_err(failed)?,
                _ => return Err(usage("expected nfc status|on|off".into())),
            }
            let status = nfc::status(Path::new("/sys")).map_err(failed)?;
            print!("{}", output::result(status.to_string().as_bytes(), args.json).map_err(failed)?);
        }
        "rollback" | "set" => {
            let policy = match (group, args.words.len(), args.words.get(1).and_then(|word| word.to_str())) {
                ("rollback", 2, Some("status")) => None,
                ("set", 2, Some("rollback-enforced")) => Some(rollback::Policy::Enforced),
                ("set", 2, Some("rollback-permissive")) => Some(rollback::Policy::Permissive),
                ("set", 2, Some("rollback-off")) => Some(rollback::Policy::Off),
                _ => return Err(usage("use rollback status or set rollback-enforced|rollback-permissive|rollback-off".into())),
            };
            print!("{}", rollback::command(policy, args.json).map_err(failed)?);
        }
        "capabilities" if args.words.len() == 1 => {
            let result = json!({
                "application_version": version,
                "commands": help::commands().collect::<Vec<_>>(),
                "hardware_controls_qualified": null,
                "metadata_only": true,
                "physical_acceptance": null,
                "read_only_components": overview::DOMAINS,
                "schema": "org.uke.control.capabilities.v1",
            });
            print!("{}", output::result(result.to_string().as_bytes(), args.json).map_err(failed)?);
        }
        "complete" if args.words.len() <= 2 => {
            let prefix = args.words.get(1).map(|word| word.to_string_lossy()).unwrap_or_default();
            let matches = |name: &&str| name.starts_with(prefix.as_ref());
            let candidates = if prefix.starts_with('-') {
                ["--help", "--json", "--version"].into_iter().filter(matches).collect::<Vec<_>>()
            } else {
                help::commands().filter(matches).collect::<Vec<_>>()
            };
            if args.json {
                println!("{}", json!({"candidates": candidates, "schema": "org.uke.control.completions.v1"}));
            } else {
                for candidate in candidates {
                    println!("{candidate}");
                }
            }
        }
        "capabilities" | "complete" | "compare" | "support" => {
            return Err(usage("Invalid overview, capabilities, compare, support or roots arguments; see --help".into()));
        }
        "boot" | "verify-root-capacity" => {
            return Err(usage(format!("unknown command or arguments; see 'uke-control {group} --help'")));
        }
        _ => {
            return Err(usage(format!("unknown command or arguments; see 'uke-control {group} --help'")));
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    let mut arguments = env::args_os();
    let invoked_as = arguments.next().unwrap_or_default();
    let mut args = arguments.collect::<Vec<_>>();
    match Path::new(&invoked_as).file_name().and_then(|name| name.to_str()) {
        Some("uke-control-tui") => return ExitCode::from(terminal::run(&args)),
        Some("tests") => args.insert(0, "test".into()),
        Some("uke-content-refresh") => return match refresh::command(&args) {
            Ok(code) => ExitCode::from(code),
            Err((error, code)) => { eprintln!("{error}"); ExitCode::from(code) }
        },
        Some("uke-iris-record") => return match iris_record::command(&args) {
            Ok(code) => ExitCode::from(code),
            Err((error, code)) => { eprintln!("{error}"); ExitCode::from(code) }
        },
        Some(name @ ("ssc-discovery" | "ssc-sample")) => {
            return match ssc::command(name == "ssc-discovery", &args, true) {
                Ok(()) => ExitCode::SUCCESS,
                Err((error, _)) => { eprintln!("{error}"); ExitCode::FAILURE }
            };
        }
        _ => (),
    }
    if matches!(invoked_as.to_str(), Some("channel" | "brunch" | "branch" | "update")) {
        args.insert(0, invoked_as);
    }
    match args.as_slice() {
        [command, target] if command == "restart-target" => {
            return ExitCode::from(ukectl::restart::request(target.to_str().unwrap_or_default()));
        }
        [command, action] if command == "plymouth-event" => {
            plymouth::events::command(action.to_str().unwrap_or_default());
            return ExitCode::SUCCESS;
        }
        [command] if command == "plymouth-handoff" => return ExitCode::from(plymouth::handoff()),
        [command] if command == "plymouth-handoff-recover" => return ExitCode::from(plymouth::recover()),
        _ => {}
    }
    match run(args) {
        Ok(status) => ExitCode::from(status),
        Err((message, json, status)) => {
            output::error(&message, json, status);
            ExitCode::from(status)
        }
    }
}
