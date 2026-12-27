// SPDX-License-Identifier: MIT

use crate::{cadence, desktop, drm::DisplayMeasurement, hardware, monotonic_ns, output, sensor_proxy::Proxy, ssc,
    signals::{self, RestoreSignals}, state, sysfs::Sysfs, touch_test};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, Instant};

mod encryption;

const SECOND: u64 = 1_000_000_000;

fn clock() -> Result<u64, String> { monotonic_ns(libc::CLOCK_MONOTONIC) }

fn period(before: (u32, u64), after: (u32, u64)) -> f64 {
    let frames = after.0.wrapping_sub(before.0);
    if !(1..=10_000).contains(&frames) || after.1 <= before.1 { return 0.0; }
    (after.1 - before.1) as f64 / f64::from(frames)
}

fn display(seconds: u64, csv: bool) -> Result<(), String> {
    let screen = DisplayMeasurement::open()?;
    let _signals = RestoreSignals::install("Cannot handle display-test termination")?;
    let begin = clock()?;
    let mut last_report = begin;
    let mut previous = None;
    let mut intervals = VecDeque::with_capacity(60);
    if csv { println!("sequence,drm_timestamp_ns,return_monotonic_ns,period_ns"); }
    else {
        println!("With VRR enabled, the configured mode is the upper limit; DPU is the measured vblank rate. This keeps vblank IRQs referenced; it is not optical panel metrology.");
    }
    while !signals::stopped() && clock()? - begin < seconds * SECOND {
        let measurement = screen.next();
        if signals::stopped() { break; }
        let (seq, stamp) = measurement?;
        let now = clock()?;
        let sample = previous.map_or(0.0, |value| period(value, (seq, stamp)));
        previous = Some((seq, stamp));
        if sample > 0.0 && !csv {
            if intervals.len() == 60 { intervals.pop_front(); }
            intervals.push_back(sample);
        }
        if csv { println!("{seq},{stamp},{now},{sample:.0}"); }
        if !csv && now - last_report >= SECOND / 2 && !intervals.is_empty() {
            let (min, max) = intervals.iter().fold((f64::INFINITY, 0.0f64), |(min, max), &value| (min.min(value), max.max(value)));
            let sum = intervals.iter().sum::<f64>();
            let (base, vrr) = screen.state();
            let (mode, state) = if vrr { ("VRR upper limit", "enabled") } else { ("Configured mode", "disabled/unknown") };
            let hz = SECOND as f64 / (sum / intervals.len() as f64);
            print!("\r{mode} {base:6.2} Hz | Measured DPU {hz:6.2} Hz | interval {:.2}..{:.2} ms | VRR {state}       ", min / 1e6, max / 1e6);
            io::stdout().flush().map_err(|_| "Cannot display vblank measurement")?;
            last_report = now;
        }
    }
    if !csv { println!(); }
    Ok(())
}

fn channels(sys: &Sysfs, class: &str, hwmon: bool) -> Result<(), String> {
    let attribute = |path: &Path| sys.attribute(path).ok().flatten().filter(|text| text.len() <= 512).unwrap_or_else(|| "unavailable".into());
    let mut count = 0;
    for entry in sys.entries(&sys.root().join(class))? {
        if !entry.is_dir() { continue; }
        for channel in sys.entries(&entry)? {
            let Some(name) = channel.file_name().and_then(|name| name.to_str()) else { continue };
            let Some(stem) = name.strip_suffix("_input") else { continue };
            let accepted = if hwmon { stem.starts_with("temp") } else {
                ["in_temp", "in_illuminance", "in_accel", "in_anglvel", "in_magn", "in_proximity"].iter().any(|prefix| stem.starts_with(prefix))
            };
            if !accepted { continue; }
            count += 1;
            if count > 256 { return Err("Sensor inventory exceeds reviewed bound".into()); }
            let device = entry.file_name().expect("sysfs class entries have names").to_string_lossy();
            let unit = if hwmon { "milliC" } else { "kernel-ABI" };
            println!("{device}/{name} name={} label={} value={} unit={unit}", attribute(&entry.join("name")),
                attribute(&entry.join(format!("{stem}_label"))), attribute(&channel));
        }
    }
    Ok(())
}

fn sensors(seconds: u64) -> Result<(), String> {
    let _signals = RestoreSignals::install("Cannot handle sensor-test termination")?;
    let mut proxy = Proxy::for_diagnostics();
    let sys = Sysfs::new(Path::new("/sys"))?;
    let end = Instant::now() + Duration::from_secs(seconds);
    println!("Live observations. Reports include only processed IIO and hwmon inputs and cached SensorProxy values.");
    while !signals::stopped() && Instant::now() < end {
        println!("monotonic_ns={}", clock()?);
        for (name, value) in proxy.diagnostics()? {
            if let Some(value) = value.as_bool() { println!("{name}={}", u8::from(value)); }
            else if let Some(value) = value.as_f64() { println!("{name}={value}"); }
            else if let Some(value) = value.as_str() { println!("{name}={value}"); }
            else if name != "LightLevel" && name != "ProximityNear" { println!("{name}=unavailable"); }
        }
        channels(&sys, "class/hwmon", true)?;
        channels(&sys, "bus/iio/devices", false)?;
        io::stdout().flush().map_err(|_| "Cannot display sensor observations")?;
        for _ in 0..10 {
            if signals::stopped() || Instant::now() >= end { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

pub fn run(args: &[OsString], json: bool) -> Result<u8, (String, u8)> {
    let usage = |message: &str| (message.into(), 64);
    let error = |message: String| (message, 1);
    let command = args.first().and_then(|word| word.to_str()).unwrap_or("");
    if command == "encryption" {
        if args.len() != 1 { return Err(usage("Use test encryption [--json]")); }
        return Ok(encryption::run(json));
    }
    if json && !(args.len() == 1 && matches!(command, "desktop" | "hardware")) {
        return Err(usage("--json supports encryption, desktop and hardware snapshots; use --csv for display measurements"));
    }
    let seconds = |arg: &OsString| arg.to_str().and_then(|value| state::decimal(value).ok())
        .filter(|value| (1..=3600).contains(value)).ok_or_else(|| ("Invalid bounded numeric argument".to_string(), 1));
    match args {
        [] => print!("{}", crate::help::render("test").map_err(error)?),
        [_, node, duration] if command == "touch" => return touch_test::run(node, duration),
        [_, ..] if command == "touch" => return Err(usage("Use test touch /dev/input/eventN SECONDS (1..300)")),
        [_] if matches!(command, "desktop" | "hardware") => {
            let snapshot = if command == "desktop" { desktop::status() } else { hardware::snapshot(Path::new("/")) }.map_err(error)?;
            print!("{}", output::result(snapshot.to_string().as_bytes(), json).map_err(error)?);
        }
        [_, rest @ ..] if command == "display" => {
            let (time, csv) = match rest {
                [] => (30, false),
                [csv] if csv == "--csv" => (30, true),
                [time] => (seconds(time)?, false),
                [time, csv] if csv == "--csv" => (seconds(time)?, true),
                [_, _] => return Err(error("Unexpected display argument".into())),
                _ => return Err(usage("Use test display [SECONDS] [--csv]")),
            };
            display(time, csv).map_err(error)?;
        }
        [_, rest @ ..] if command == "sensors" => {
            let time = match rest { [] => 30, [time] => seconds(time)?, _ => return Err(usage("Use test sensors [SECONDS]")) };
            sensors(time).map_err(error)?;
        }
        [_, rest @ ..] if command == "cadence" => return cadence::command(rest),
        [_] if command == "--self-test" => cadence::self_test(),
        [_, rest @ ..] if matches!(command, "discover" | "sample") => ssc::command(command == "discover", rest, false)?,
        _ => return Err(usage("unknown development test; see 'uke-control test --help'")),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_wrapping_drm_sequences_and_refuses_stale_samples() {
        assert_eq!(period((u32::MAX, 1_000_000), (0, 2_000_000)), 1_000_000.0);
        assert_eq!(period((1, 100), (1, 200)), 0.0);
        assert_eq!(period((1, 200), (2, 100)), 0.0);
        assert_eq!(period((1, 100), (10_002, 200)), 0.0);
        assert!(run(&["display".into(), "-1".into()], false).is_err());
        assert!(run(&["sensors".into()], true).is_err());
    }
}
