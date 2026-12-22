// SPDX-License-Identifier: MIT

mod points;

use crate::{bus::Bus, state, sysfs::Sysfs};
use serde_json::{json, Map, Value};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const LIMIT: usize = 1 << 20;
const PROFILE: &str = "uke-oss-normal-v1";
const REQUEST: &str = "org.uke.control.brightness-curve-request.v1";
const APPLIED: &str = "org.uke.control.brightness-curve-applied.v1";
const CURVE: &str = "autoBrightnessCurve";
const IDENTITY: [&str; 4] = ["connectorName", "edidIdentifier", "edidHash", "mstPath"];
const USAGE: &str = "Usage: ukectl desktop brightness-curve status|dim|normal|bright|select-dim|select-normal|select-bright|queue-oss|queue-restore|cancel";

fn profile(operation: &str) -> Option<(&'static str, f64)> {
    match operation {
        "oss-dim" | "dim" => Some(("oss-dim", 0.8)),
        "oss-normal" | "normal" | "queue-oss" => Some(("oss-normal", 1.0)),
        "oss-bright" | "bright" => Some(("oss-bright", 1.2)),
        _ => None,
    }
}

fn require(condition: bool, message: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message.into()) }
}

fn parse(text: &str) -> Result<Value, String> {
    require(!text.is_empty() && text.len() <= LIMIT, "Brightness configuration exceeds bounds")?;
    state::strict_json(text.as_bytes(), 64).map_err(|_| "Invalid brightness JSON configuration".into())
}

fn serialize(value: &Value) -> Result<String, String> {
    let text = serde_json::to_string_pretty(value).map_err(|_| "Invalid brightness JSON configuration")? + "\n";
    require(text.len() <= LIMIT, "Brightness configuration exceeds bounds")?;
    Ok(text)
}

fn panel(document: &mut Value) -> Result<&mut Map<String, Value>, String> {
    let records = document.as_array_mut().filter(|records| records.len() <= 32).ok_or("Invalid KWin output configuration")?;
    let enabled: std::collections::BTreeSet<_> = records.iter()
        .filter(|record| record["name"] == "setups")
        .filter_map(|record| record["data"].as_array())
        .flatten().filter_map(|setup| setup["outputs"].as_array()).flatten()
        .filter(|output| output["enabled"].as_bool() == Some(true))
        .filter_map(|output| output["outputIndex"].as_u64()).collect();
    let mut outputs = None;
    for record in records {
        let record = record.as_object_mut().ok_or("Invalid KWin output record")?;
        if record.get("name").and_then(Value::as_str) != Some("outputs") { continue; }
        require(outputs.is_none(), "Ambiguous KWin output records")?;
        outputs = Some(record.get_mut("data").and_then(Value::as_array_mut)
            .filter(|data| data.len() <= 64).ok_or("Ambiguous KWin output records")?);
    }
    let mut candidates = Vec::new();
    let mut enabled_candidates = Vec::new();
    for (index, output) in outputs.ok_or("Missing KWin output records")?.iter_mut().enumerate() {
        let output = output.as_object_mut().ok_or("Invalid KWin output entry")?;
        let name = output.get("connectorName").and_then(Value::as_str);
        if !name.and_then(|name| name.strip_prefix("DSI-")).is_some_and(|number| {
            (1..=3).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
        }) { continue; }
        if enabled.contains(&(index as u64)) {
            enabled_candidates.push(output);
        } else {
            candidates.push(output);
        }
    }
    let candidates = if enabled_candidates.is_empty() { &mut candidates } else { &mut enabled_candidates };
    require(candidates.len() <= 1, "Ambiguous internal panel configuration")?;
    candidates.pop().ok_or_else(|| "Missing internal panel configuration".into())
}

fn validate_curve(value: &Value) -> Result<(), String> {
    let points = value.as_array().filter(|values| (1..=4096).contains(&values.len())).ok_or("Invalid saved brightness curve")?;
    let mut previous = -1.0;
    for point in points {
        let fields = point.as_array().filter(|fields| fields.len() == 2).ok_or("Invalid saved curve point")?;
        let x = fields[0].as_f64().ok_or("Invalid saved curve point")?;
        let y = fields[1].as_f64().ok_or("Invalid saved curve point")?;
        require((0.0..=100_000.0).contains(&x) && x > previous && (0.0..=1.0).contains(&y), "Invalid saved curve range")?;
        previous = x;
    }
    Ok(())
}

fn panel_identity(output: &Map<String, Value>) -> Value {
    Value::Array(IDENTITY.iter().map(|key| output.get(*key).cloned().unwrap_or_default()).collect())
}

fn make_request(declared: &str, operation: &str, applied: Option<&Value>) -> Result<Value, String> {
    let mut document = parse(declared)?;
    let output = panel(&mut document)?;
    let current = output.get(CURVE);
    let mut request = json!({"schema": REQUEST, "profile": PROFILE, "operation": operation,
        "original_config": declared, "connector": output.get("connectorName"),
        "identity": panel_identity(output), "had_curve": current.is_some()});
    if let Some(curve) = current { validate_curve(curve)?; request["old_curve"] = curve.clone(); }
    if let Some(applied) = applied {
        require(applied["schema"] == APPLIED && applied["profile"] == PROFILE
            && applied["connector"] == request["connector"]
            && applied.get("identity").is_none_or(|identity| identity == &request["identity"]),
            "No matching saved brightness curve")?;
        let had = applied["had_curve"].as_bool().ok_or("No matching saved brightness curve")?;
        if had { validate_curve(&applied["old_curve"])?; }
        if operation == "restore" {
            require(current.is_some() && current == applied.get("new_curve"), "The curve changed after OSS import; preserve current user learning")?;
            request["restore_had_curve"] = had.into();
            if had { request["restore_curve"] = applied["old_curve"].clone(); }
        } else {
            request["base_receipt"] = applied.clone();
        }
    } else {
        require(operation != "restore", "No matching saved brightness curve")?;
    }
    Ok(request)
}

// A slider may replace its own uncommitted selection under the queue lock.
// Leave restores, explicit imports and interrupted startup transactions alone.
fn pending_selection(request: &Value, current: &str, prior: Option<&Value>) -> Option<&'static str> {
    let (operation, _) = profile(request["operation"].as_str()?)?;
    let mut expected = make_request(current, operation, prior).ok()?;
    expected["selection"] = true.into();
    // KWin may have saved unrelated preferences since the last selection.
    expected["original_config"] = request["original_config"].clone();
    if request != &expected { return None; }
    // Also validate the original snapshot against the recorded panel and curve.
    let original = request["original_config"].as_str()?;
    apply_request(original, request, prior).ok()?;
    Some(operation.trim_start_matches("oss-"))
}

struct Transition { configuration: String, applied: Option<Value> }

fn apply_request(current: &str, request: &Value, prior: Option<&Value>) -> Result<Transition, String> {
    let had = request["had_curve"].as_bool().ok_or("Brightness request is stale or malformed; configuration preserved")?;
    require(request["schema"] == REQUEST && request["profile"] == PROFILE && request["original_config"] == current,
        "Brightness request is stale or malformed; configuration preserved")?;
    let mut document = parse(current)?;
    let output = panel(&mut document)?;
    require(output.get("connectorName") == request.get("connector") && output.contains_key(CURVE) == had
        && request.get("identity").is_none_or(|identity| *identity == panel_identity(output)),
        "Internal output changed")?;
    if let Some(old) = output.get(CURVE) {
        validate_curve(old)?;
        require(Some(old) == request.get("old_curve"), "Original brightness curve changed")?;
    }
    let applied = match request["operation"].as_str() {
        Some("restore") => {
            match request["restore_had_curve"].as_bool().ok_or("Invalid restore request")? {
                true => { validate_curve(&request["restore_curve"])?; output.insert(CURVE.into(), request["restore_curve"].clone()); }
                false => { output.shift_remove(CURVE); }
            }
            None
        }
        Some(operation) => {
            let (mode, gain) = profile(operation).ok_or("Unknown brightness operation")?;
            let mut receipt = json!({"schema": APPLIED, "profile": PROFILE, "connector": request["connector"],
                "identity": panel_identity(output), "mode": mode, "had_curve": had,
                "new_curve": points::curve(gain)?});
            if let Some(base) = request.get("base_receipt") {
                let original = base["had_curve"].as_bool().ok_or("Invalid saved brightness curve")?;
                receipt["had_curve"] = original.into();
                if original { receipt["old_curve"] = base["old_curve"].clone(); }
            } else if had {
                receipt["old_curve"] = request["old_curve"].clone();
            }
            if let Some(prior) = prior {
                let saved_base = request.get("base_receipt") == Some(prior);
                let matches_receipt = ["schema", "profile", "connector", "had_curve", "old_curve"]
                    .iter().all(|key| prior.get(*key) == receipt.get(*key))
                    && prior.get("identity").is_none_or(|identity| receipt.get("identity") == Some(identity))
                    && prior.get("mode").map_or(mode == "oss-normal", |saved| saved == mode)
                    && equivalent_oss_curve(&prior["new_curve"], &receipt["new_curve"]);
                require(saved_base || matches_receipt, "Existing brightness restore data differs")?;
                if matches_receipt { receipt["new_curve"] = prior["new_curve"].clone(); }
            } else {
                require(request.get("base_receipt").is_none(), "Existing brightness restore data is missing")?;
            }
            output.insert(CURVE.into(), receipt["new_curve"].clone());
            Some(receipt)
        }
        None => return Err("Unknown brightness operation".into()),
    };
    Ok(Transition { configuration: serialize(&document)?, applied })
}

fn equivalent_oss_curve(previous: &Value, expected: &Value) -> bool {
    if validate_curve(previous).is_err() { return false; }
    let (Some(previous), Some(expected)) = (previous.as_array(), expected.as_array()) else { return false };
    previous.len() == expected.len() && previous.iter().zip(expected).all(|(a, b)| {
        // Old JsonCpp and Rust can round the same generated fraction differently.
        a[0].as_f64() == b[0].as_f64() && a[1].as_f64().zip(b[1].as_f64()).is_some_and(|(a, b)| (a - b).abs() <= 2.0 * f64::EPSILON)
    })
}

fn apply_pending(current: &str, request: &Value, prior: Option<&Value>) -> Result<(Transition, bool), String> {
    let original = request["original_config"].as_str().ok_or("Invalid pending brightness request")?;
    let intended = apply_request(original, request, prior)?;
    let (mut old, mut next, mut present) = (parse(original)?, parse(&intended.configuration)?, parse(current)?);
    let (old, next, present) = (panel(&mut old)?, panel(&mut next)?, panel(&mut present)?);
    for key in IDENTITY {
        require(old.get(key) == present.get(key), "Internal panel identity changed; brightness request preserved")?;
    }
    if let Some(curve) = present.get(CURVE) { validate_curve(curve)?; }
    if next.get(CURVE) == present.get(CURVE) {
        return Ok((Transition { configuration: current.into(), applied: intended.applied }, true));
    }
    require(old.get(CURVE) == present.get(CURVE), "Brightness curve changed; preserve current user learning")?;
    let mut merged = request.clone();
    merged["original_config"] = current.into();
    Ok((apply_request(current, &merged, prior)?, false))
}

fn directory(path: &Path, uid: u32, create: bool) -> Result<File, String> {
    if create { fs::create_dir_all(path).map_err(|_| "Cannot create brightness settings directory")?; }
    let handle = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)
        .map_err(|_| "Untrusted brightness settings directory")?;
    let info = handle.metadata().map_err(|_| "Untrusted brightness settings directory")?;
    require(info.is_dir() && info.uid() == uid && info.mode() & 0o022 == 0, "Untrusted brightness settings directory")?;
    Ok(handle)
}

fn read_file(path: &Path, uid: u32, optional: bool) -> Result<Option<String>, String> {
    const INVALID: &str = "Untrusted or unavailable brightness configuration file";
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path) {
        Ok(file) => file,
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(INVALID.into()),
    };
    let info = file.metadata().map_err(|_| INVALID)?;
    require(info.is_file() && info.uid() == uid && info.nlink() == 1 && info.mode() & 0o022 == 0 && info.len() <= LIMIT as u64, INVALID)?;
    let mut result = String::new();
    file.take((LIMIT + 1) as u64).read_to_string(&mut result).map_err(|_| "Cannot read brightness configuration")?;
    require(result.len() <= LIMIT, "Brightness file exceeds bounds")?;
    Ok(Some(result))
}

fn publish(path: &Path, value: &str, uid: u32) -> Result<(), String> {
    require(value.len() <= LIMIT, "Brightness publication exceeds bounds")?;
    let parent = path.parent().ok_or("Untrusted brightness settings directory")?;
    let directory = directory(parent, uid, false)?;
    let mut name = parent.join(".uke-brightness-XXXXXX").into_os_string().into_vec();
    require(!name.contains(&0), "Untrusted brightness settings directory")?;
    name.push(0);
    // mkostemp replaces the six Xs and returns an exclusive 0600 descriptor.
    let fd = unsafe { libc::mkostemp(name.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    require(fd >= 0, "Cannot prepare brightness settings")?;
    let mut file = unsafe { File::from_raw_fd(fd) };
    name.pop();
    let temporary = PathBuf::from(OsString::from_vec(name));
    let result = file.write_all(value.as_bytes()).and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&temporary, path)).and_then(|()| directory.sync_all());
    if result.is_err() { let _ = fs::remove_file(&temporary); }
    result.map_err(|_| "Cannot durably publish brightness settings".into())
}

fn before_compositor() -> Result<(), String> {
    let bus = Bus::open(true).ok_or("User bus unavailable; pending brightness curve preserved")?;
    for name in [c"org.kde.KWin", c"org.gnome.Mutter.DisplayConfig"] {
        let mut reply = bus.call_bounded(c"org.freedesktop.DBus", c"/org/freedesktop/DBus", c"org.freedesktop.DBus",
            c"NameHasOwner", &[name], Instant::now() + Duration::from_secs(1), Duration::from_secs(1))
            .ok_or("Cannot verify compositor absence")?;
        require(reply.basic(b'b').and_then(|value| value.as_bool()) == Some(false), "Apply brightness curves only before a fresh compositor starts")?;
    }
    Ok(())
}

fn native_normal_panel() -> Result<(), String> {
    let bytes = state::read_bounded(Path::new("/proc/device-tree/compatible"), 4097).map_err(|_| "Cannot identify the Uke board")?;
    require(bytes.len() <= 4096, "Cannot identify the Uke board")?;
    let fields = bytes.strip_suffix(b"\0").ok_or("Malformed board identity")?;
    require(fields.split(|byte| *byte == 0).any(|field| field == b"xiaomi,uke"), "OSS curve requires the exact Uke board")?;
    let sys = Sysfs::new(Path::new("/sys"))?;
    let mut count = 0;
    for device in sys.entries(&sys.root().join("class/backlight"))? {
        let bytes = sys.attribute_bytes(&device.join("max_brightness"))?.ok_or("Cannot inspect native brightness range")?;
        let value = bytes.strip_suffix(b"\n").unwrap_or(&bytes);
        require(!value.contains(&b'\n') && !value.is_empty(), "Cannot inspect native brightness range")?;
        if value == b"2047" { count += 1; }
    }
    require(count == 1, "Unique native normal backlight range unavailable")
}

fn unlink(path: &Path, optional: bool) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Cannot remove brightness operation state".into()),
    }
}

pub fn run(operation: &OsStr) -> Result<Option<String>, String> {
    let uid = unsafe { libc::getuid() };
    require(uid != 0 && uid == unsafe { libc::geteuid() }, "Run brightness preferences as the desktop user")?;
    // The one-shot process copies the NSS string before doing further lookups.
    let account = unsafe { libc::getpwuid(uid).as_ref() }.filter(|account| !account.pw_dir.is_null()).ok_or("Unknown desktop user")?;
    let home = unsafe { std::ffi::CStr::from_ptr(account.pw_dir) }.to_bytes();
    let config = env::var_os("XDG_CONFIG_HOME").filter(|path| !path.is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(OsStr::from_bytes(home)).join(".config"));
    require(config.is_absolute() && !config.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        && !config.as_os_str().as_bytes().split(|&byte| byte == b'/').any(|part| part == b"."), "Invalid user configuration directory")?;
    let state = config.join("uke-control");
    let pending = state.join("brightness-curve-request.json");
    let saved = state.join("brightness-curve-applied.json");
    let target = config.join("kwinoutputconfig.json");
    if operation == "apply-pending" && !pending.exists() { return Ok(None); }
    directory(&config, uid, false)?;
    let current = || -> Result<String, String> {
        read_file(&target, uid, false)?.ok_or_else(|| "Cannot read brightness configuration".into())
    };
    let prior = || read_file(&saved, uid, true)?.as_deref().map(parse).transpose();
    if operation == "status" {
        let configuration = current()?;
        let mut document = parse(&configuration)?;
        let output = panel(&mut document)?;
        let curve = output.get(CURVE);
        if let Some(curve) = curve { validate_curve(curve)?; }
        let receipt = prior()?;
        let mode = receipt.as_ref().filter(|entry| entry["schema"] == APPLIED
            && entry.get("connector") == output.get("connectorName")
            && entry.get("identity").is_none_or(|identity| *identity == panel_identity(output))
            && entry.get("new_curve") == curve)
            .and_then(|entry| profile(entry["mode"].as_str().unwrap_or("oss-normal")))
            .map(|(name, _)| name.trim_start_matches("oss-"));
        let queued = read_file(&pending, uid, true)?;
        let selection = queued.as_deref().and_then(|text| parse(text).ok())
            .and_then(|request| pending_selection(&request, &configuration, receipt.as_ref()));
        return Ok(Some(json!({"schema": "org.uke.control.brightness-curve.v1",
            "pending_mode": selection,
            "configured_points": curve.and_then(Value::as_array).map_or(0, Vec::len), "pending": queued.is_some(),
            "saved_restore": receipt.is_some(), "configured_mode": mode,
            "active_curve": null, "physical_acceptance": null}).to_string()));
    }
    let operation = match operation.to_str() {
        Some(operation @ ("dim" | "normal" | "bright" | "select-dim" | "select-normal" | "select-bright" | "queue-oss" | "queue-restore" | "cancel" | "apply-pending")) => operation,
        _ => return Err(USAGE.into()),
    };
    directory(&state, uid, true)?;
    const LOCK: &str = "Brightness transition is busy or untrusted";
    let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(state.join("brightness-curve.lock")).map_err(|_| LOCK)?;
    let attrs = lock.metadata().map_err(|_| LOCK)?;
    require(attrs.is_file() && attrs.uid() == uid && attrs.nlink() == 1 && attrs.mode() & 0o777 == 0o600
        && unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0, LOCK)?;
    if operation == "cancel" {
        if let Some(queued) = read_file(&pending, uid, true)? {
            let request = parse(&queued)?;
            let current = current()?;
            let previous = if request["operation"] == "restore" { None } else { prior()? };
            if let Ok((_, committed)) = apply_pending(&current, &request, previous.as_ref()) {
                require(!committed || request["original_config"] == current,
                    "The curve was already written; finish the transition at the next Plasma start")?;
            }
            if request.get("identity").is_none() && request["operation"] == "oss-normal"
                && request["original_config"] == current {
                if let Some(receipt) = previous {
                    if apply_request(&current, &request, Some(&receipt)).is_ok() {
                        unlink(&saved, false)?;
                    }
                }
            }
        }
        unlink(&pending, true)?;
        return Ok(Some("Pending brightness request canceled; current settings preserved.".into()));
    }
    native_normal_panel()?;
    let configuration = current()?;
    if operation != "apply-pending" {
        let previous = prior()?;
        let selection = operation.strip_prefix("select-");
        if let Some(text) = read_file(&pending, uid, true)? {
            require(selection.is_some() && pending_selection(&parse(&text)?, &configuration, previous.as_ref()).is_some(),
                "A brightness transition is already queued")?;
        }
        require(operation != "queue-oss" || previous.is_none(), "Restore the saved curve before another OSS import")?;
        let next = if operation == "queue-restore" { "restore" } else { profile(selection.unwrap_or(operation)).ok_or(USAGE)?.0 };
        let mut request = make_request(&configuration, next, previous.as_ref())?;
        if selection.is_some() { request["selection"] = true.into(); }
        publish(&pending, &serialize(&request)?, uid)?;
        return Ok(Some("Brightness curve queued for the next fresh Plasma session; current session unchanged.".into()));
    }
    before_compositor()?;
    let request = parse(&read_file(&pending, uid, false)?.ok_or("Cannot read pending brightness request")?)?;
    let restoring = request["operation"] == "restore";
    let previous = if restoring { None } else { prior()? };
    let (transition, committed) = apply_pending(&configuration, &request, previous.as_ref())?;
    require(current()? == configuration, "KWin settings changed during preparation")?;
    before_compositor()?;
    if !committed { publish(&target, &transition.configuration, uid)?; }
    if let Some(receipt) = transition.applied {
        if previous.as_ref() != Some(&receipt) { publish(&saved, &serialize(&receipt)?, uid)?; }
    } else if restoring {
        unlink(&saved, true)?;
    }
    unlink(&pending, false)?;
    let operation = if restoring { "restored" } else { "imported" };
    Ok(Some(format!("Internal brightness curve {operation}; other output preferences preserved. Active response requires session and physical validation.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_only_uncommitted_slider_selections() {
        let source = r#"[{"name":"outputs","data":[{"connectorName":"DSI-1","brightness":0.6,"autoBrightnessCurve":[[1,0.2]]}]}]"#;
        for mode in ["oss-dim", "oss-normal", "oss-bright"] {
            let mut request = make_request(source, mode, None).unwrap();
            assert_eq!(pending_selection(&request, source, None), None);
            request["selection"] = true.into();
            assert_eq!(pending_selection(&request, &source.replace("0.6", "0.7"), None), Some(&mode[4..]));
            assert_eq!(pending_selection(&request, &source.replace("0.2", "0.4"), None), None);
            assert_eq!(pending_selection(&request, &source.replace("DSI-1", "DSI-2"), None), None);
            let applied = apply_request(source, &request, None).unwrap();
            assert_eq!(pending_selection(&request, &applied.configuration, None), None);
            let restore = make_request(&applied.configuration, "restore", applied.applied.as_ref()).unwrap();
            assert_eq!(pending_selection(&restore, &applied.configuration, applied.applied.as_ref()), None);
        }
    }

    #[test]
    fn merges_only_the_curve_and_resumes_an_already_committed_import() {
        let source = r#"[{"name":"outputs","data":[{"connectorName":"DSI-1","edidHash":"internal","brightness":0.6,"autoBrightnessCurve":[[1,0.2]]},{"connectorName":"DP-1","brightness":0.3}]}]"#;
        let request = make_request(source, "oss-normal", None).unwrap();
        let shutdown = source.replace("0.3", "0.7");
        let (updated, committed) = apply_pending(&shutdown, &request, None).unwrap();
        assert!(!committed);
        let receipt = updated.applied.as_ref().unwrap();
        assert!(apply_pending(&updated.configuration, &request, Some(receipt)).unwrap().1);
        assert_eq!(parse(&updated.configuration).unwrap()[0]["data"][1]["brightness"], 0.7);
        let restore = make_request(&updated.configuration, "restore", Some(receipt)).unwrap();
        let restored = apply_pending(&updated.configuration, &restore, None).unwrap().0;
        assert_eq!(parse(&restored.configuration).unwrap(), parse(&shutdown).unwrap());
        assert!(apply_pending(&shutdown.replace("internal", "unknown"), &request, None).is_err());
        assert!(apply_pending(&shutdown.replace("0.2", "0.4"), &request, None).is_err());
        assert!(parse(r#"{"curve":1,"curve":2}"#).is_err());
        assert!(parse(&format!("{}{}", "[".repeat(65), "]".repeat(65))).is_err());
    }

    #[test]
    fn matches_the_reviewed_cpp_curve_when_its_fixture_is_supplied() {
        let Some(path) = std::env::var_os("UKE_BRIGHTNESS_LEGACY_CURVE") else { return };
        let reference = std::fs::read_to_string(path).unwrap();
        assert!(equivalent_oss_curve(&parse(&reference).unwrap(), &json!(points::curve(1.0).unwrap())));
        println!("PASS: Rust brightness curve preserves the reviewed C++ normal-range points");
    }

    #[test]
    fn applies_profiles_to_the_enabled_internal_screen_and_restores_the_original_curve() {
        let initial = json!([
            {"name":"outputs","data":[
                {"connectorName":"DSI-1","autoBrightnessCurve":[[0,0.25]]},
                {"connectorName":"DSI-1","edidHash":"panel","autoBrightnessCurve":[[0,0.47]]},
                {"connectorName":"DP-1","autoBrightnessCurve":[[0,0.9]]}
            ]},
            {"name":"setups","data":[{"outputs":[
                {"outputIndex":1,"enabled":true},{"outputIndex":2,"enabled":true}
            ]}]}
        ]).to_string();
        let mut current = initial.clone();
        let mut saved = None;
        for mode in ["oss-dim", "oss-normal", "oss-bright"] {
            let request = make_request(&current, mode, saved.as_ref()).unwrap();
            let (next, committed) = apply_pending(&current, &request, saved.as_ref()).unwrap();
            assert!(!committed);
            assert!(apply_pending(&next.configuration, &request, saved.as_ref()).unwrap().1);
            assert!(apply_pending(&next.configuration, &request, next.applied.as_ref()).unwrap().1);
            let config = parse(&next.configuration).unwrap();
            assert_eq!(config[0]["data"][0][CURVE], json!([[0,0.25]]));
            assert_eq!(config[0]["data"][2][CURVE], json!([[0,0.9]]));
            assert_eq!(next.applied.as_ref().unwrap()["old_curve"], json!([[0,0.47]]));
            assert_eq!(next.applied.as_ref().unwrap()["mode"], mode);
            current = next.configuration;
            saved = next.applied;
        }
        let request = make_request(&current, "restore", saved.as_ref()).unwrap();
        let (restored, _) = apply_pending(&current, &request, None).unwrap();
        assert_eq!(parse(&restored.configuration).unwrap(), parse(&initial).unwrap());
        let ambiguous = initial.replace("\"outputIndex\":2", "\"outputIndex\":0");
        assert!(make_request(&ambiguous, "oss-normal", None).is_err());
    }
}
