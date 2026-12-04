// SPDX-License-Identifier: MIT

use crate::{output, state};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::os::unix::ffi::OsStrExt;

const PROGRAM: &str = "/usr/bin/uke-control";
const CATALOG: &str = include_str!("../data/action-catalog.json");

pub(crate) struct Catalog(Value);

impl Catalog {
    pub(crate) fn load() -> Result<Self, String> {
        serde_json::from_str(CATALOG).map(Self).map_err(|_| "Invalid embedded action catalog".into())
    }

    pub(crate) fn actions(&self) -> Result<&[Value], String> {
        self.0["catalog"]["actions"].as_array().map(Vec::as_slice)
            .ok_or_else(|| "Invalid embedded action catalog".into())
    }

    pub(crate) fn descriptor(&self, id: &str) -> Result<&Value, String> {
        descriptor(&self.0, id)
    }

    pub(crate) fn plan(&self, id: &str, args: &[OsString]) -> Result<Value, String> {
        plan(&self.0, id, args)
    }

    pub(crate) fn validate_parameter(&self, id: &str, key: &str, value: &str) -> Result<(), String> {
        let action = self.descriptor(id)?;
        let parameter = action["parameters"].as_array()
            .and_then(|parameters| parameters.iter().find(|parameter| parameter["id"] == key))
            .ok_or_else(|| format!("Unknown parameter: {key}"))?;
        validate(parameter, key, value)
    }
}

fn descriptor<'a>(reference: &'a Value, id: &str) -> Result<&'a Value, String> {
    reference["catalog"]["actions"].as_array()
        .and_then(|actions| actions.iter().find(|item| item["id"] == id))
        .ok_or_else(|| "Unknown action identifier".into())
}

fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn wake_minutes(value: &str) -> Option<u16> {
    let (hour, minute) = value.split_once(':')?;
    if hour.len() != 2 || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    let hour: u16 = hour.parse().ok()?;
    let minute: u16 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

fn hexadecimal(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn name(value: &str, allowed: &[u8], length: usize) -> bool {
    let valid_head = value.as_bytes().first().is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    valid_head && value.len() <= length && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || allowed.contains(&byte))
}

fn decimal(value: &str) -> Result<u64, String> {
    state::decimal(value).map_err(|_| "Expected a nonnegative decimal integer".into())
}

fn validate(p: &Value, id: &str, value: &str) -> Result<(), String> {
    if value.len() > 4096 { return Err(format!("Parameter exceeds 4096 bytes: {id}")); }
    if value.is_empty() {
        return if p["optional"] == true { Ok(()) } else { Err(format!("Missing parameter: {id}")) };
    }
    if value.bytes().any(|byte| byte < 32 || byte == 127) {
        return Err(format!("Control characters are not allowed: {id}"));
    }
    if value.chars().any(|character| matches!(character, '\u{80}'..='\u{9f}')) {
        return Err(format!("Unicode control character is not allowed: {id}"));
    }
    if value.chars().any(|character| matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err(format!("Directional override is not allowed: {id}"));
    }
    if value.starts_with('-') { return Err(format!("Parameter cannot begin with an option marker: {id}")); }
    let invalid = match p["kind"].as_str() {
        Some("choice") => {
            if p["choices"].as_array().is_some_and(|choices| choices.iter().any(|choice| choice["value"] == value)) {
                return Ok(());
            }
            return Err(format!("Unknown choice: {id}"));
        }
        Some("integer") => {
            let n = decimal(value)?;
            let min = p["minimum"].as_u64().ok_or("Invalid catalog integer minimum")?;
            let max = p["maximum"].as_u64().ok_or("Invalid catalog integer maximum")?;
            return if (min..=max).contains(&n) { Ok(()) } else { Err(format!("Value outside {min}..{max}: {id}")) };
        }
        Some("clock_time") if wake_minutes(value).is_some() => return Ok(()),
        Some("clock_time") => "Use a 24-hour local time in HH:MM format",
        Some("path") => return Ok(()),
        Some("absolute_path") if value.starts_with('/') => return Ok(()),
        Some("absolute_path") => return Err(format!("An absolute file path is required: {id}")),
        Some("identifier") if name(value, b"_.+-", 128) => return Ok(()),
        Some("identifier") => return Err(format!("Invalid plain identifier: {id}")),
        Some("interface") if name(value, b"_.:-", 15) => return Ok(()),
        Some("interface") => "Invalid Linux interface name",
        Some("usb_device") if value.len() <= 64 && value.split_once('-').is_some_and(|(bus, route)|
            digits(bus) && route.split('.').all(digits)) => return Ok(()),
        Some("usb_device") => "Use an exact USB topology name",
        Some("input_device") if value.strip_prefix("/dev/input/event").is_some_and(|id| id.len() <= 3 && digits(id)) => return Ok(()),
        Some("input_device") => "Use /dev/input/eventN",
        Some("partition_uuid") if value.len() <= 64 && value.split('-').all(hexadecimal) => return Ok(()),
        Some("partition_uuid") => "Use an exact partition UUID",
        Some("rgb_hex") if value.strip_prefix('#').is_some_and(|rgb| rgb.len() == 6 && hexadecimal(rgb)) => return Ok(()),
        Some("rgb_hex") => "Use #RRGGBB",
        Some("swap_size") => {
            if matches!(value, "half" | "full") || (1..=1048576).contains(&decimal(value)?) { return Ok(()); }
            "Swap input must be 1..1048576 MiB, half or full"
        }
        Some("repository") if value.len() <= 140 && value.split_once('/').is_some_and(|(owner, repo)|
            owner.len() <= 39 && owner.as_bytes().first().is_some_and(|byte| byte.is_ascii_alphanumeric()) &&
            owner.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') &&
            (1..=100).contains(&repo.len()) &&
            repo.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))) => return Ok(()),
        Some("repository") => "Use an exact OWNER/REPOSITORY",
        _ => "Unknown catalog parameter kind",
    };
    Err(invalid.into())
}

pub(crate) fn validate_receipt_path(value: &str) -> Result<(), String> {
    validate(&json!({"kind":"path", "optional":false}), "receipt", value)
}

fn supplied(args: &[OsString]) -> Result<BTreeMap<&str, &str>, String> {
    let mut result = BTreeMap::new();
    let distinct = "parameters must be distinct KEY=VALUE arguments";
    for argument in args {
        let bytes = argument.as_bytes();
        let index = bytes.iter().position(|&byte| byte == b'=').filter(|&index| index != 0).ok_or(distinct)?;
        let key = std::str::from_utf8(&bytes[..index]).map_err(|_| distinct)?;
        let value = std::str::from_utf8(&bytes[index + 1..]).map_err(|_| format!("Invalid UTF-8 parameter: {key}"))?;
        if result.insert(key, value).is_some() { return Err(distinct.into()); }
    }
    Ok(result)
}

fn plan(reference: &Value, id: &str, args: &[OsString]) -> Result<Value, String> {
    let action = descriptor(reference, id)?;
    let parameters = action["parameters"].as_array().ok_or("Invalid action parameters")?;
    let supplied = supplied(args)?;
    let mut values = BTreeMap::new();
    for parameter in parameters {
        let id = parameter["id"].as_str().ok_or("Invalid catalog parameter name")?;
        let default = parameter["default"].as_str().ok_or("Invalid catalog parameter default")?;
        values.insert(id, default);
    }
    for (id, value) in supplied {
        let current = values.get_mut(id).ok_or_else(|| format!("Unknown parameter: {id}"))?;
        *current = value;
    }
    for parameter in parameters {
        let id = parameter["id"].as_str().ok_or("Invalid catalog parameter name")?;
        validate(parameter, id, values.get(id).ok_or("Invalid catalog parameter mapping")?)?;
    }
    if id == "charge.thresholds" {
        let field = |name| values.get(name).copied().ok_or("Missing threshold parameter");
        crate::charge_thresholds::validate(field("start")?, field("end")?)?;
    }
    let terminal = action["presentation"] == "terminal";
    let mut command = vec![PROGRAM.to_owned()];
    if !terminal { command.push("--json".into()); }
    for token in reference["templates"][id].as_array().ok_or("Invalid action argument template")? {
        let token = token.as_str().ok_or("Invalid action argument template")?;
        let Some((prefix, remainder)) = token.split_once('{') else {
            command.push(token.into());
            continue;
        };
        let (key, suffix) = remainder.split_once('}').ok_or("Invalid catalog placeholder")?;
        if suffix.contains('{') { return Err("Repeated catalog placeholder".into()); }
        let value = values.get(key).ok_or("Unknown catalog placeholder")?;
        if !value.is_empty() { command.push(format!("{prefix}{value}{suffix}")); }
    }
    Ok(json!({"schema":"org.uke.control.action-plan.v1", "api_version":1, "action_id":id,
        "argv":command, "parameters":values, "effect":action["effect"], "access":action["access"],
        "terminal_required":terminal, "confirmation_required":action["confirmation_required"], "executed":false,
        "physical_acceptance":null}))
}

fn render(value: &Value) -> String {
    fn entry(output: &mut String, name: &str, value: &Value, depth: usize, nodes: &mut usize) {
        *nodes += 1;
        if *nodes > 4096 || depth > 24 {
            if *nodes == 4097 { output.push_str("[Display bound; inspect raw JSON]\n"); }
            return;
        }
        let label = match name {
            "physical_acceptance" => "Physical acceptance".to_owned(),
            "application_version" => "Application version".to_owned(),
            "schema" => "Data schema".to_owned(),
            "reason" => "Reason".to_owned(),
            "value" => "Value".to_owned(),
            _ => name.replace('_', " "),
        };
        let indent = "  ".repeat(depth);
        match value {
            Value::Object(fields) if !fields.is_empty() => {
                if !name.is_empty() { let _ = writeln!(output, "{indent}{label}:"); }
                let mut keys: Vec<_> = fields.keys().collect();
                keys.sort_unstable();
                for key in keys { entry(output, key, &fields[key.as_str()], depth + usize::from(!name.is_empty()), nodes); }
            }
            Value::Array(values) if !values.is_empty() => {
                let _ = writeln!(output, "{indent}{label}:");
                for (index, value) in values.iter().enumerate() {
                    entry(output, &format!("[{index}]"), value, depth + 1, nodes);
                }
            }
            value => {
                let prefix = if name.is_empty() { String::new() } else { format!("{label}: ") };
                let content = match value {
                    Value::Null => "Not reported".into(),
                    Value::Bool(flag) => if *flag { "Yes".into() } else { "No".into() },
                    Value::String(text) => crate::output::human_error(text),
                    _ => value.to_string(),
                };
                let _ = writeln!(output, "{indent}{prefix}{content}");
            }
        }
    }
    let mut result = String::new();
    let mut nodes = 0;
    entry(&mut result, "", value, 0, &mut nodes);
    result
}

pub fn command(args: &[OsString], json: bool) -> Result<String, String> {
    let mut reference = Catalog::load()?;
    let value = match args {
        [] => {
            let mut catalog = reference.0["catalog"].take();
            catalog["application_version"] = json!(env!("CARGO_PKG_VERSION"));
            catalog
        }
        [operation, id] if operation == "describe" => {
            let mut descriptor = reference.descriptor(id.to_str().unwrap_or(""))?.clone();
            descriptor["schema"] = json!("org.uke.control.action.v1");
            descriptor["api_version"] = json!(1);
            descriptor
        }
        [operation, id, args @ ..] if operation == "plan" => reference.plan(id.to_str().unwrap_or(""), args)?,
        _ => return Err("expected actions [describe ID|plan ID KEY=VALUE...]".into()),
    };
    if json { output::result(value.to_string().as_bytes(), true) } else { Ok(render(&value)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reproduces_safe_exact_argument_templates_and_refusals() {
        let reference = serde_json::from_str(CATALOG).unwrap();
        let firmware = plan(&reference, "charge.mode", &["mode=firmware".into()]).unwrap();
        assert_eq!(firmware["argv"], json!([PROGRAM, "charge", "mode", "firmware"]));
        assert_eq!(firmware["executed"], false);
        assert_eq!(firmware["confirmation_required"], true);
        for parameter in ["mode=--help", "mode=firmware\n", "mode=firmware\u{202e}", "other=firmware"] {
            assert!(plan(&reference, "charge.mode", &[parameter.into()]).is_err());
        }
        assert!(plan(&reference, "charge.mode", &["mode=firmware".into(), "mode=slow".into()]).is_err());
        let manifest = reference["catalog"]["actions"].as_array().unwrap();
        assert_eq!(manifest.len(), 141);
        assert!(manifest.iter().all(|item| reference["templates"][item["id"].as_str().unwrap()].is_array()));
    }

    #[test]
    fn tablet_rotation_review_preserves_confirmation_and_takes_no_operands() {
        let reference = serde_json::from_str(CATALOG).unwrap();
        let request = plan(&reference, "desktop.rotation-tablet", &[]).unwrap();
        assert_eq!(request["argv"], json!([PROGRAM, "desktop", "rotation", "tablet"]));
        assert_eq!(request["access"], "user");
        assert_eq!(request["confirmation_required"], true);
        assert_eq!(request["executed"], false);
        assert!(plan(&reference, "desktop.rotation-tablet", &["state=on".into()]).is_err());
    }

    #[test]
    fn threshold_review_carries_both_values_and_rejects_inverted_pairs() {
        let reference = serde_json::from_str(CATALOG).unwrap();
        let request = plan(&reference, "charge.thresholds", &["start=69".into(), "end=81".into()]).unwrap();
        assert_eq!(request["argv"], json!([PROGRAM, "charge", "thresholds", "69", "81"]));
        assert_eq!(request["access"], "root");
        assert_eq!(request["confirmation_required"], true);
        assert!(plan(&reference, "charge.thresholds", &["start=81".into(), "end=69".into()]).is_err());
        assert!(plan(&reference, "charge.thresholds", &["start=69".into()]).is_err());
    }
}
