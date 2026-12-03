// SPDX-License-Identifier: MIT

use serde_json::Value;
use std::fmt::Write as _;

pub const STARTUP_HUMAN: &str =
    "Startup tasks completed: yes\nReceipt: /var/lib/uke-control/startup.json";
pub const STARTUP_JSON: &str =
    r#"{"startup_tasks_completed":true,"receipt":"/var/lib/uke-control/startup.json"}"#;

pub fn human_error(error: &str) -> String {
    let mut message = String::with_capacity(error.len());
    for character in error.chars() {
        match character {
            '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}' => {
                write!(message, "\\x{:02x}", character as u32).unwrap();
            }
            _ => message.push(character),
        }
    }
    message
}

pub fn quote(output: &mut String, input: &str) {
    output.push('"');
    for character in input.chars() {
        match character {
            '"' | '\\' => {
                output.push('\\');
                output.push(character);
            }
            '\0'..='\u{1f}' | '\u{7f}' => write!(output, "\\u{:04x}", character as u32).unwrap(),
            _ => output.push(character),
        }
    }
    output.push('"');
}

pub fn error(error: &str, json: bool, status: u8) {
    if json {
        let mut message = String::new();
        quote(&mut message, error);
        let code = if status == 64 { "USAGE_ERROR" } else { "OPERATION_FAILED" };
        eprintln!(
            "{{\"schema\":\"org.uke.control.error.v1\",\"error\":{{\"code\":\"{code}\",\"message\":{message},\"retryable\":false,\"operation_id\":null}},\"exit_status\":{status}}}"
        );
    } else {
        eprintln!("uke-control: {}", human_error(error));
    }
}

fn label(key: &str) -> String {
    let named = match key {
        "usb" => "USB",
        "rgb" => "Notification LED",
        "scmi" => "SCMI",
        "physical_acceptance" => "Physical validation",
        "requested_percent" => "Requested brightness (%)",
        "brightness_percent" => "Applied brightness (%)",
        "max_microamp" => "Maximum current (µA)",
        "io_error" | "kernel_io_error" => "Kernel I/O error",
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    let (stem, unit) = [
        ("_bytes", "bytes"), ("_percent", "%"), ("_microamp", "µA"), ("_hz", "Hz"),
        ("_ns", "ns"), ("_ms", "ms"), ("_uv", "µV"), ("_ua", "µA"), ("_deci_c", "0.1 °C"),
    ].iter().find_map(|(suffix, unit)| key.strip_suffix(*suffix).map(|stem| (stem, *unit)))
        .unwrap_or((key, ""));
    let mut title = stem.replace('_', " ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    if !unit.is_empty() {
        write!(title, " ({unit})").unwrap();
    }
    human_error(&title)
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "not reported".into(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        Value::String(value) => human_error(value),
        _ => value.to_string(),
    }
}

fn render(output: &mut String, value: &Value, key: &str, depth: usize) -> Result<(), String> {
    if depth > 64 {
        return Err("Backend response exceeds the display nesting limit".into());
    }
    let indent = "  ".repeat(depth);
    if let Some(nested) = value.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()) {
        if nested.is_object() || nested.is_array() {
            if !key.is_empty() {
                writeln!(output, "{indent}{}:", label(key)).unwrap();
            }
            return render(output, &nested, "", depth + 1);
        }
    }
    match value {
        Value::Object(fields) => {
            let mut depth = depth;
            if !key.is_empty() {
                writeln!(output, "{indent}{}:", label(key)).unwrap();
                depth += 1;
            }
            if fields.is_empty() {
                writeln!(output, "{}No entries", "  ".repeat(depth)).unwrap();
            }
            for (name, value) in fields {
                if !matches!(name.as_str(), "schema" | "schema_version" | "kind") {
                    render(output, value, name, depth)?;
                }
            }
        }
        Value::Array(items) => {
            if !key.is_empty() {
                writeln!(output, "{indent}{}:", label(key)).unwrap();
            }
            if items.is_empty() {
                writeln!(output, "{indent}  None").unwrap();
            }
            for (index, item) in items.iter().enumerate() {
                if item.is_object() || item.is_array() {
                    writeln!(output, "{indent}  Item {}:", index + 1).unwrap();
                    render(output, item, "", depth + 2)?;
                } else {
                    writeln!(output, "{indent}  {}", scalar(item)).unwrap();
                }
            }
        }
        _ => {
            let mut text = scalar(value);
            if matches!(key, "reason" | "state" | "effective_state") {
                text = text.replace('_', " ");
            }
            if value.is_null() && key == "physical_acceptance" {
                text = "not established".into();
            }
            output.push_str(&indent);
            if !key.is_empty() {
                write!(output, "{}: ", label(key)).unwrap();
            }
            let mut lines = text.split_terminator('\n');
            match lines.next() {
                Some(first) => writeln!(output, "{first}").unwrap(),
                None => writeln!(output, "(empty)").unwrap(),
            }
            for line in lines {
                writeln!(output, "{indent}  {line}").unwrap();
            }
        }
    }
    Ok(())
}

pub fn result(bytes: &[u8], json: bool) -> Result<String, String> {
    let text = String::from_utf8_lossy(bytes);
    let parsed = serde_json::from_str::<Value>(&text);
    if json {
        let mut output = if parsed.is_ok() {
            text.into_owned()
        } else {
            let mut output = String::from("{\"schema\":\"org.uke.control.result.v1\",\"output\":");
            quote(&mut output, &text);
            output.push('}');
            output
        };
        if !output.ends_with('\n') {
            output.push('\n');
        }
        return Ok(output);
    }

    let mut output = String::new();
    if let Ok(value) = parsed {
        render(&mut output, &value, "", 0)?;
    } else {
        for line in text.split_terminator('\n') {
            if let Ok(value) = serde_json::from_str::<Value>(line) {
                render(&mut output, &value, "", 0)?;
            } else if line.trim_start_matches([' ', '\t']).starts_with(['{', '[']) {
                return Err("Malformed structured response from backend".into());
            } else {
                writeln!(output, "{}", human_error(line)).unwrap();
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_inventory_in_provider_field_order() {
        let inventory = b"{\"blockdevices\":[{\"name\":\"sda\",\"size\":1024,\"fstype\":null,\"mountpoints\":[null]}]}";
        let report = "Blockdevices:\n  Item 1:\n    Name: sda\n    Size: 1024\n    Fstype: not reported\n    Mountpoints:\n      not reported\n";
        assert_eq!(result(inventory, false).unwrap(), report);
        assert_eq!(result(inventory, true).unwrap(), format!("{}\n", std::str::from_utf8(inventory).unwrap()));
    }

    #[test]
    fn wraps_text_for_json_and_rejects_malformed_structure_in_human_mode() {
        assert_eq!(result(b"one\ntwo", false).unwrap(), "one\ntwo\n");
        assert_eq!(result(b"one\ntwo", true).unwrap(), "{\"schema\":\"org.uke.control.result.v1\",\"output\":\"one\\u000atwo\"}\n");
        assert!(result(b"  [missing", false).is_err());
    }
}
