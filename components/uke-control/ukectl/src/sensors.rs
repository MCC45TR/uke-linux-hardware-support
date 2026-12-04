// SPDX-License-Identifier: MIT

use crate::{front_color, sensor_proxy::Proxy, signals, sysfs::Sysfs};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) struct Reading {
    pub(crate) source: String,
    pub(crate) label: String,
    pub(crate) unit: String,
    pub(crate) status: String,
    pub(crate) value: Option<f64>,
    pub(crate) text: Option<String>,
}

fn entries(tree: &Sysfs, directory: &Path) -> Vec<PathBuf> {
    let Some(target) = tree.resolve(directory) else { return Vec::new() };
    let Ok(entries) = fs::read_dir(target) else { return Vec::new() };
    let mut result: Vec<_> = entries.take(4096).map_while(Result::ok)
        .map(|entry| directory.join(entry.file_name())).collect();
    result.sort_unstable();
    result
}

fn read(tree: &Sysfs, file: &Path) -> String {
    tree.attribute_bytes(file).ok().flatten()
        .map(|bytes| String::from_utf8_lossy(&bytes).trim_end_matches(['\n', '\r']).into())
        .unwrap_or_default()
}

pub(crate) fn clean(text: &str) -> String {
    let mut end = text.len().min(256);
    while !text.is_char_boundary(end) { end -= 1; }
    text[..end].chars().map(|character| if character.is_ascii_control() { '?' } else { character }).collect()
}

fn number(text: &str) -> Option<f64> {
    if text.starts_with('+') { return None; }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

fn hwmon(name: &str) -> Option<(&'static str, f64)> {
    let stem = name.strip_suffix("_input").or_else(|| name.strip_suffix("_average"))?;
    let digits = stem.find(|character: char| character.is_ascii_digit())?;
    if !stem.as_bytes()[digits..].iter().all(u8::is_ascii_digit) { return None; }
    match &stem[..digits] {
        "temp" => Some(("C", 1000.0)), "in" => Some(("V", 1000.0)), "curr" => Some(("A", 1000.0)),
        "power" => Some(("W", 1_000_000.0)), "fan" => Some(("RPM", 1.0)),
        "humidity" => Some(("%", 1000.0)), "energy" => Some(("J", 1_000_000.0)), _ => None,
    }
}

fn iio(name: &str) -> Option<(&str, bool)> {
    let (stem, raw) = if let Some(stem) = name.strip_suffix("_raw") { (stem, true) }
        else { (name.strip_suffix("_input")?, false) };
    let mut parts = stem.strip_prefix("in_")?.split('_');
    let first = parts.next()?;
    let kind_end = first.bytes().take_while(u8::is_ascii_lowercase).count();
    if kind_end == 0 || !first.as_bytes()[kind_end..].iter().all(u8::is_ascii_digit)
        || parts.any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())) {
        return None;
    }
    Some((&first[..kind_end], raw))
}

fn iio_unit(kind: &str) -> &'static str {
    match kind {
        "accel" => "m/s^2", "anglvel" => "rad/s", "magn" => "gauss", "illuminance" => "lux", "distance" => "m",
        "pressure" => "kPa", "temp" => "mC", "voltage" => "mV", "current" => "mA", "humidityrelative" => "m%",
        "steps" => "count", _ => "unverified",
    }
}

fn readings(tree: &Sysfs, inventory: bool, selected: Option<&str>) -> Result<Vec<Reading>, String> {
    let mut result = Vec::new();
    for group in ["class/hwmon", "bus/iio/devices", "class/thermal", "class/backlight"] {
        for directory in entries(tree, &tree.root().join(group)) {
            if let Some(selected) = selected {
                if Path::new(selected).parent() != directory.strip_prefix(tree.root()).ok() {
                    continue;
                }
            }
            let name = directory.file_name().unwrap_or_default().to_string_lossy();
            if (group == "bus/iio/devices" && !name.starts_with("iio:device"))
                || (group == "class/thermal" && !name.starts_with("thermal_zone")) { continue; }
            let mut label = read(tree, &directory.join("name"));
            if label.is_empty() { label = read(tree, &directory.join("type")); }
            if label.is_empty() { label = name.into_owned(); }
            let label = clean(&label);
            for file in entries(tree, &directory) {
                if result.len() >= 4096 { return Err("Sensor inventory exceeds 4096 channels".into()); }
                let source = file.strip_prefix(tree.root()).map_err(|_| "Sensor path escaped sysfs")?;
                if selected.is_some_and(|expected| source != Path::new(expected)) {
                    continue;
                }
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let quaternion = selected.is_some() && group == "bus/iio/devices" && name.ends_with("_quaternion_raw");
                let mut scale = 1.0;
                let mut offset = Some(0.0);
                let (unit, divisor) = match group {
                    "class/hwmon" => match hwmon(&name) { Some(value) => value, None => continue },
                    "bus/iio/devices" => {
                        let Some((kind, raw)) = iio(&name) else { continue };
                        let mut unit = iio_unit(kind);
                        if raw && (inventory || quaternion) {
                            unit = "raw counts";
                        } else if raw {
                            let stem = name.strip_suffix("_raw").unwrap();
                            let property = |suffix: &str| {
                                let value = read(tree, &directory.join(format!("{stem}_{suffix}")));
                                if value.is_empty() { read(tree, &directory.join(format!("in_{kind}_{suffix}"))) } else { value }
                            };
                            if let Some(multiplier) = number(&property("scale")) {
                                scale = multiplier;
                                let configured = property("offset");
                                if !configured.is_empty() { offset = number(&configured); }
                            } else { unit = "raw counts"; }
                        }
                        (unit, 1.0)
                    }
                    "class/thermal" if name == "temp" => ("C", 1000.0),
                    "class/backlight" if matches!(name.as_ref(), "actual_brightness" | "max_brightness" | "brightness") => ("driver units", 1.0),
                    _ => continue,
                };
                let sample = if inventory {
                    Ok(None)
                } else if selected.is_some() {
                    tree.attribute_bytes_with_error(&file)
                        .map(|value| value.map(|bytes| String::from_utf8_lossy(&bytes).trim_end_matches(['\n', '\r']).to_owned()))
                } else {
                    Ok(Some(read(tree, &file)))
                };
                let mut status = if inventory { "sample not requested" } else { "unavailable" };
                let mut text = None;
                let mut value = None;
                match sample {
                    Ok(Some(data)) if quaternion => {
                        let words: Vec<_> = data.split_whitespace().collect();
                        if words.len() == 4 && words.iter().all(|word| word.parse::<i32>().is_ok()) {
                            text = Some(words.join(" "));
                        }
                    }
                    Ok(Some(data)) => {
                        value = number(&data).zip(offset).map(|(value, offset)| (value + offset) * scale / divisor)
                            .filter(|value| value.is_finite());
                    }
                    Ok(None) => {}
                    Err(error) if error.raw_os_error() == Some(libc::ETIMEDOUT) => status = "unavailable (kernel timeout)",
                    Err(error) if error.raw_os_error() == Some(libc::ENODATA) => status = "unavailable (no kernel sample)",
                    Err(_) => {}
                }
                if value.is_some() || text.is_some() {
                    status = "read (sample age unknown)";
                }
                let stem = name.rsplit_once('_').map_or(name.as_ref(), |(stem, _)| stem);
                let label_value = read(tree, &directory.join(format!("{stem}_label")));
                result.push(Reading {
                    source: source.to_string_lossy().into_owned(),
                    label: format!("{label} / {}", clean(if label_value.is_empty() { &name } else { &label_value })),
                    unit: unit.into(), status: status.into(), value, text,
                });
            }
        }
    }
    Ok(result)
}

fn report(readings: &[Reading]) -> Result<Value, String> {
    let values: Vec<_> = readings.iter().map(|reading| json!({
        "source": reading.source, "label": reading.label, "unit": reading.unit, "status": reading.status,
        "value": reading.value, "text": reading.text.as_deref().filter(|text| !text.is_empty()),
    })).collect();
    Ok(json!({"schema": "org.uke.control.sensors.v1",
        "observed_monotonic_ns": crate::monotonic_ns(libc::CLOCK_MONOTONIC)?, "readings": values}))
}

pub fn sysfs_report(path: &Path) -> Result<Value, String> {
    report(&readings(&Sysfs::new(path)?, false, None)?)
}

fn switch_flags(tree: &Sysfs, entry: &Path, name: &str) -> Option<u64> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(Path::new("/dev/input").join(name));
    let mut flags = 0u64;
    // EVIOCGSW(sizeof(u64)) reads switch state on the corresponding evdev fd.
    let expected = read(tree, &entry.join("dev"));
    let valid = file.is_ok_and(|file| {
        let Ok(metadata) = file.metadata() else { return false };
        let rdev = metadata.rdev();
        metadata.file_type().is_char_device()
            && expected == format!("{}:{}", libc::major(rdev), libc::minor(rdev))
            && unsafe { libc::ioctl(file.as_raw_fd(), 0x8008_451b as libc::c_ulong, &mut flags) } >= 0
    });
    valid.then_some(flags)
}

fn input_switches(tree: &Sysfs, rows: &mut Vec<Reading>, inventory: bool, selected: Option<&str>) {
    for entry in entries(tree, &tree.root().join("class/input")) {
        let name = entry.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with("event") { continue; }
        let bits = read(tree, &entry.join("device/capabilities/sw"));
        let Ok(supported) = u64::from_str_radix(&bits, 16) else { continue };
        if supported == 0 || !bits.bytes().all(|byte| byte.is_ascii_hexdigit()) { continue; }
        let matching: Vec<_> = (0..=17).filter_map(|index| {
            if supported & (1 << index) == 0 { return None; }
            let source = format!("input/{name}/switch{index}");
            if selected.is_some_and(|expected| expected != source.as_str()) { return None; }
            Some((index, source))
        }).collect();
        if matching.is_empty() { continue; }
        let flags = if inventory { None } else { switch_flags(tree, &entry, name.as_ref()) };
        let status = if inventory { "sample not requested" } else if flags.is_some() { "kernel switch state" }
            else { "unavailable (input permission or disconnected)" };
        for (index, source) in matching {
            rows.push(Reading { source, unit: "boolean".into(),
                label: match index { 0 => "Lid closed".into(), 1 => "Tablet mode".into(), 5 => "Dock present".into(),
                    _ => format!("Input switch {index}") },
                status: status.into(),
                value: flags.map(|flags| if flags & (1 << index) == 0 { 0.0 } else { 1.0 }), text: None,
            });
        }
    }
}

fn color(rows: &mut Vec<Reading>) {
    let report = front_color::status();
    let available = report["available"] == true;
    let status = if available { "fresh snapshot; units unverified" } else { report["reader_reason"].as_str().unwrap_or("unavailable") };
    if let Some(values) = report["values"].as_array().filter(|values| available && !values.is_empty()) {
        for (index, item) in values.iter().enumerate() {
            if let Some(number) = item.as_f64() {
                rows.push(Reading { source: format!("front-color/{index}"), label: format!("Front color field {index}"),
                    unit: "unverified".into(), status: status.into(), value: Some(number), text: None });
            }
        }
    } else {
        rows.push(Reading { source: "front-color".into(), label: "Front color".into(), unit: "unverified".into(),
            status: status.into(), value: None, text: None });
    }
}

#[derive(Default)]
struct Options {
    interval: u64,
    count: u64,
    list: bool,
    switches_only: bool,
    inventory: bool,
    source: Option<String>,
}

fn positive(text: &str, max: u64) -> Result<u64, String> {
    crate::state::decimal(text).ok().filter(|value| (1..=max).contains(value))
        .ok_or_else(|| format!("Expected integer in 1..{max}"))
}

fn options(args: &[OsString]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut once = false;
    let mut arguments = args.iter();
    while let Some(word) = arguments.next() {
        let word = word.to_string_lossy();
        match word.as_ref() {
            "--list" | "list" => options.list = true,
            "switches" => options.switches_only = true,
            "inventory" => options.inventory = true,
            "sample" => {
                if options.source.is_some() { return Err("Duplicate sensor source".into()); }
                let source = arguments.next().and_then(|value| value.to_str()).ok_or("Missing sensor source")?;
                if source.len() > 256 || source.is_empty() || source.starts_with('-')
                    || !source.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"/_.:-".contains(&byte))
                {
                    return Err("Invalid sensor source".into());
                }
                options.source = Some(source.to_owned());
            }
            "--once" => once = true,
            "-n" | "--interval" => {
                let next = arguments.next().ok_or("Missing sensor interval")?.to_string_lossy();
                if options.interval != 0 { return Err("Duplicate sensor interval".into()); }
                options.interval = positive(&next, 86_400)?;
            }
            _ => {
                if let Some(count) = word.strip_prefix("--count=") { options.count = positive(count, 1_000_000)?; }
                else if let Some(interval) = word.strip_prefix("-n") {
                    if options.interval != 0 { return Err("Duplicate sensor interval".into()); }
                    options.interval = positive(interval, 86_400)?;
                } else { return Err(format!("Unknown sensors option: {word}")); }
            }
        }
    }
    if [options.list, options.switches_only, options.inventory, options.source.is_some()]
        .into_iter().filter(|mode| *mode).count() > 1
    {
        return Err("Choose one sensor mode: list, inventory, switches or sample".into());
    }
    if options.inventory && (options.interval != 0 || options.count > 1) {
        return Err("Sensor inventory is a single observation".into());
    }
    if options.count > 1 && (options.interval == 0 || once) {
        return Err("Repeated samples require -n; --once conflicts with --count > 1".into());
    }
    if once || options.list || options.interval == 0 { options.count = 1; }
    Ok(options)
}

pub fn run(args: &[OsString], json: bool) -> Result<(), String> {
    let options = options(args)?;
    let tree = Sysfs::new(Path::new("/sys"))?;
    let _restore = signals::RestoreSignals::install("Cannot install the sensor signal handler")?;
    let selected = options.source.as_deref();
    let full_snapshot = !options.inventory && !options.switches_only && selected.is_none();
    let mut proxy = full_snapshot.then(|| Proxy::new(!options.list));
    let terminal = io::stdout().is_terminal();
    let mut output = io::stdout().lock();
    let mut samples = 0;
    let mut due = Instant::now();
    while !signals::stopped() {
        let started = selected.map(|_| crate::monotonic_ns(libc::CLOCK_MONOTONIC)).transpose()?;
        let mut readings = if options.switches_only || selected.is_some_and(|source| source.starts_with("input/")) {
            Vec::new()
        } else {
            readings(&tree, options.inventory, selected)?
        };
        if let Some(proxy) = &mut proxy {
            proxy.append(&mut readings, options.list);
            color(&mut readings);
        }
        if selected.is_none_or(|source| source.starts_with("input/")) {
            input_switches(&tree, &mut readings, options.inventory, selected);
        }
        if selected.is_some() && readings.is_empty() {
            return Err("Sensor source is not currently exported".into());
        }
        let written = if json {
            let mut result = report(&readings)?;
            if let Some(started) = started {
                result["query_started_monotonic_ns"] = json!(started);
                result["acquired_monotonic_ns"] = Value::Null;
                result["source_generation"] = Value::Null;
            }
            writeln!(output, "{result}")
        } else {
            (|| {
                if options.interval != 0 && terminal { write!(output, "\x1b[H\x1b[2J")?; }
                writeln!(output, "Uke sensors | sample {} | {} channels | Ctrl-C stops", samples + 1, readings.len())?;
                writeln!(output, "Polling time is not sensor acquisition time. Missing exports remain unavailable.")?;
                for row in &readings {
                    let value = row.value.map(|number| format!("{number} {}", row.unit))
                        .or_else(|| row.text.clone()).unwrap_or_else(|| "unavailable".into());
                    writeln!(output, "{}: {value} | {} | {}", row.label, row.status, row.source)?;
                }
                Ok::<_, io::Error>(())
            })()
        };
        if written.and_then(|()| output.flush()).is_err() { break; }
        samples += 1;
        if options.count != 0 && samples >= options.count { break; }
        let interval = Duration::from_secs(options.interval);
        due += interval;
        let now = Instant::now();
        if due < now { due = now + interval; }
        while !signals::stopped() && Instant::now() < due {
            std::thread::sleep(due.saturating_duration_since(Instant::now()).min(Duration::from_millis(100)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_iio_channel_grammar_and_exact_sample_limits() {
        assert_eq!(iio("in_accel_x_raw"), Some(("accel", true)));
        assert_eq!(iio("in_voltage2_input"), Some(("voltage", false)));
        assert_eq!(iio("in_2voltage_input"), None);
        assert_eq!(iio("in_voltage__input"), None);
        assert_eq!(hwmon("temp2_input"), Some(("C", 1000.0)));
        assert_eq!(hwmon("curr2_label"), None);
        assert_eq!(options(&["--once".into(), "-n5".into()]).unwrap().count, 1);
        assert!(options(&["--count=2".into()]).is_err());
        assert!(options(&["--interval".into(), "3".into(), "-n4".into()]).is_err());
    }

    #[test]
    fn switch_observation_uses_the_same_sample_limits_as_sensor_snapshots() {
        let single = options(&["switches".into()]).unwrap();
        assert!(single.switches_only);
        assert!(!single.list);
        assert_eq!(single.count, 1);

        let repeated = options(&["switches".into(), "-n2".into(), "--count=3".into()]).unwrap();
        assert!(repeated.switches_only);
        assert_eq!((repeated.interval, repeated.count), (2, 3));
        assert!(options(&["switches".into(), "--list".into()]).is_err());
        assert!(options(&["switches".into(), "--count=2".into()]).is_err());
        assert!(!options(&["list".into()]).unwrap().switches_only);
    }

    #[test]
    fn inventory_and_selected_modes_are_explicit_and_exclusive() {
        let inventory = options(&["inventory".into()]).unwrap();
        assert!(inventory.inventory);
        assert_eq!(inventory.count, 1);
        assert!(options(&["inventory".into(), "-n2".into()]).is_err());
        assert!(options(&["sample".into()]).is_err());
        assert!(options(&["sample".into(), "--once".into()]).is_err());
        assert!(options(&["inventory".into(), "sample".into(), "class/thermal/thermal_zone0/temp".into()]).is_err());
        let selected = options(&["sample".into(), "bus/iio/devices/iio:device0/in_accel_x_raw".into()]).unwrap();
        assert_eq!(selected.source.as_deref(), Some("bus/iio/devices/iio:device0/in_accel_x_raw"));
        assert_eq!(selected.count, 1);
    }

    #[test]
    fn inventory_has_only_metadata_and_the_requested_sample_keeps_its_identity() {
        let root = std::env::temp_dir().join(format!("ukectl-sensor-inventory-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let iio = root.join("bus/iio/devices/iio:device0");
        let switch = root.join("class/input/event9753/device/capabilities");
        fs::create_dir_all(&iio).unwrap();
        fs::create_dir_all(&switch).unwrap();
        for (name, value) in [
            ("name", "fixture\n"), ("in_accel_x_raw", "10\n"), ("in_accel_scale", "0.5\n"),
            ("in_rot_quaternion_raw", "-1 0 7 65536\n"),
        ] {
            fs::write(iio.join(name), value).unwrap();
        }
        fs::write(switch.join("sw"), "3\n").unwrap();

        let tree = Sysfs::new(&root).unwrap();
        let mut inventory = readings(&tree, true, None).unwrap();
        input_switches(&tree, &mut inventory, true, None);
        assert_eq!(inventory.len(), 4);
        assert!(inventory.iter().all(|row| row.value.is_none() && row.text.is_none() && row.status == "sample not requested"));
        assert!(inventory.iter().any(|row| row.source == "input/event9753/switch0"));

        let raw = "bus/iio/devices/iio:device0/in_accel_x_raw";
        let sample = readings(&tree, false, Some(raw)).unwrap();
        assert_eq!(sample.len(), 1);
        assert_eq!(sample[0].source, raw);
        assert_eq!(sample[0].value, Some(5.0));
        let quaternion = "bus/iio/devices/iio:device0/in_rot_quaternion_raw";
        let sample = readings(&tree, false, Some(quaternion)).unwrap();
        assert_eq!(sample.len(), 1);
        assert_eq!(sample[0].text.as_deref(), Some("-1 0 7 65536"));
        assert_eq!(sample[0].unit, "raw counts");
        assert!(readings(&tree, false, Some("bus/iio/devices/iio:device0/in_unknown_raw")).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn applies_existing_iio_scale_and_keeps_unscaled_or_invalid_readings_distinct() {
        let root = std::env::temp_dir().join(format!("ukectl-iio-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let device = root.join("bus/iio/devices/iio:device0");
        fs::create_dir_all(&device).unwrap();
        for (name, value) in [
            ("name", "fixture\n"), ("in_accel_x_raw", "10\n"), ("in_accel_x_offset", "-2\n"),
            ("in_accel_scale", "0.5\n"), ("in_magn_y_raw", "12\n"), ("in_accel_z_raw", "NaN\n"),
        ] {
            fs::write(device.join(name), value).unwrap();
        }
        let report = sysfs_report(&root).unwrap();
        let rows = report["readings"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0]["value"], json!(4.0));
        assert_eq!(rows[0]["unit"], "m/s^2");
        assert!(rows[1]["value"].is_null());
        assert_eq!(rows[2]["value"], json!(12.0));
        assert_eq!(rows[2]["unit"], "raw counts");
        fs::remove_dir_all(root).unwrap();
    }
}
