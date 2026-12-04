// SPDX-License-Identifier: MIT

use crate::{bus::{Argument, Bus}, state};
use serde_json::json;
use std::ffi::{CString, OsString};

enum Request {
    Status,
    TestColors,
    Automatic,
    SetColor([u8; 3], u32),
    SetEnabled(bool),
    SetBrightness(u32),
}

impl Request {
    fn is_status(&self) -> bool { matches!(self, Self::Status) }
}

fn number(input: &OsString, maximum: u32) -> Result<u32, String> {
    input.to_str().and_then(|input| state::decimal(input).ok()).and_then(|value| u32::try_from(value).ok())
        .filter(|&value| value <= maximum).ok_or_else(|| "Light value out of range".into())
}

pub(crate) fn hex(input: &std::ffi::OsStr) -> Result<[u8; 3], String> {
    let input = input.to_str().unwrap_or("");
    let input = input.strip_prefix('#').unwrap_or(input);
    if input.len() != 6 {
        return Err("RGB color must be #RRGGBB".into());
    }
    if !input.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid HEX color".into());
    }
    let value = u32::from_str_radix(input, 16).map_err(|_| "Invalid HEX color")?;
    let [_, red, green, blue] = value.to_be_bytes();
    Ok([red, green, blue])
}

fn parse(rgb: bool, args: &[OsString]) -> Result<Request, String> {
    if let [operation] = args {
        if operation == "status" { return Ok(Request::Status); }
        if !rgb {
            if operation == "on" { return Ok(Request::SetEnabled(true)); }
            if operation == "off" { return Ok(Request::SetEnabled(false)); }
        } else {
            if operation == "test" { return Ok(Request::TestColors); }
            if operation == "auto" || operation == "off" { return Ok(Request::Automatic); }
        }
    }
    if !rgb {
        return match args {
            [operation, percent] if operation == "set" => Ok(Request::SetBrightness(number(percent, 100)?)),
            _ => Err("Usage: uke-control flashlight status|on|off|set 0..100".into()),
        };
    }
    let [operation, color, rest @ ..] = args else {
        return Err("Usage: uke-control led status|auto|off|test|set HEX [BRIGHTNESS]".into());
    };
    if operation != "set" {
        return Err("Usage: uke-control led status|auto|off|test|set HEX [BRIGHTNESS]".into());
    }
    let (color, percent) = match rest {
        [] => (hex(color)?, None),
        [percent] => (hex(color)?, Some(percent)),
        [green, blue, tail @ ..] if tail.len() <= 1 => (
            [number(color, 255)? as u8, number(green, 255)? as u8, number(blue, 255)? as u8], tail.first(),
        ),
        _ => return Err("Usage: uke-control led set #RRGGBB [0..100]".into()),
    };
    Ok(Request::SetColor(color, percent.map(|value| number(value, 100)).transpose()?.unwrap_or(100)))
}

pub fn query(rgb: bool, args: &[OsString]) -> Result<String, String> {
    let request = parse(rgb, args)?;
    let status = request.is_status();
    if !status && unsafe { libc::geteuid() } == 0 {
        return Err(if rgb { "Run RGB requests as the active desktop user; sudo is not needed" }
            else { "Run torch requests as the active desktop user; sudo is not needed" }.into());
    }
    let bus = Bus::open(false).ok_or("System bus unavailable")?;
    let (name, path, interface, fallback, invalid) = if rgb {
        (c"org.senemos.Uke.Rgb", c"/org/senemos/Uke/Rgb", c"org.senemos.Uke.Rgb1", "RGB service unavailable", "Invalid RGB service response")
    } else {
        (c"org.senemos.Uke.Torch", c"/org/senemos/Uke/Torch", c"org.senemos.Uke.Torch1", "Torch service unavailable", "Invalid torch service response")
    };
    let call = |method, arguments: &[Argument<'_>]| bus.call_activating(name, path, interface, method, arguments, fallback);
    let reply = match request {
        Request::Status => call(c"Status", &[]),
        Request::TestColors => call(c"TestColors", &[]),
        Request::Automatic => call(c"Automatic", &[]),
        Request::SetEnabled(on) => call(c"SetEnabled", &[Argument::Boolean(on)]),
        Request::SetBrightness(percent) => call(c"SetBrightness", &[Argument::Unsigned(percent)]),
        Request::SetColor([red, green, blue], percent) => {
            let color = CString::new(format!("#{red:02x}{green:02x}{blue:02x}")).map_err(|_| "Invalid HEX color")?;
            call(c"SetColor", &[Argument::String(&color), Argument::Unsigned(percent)])
        }
    };
    match reply {
        Ok(mut reply) => reply.string_up_to(b's', 65_536).ok_or_else(|| invalid.into()),
        Err(_) if status && rgb => Ok(json!({"schema": "org.uke.control.rgb.v1",
            "available": false, "mode": null, "reason": "service_unavailable"}).to_string()),
        Err(_) if status => Ok(json!({"schema": "org.uke.control.lights.v1", "physical_acceptance": null,
            "flashlight": {"available": false, "on": null, "brightness_percent": null, "requested_percent": null,
                "reason": "service_unavailable"}, "rgb": {"available": false, "on": null, "brightness_percent": null}}).to_string()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_rgb_encodings_brightness_limits_and_automatic_mode() {
        let args = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(matches!(parse(true, &args(&["set", "#0506ff", "20"])), Ok(Request::SetColor([5, 6, 255], 20))));
        assert!(matches!(parse(true, &args(&["set", "5", "6", "255"])), Ok(Request::SetColor([5, 6, 255], 100))));
        assert!(matches!(parse(true, &args(&["off"])), Ok(Request::Automatic)));
        assert!(matches!(parse(false, &args(&["off"])), Ok(Request::SetEnabled(false))));
        assert!(parse(false, &args(&["set", "101"])).is_err());
        assert!(parse(true, &args(&["set", "#1100xx"])).is_err());
        assert!(parse(true, &args(&["set", "256", "0", "0"])).is_err());
    }
}
