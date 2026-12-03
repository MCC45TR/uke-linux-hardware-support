// SPDX-License-Identifier: MIT

use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::time::{Duration, Instant};

use crate::bus::{Bus, Message};

use super::layout::{Layout, Mode, Output};

const SERVICE: &CStr = c"org.gnome.Mutter.DisplayConfig";
const PATH: &CStr = c"/org/gnome/Mutter/DisplayConfig";
const CURRENT: &CStr = c"ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv}";
const MONITOR: &CStr = c"(ssss)a(siiddada{sv})a{sv}";
const MODE: &CStr = c"siiddada{sv}";
const LOGICAL: &CStr = c"iiduba(ssss)a{sv}";
const APPLY_LOGICAL: &CStr = c"iiduba(ssa{sv})";
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const APPLY_TIMEOUT: Duration = Duration::from_secs(3);

fn properties(
    message: &mut Message,
    mut read: impl FnMut(&str, &mut Message) -> Option<bool>,
) -> Option<()> {
    if !message.enter(b'a', c"{sv}").ok()? {
        return None;
    }
    let mut seen = BTreeSet::new();
    while message.enter(b'e', c"sv").ok()? {
        let name = message.string(b's')?;
        if seen.len() == 256 || !seen.insert(name.clone()) {
            return None;
        }
        if !read(&name, message)? {
            message.skip_variant().ok()?;
        }
        message.exit().ok()?;
    }
    message.exit().ok()
}

fn bool_property(message: &mut Message) -> Option<bool> {
    message.variant(b'b').ok()?.as_bool()
}

fn unsigned_property(message: &mut Message) -> Option<u32> {
    u32::try_from(message.variant(b'u').ok()?.as_u64()?).ok()
}

fn monitor_spec(message: &mut Message) -> Option<(String, Vec<u8>)> {
    if !message.enter(b'r', c"ssss").ok()? {
        return None;
    }
    let name = message.string_up_to(b's', 64)?;
    if name.is_empty() {
        return None;
    }
    let vendor = message.string(b's')?;
    let product = message.string(b's')?;
    let serial = message.string(b's')?;
    message.exit().ok()?;
    Some((name, [vendor, product, serial].join("\u{1f}").into_bytes()))
}

fn integer(message: &mut Message) -> Option<i32> {
    i32::try_from(message.basic(b'i')?.as_i64()?).ok()
}

fn mode(message: &mut Message, current: &mut String) -> Option<Option<Mode>> {
    let mut mode = Mode {
        id: message.string(b's')?,
        width: integer(message)?,
        height: integer(message)?,
        refresh: message.basic(b'd')?.as_f64()?,
        preferred: false,
    };
    // The preferred and advertised scale values are advisory for this policy.
    message.skip(c"dad")?;
    let mut interlaced = false;
    properties(message, |name, value| {
        match name {
            "is-preferred" => mode.preferred = bool_property(value)?,
            "is-current" => {
                if bool_property(value)? {
                    current.clone_from(&mode.id);
                }
            }
            "is-interlaced" => interlaced = bool_property(value)?,
            _ => return Some(false),
        }
        Some(true)
    })?;
    Some((!interlaced && mode.valid()).then_some(mode))
}

fn monitor(message: &mut Message) -> Option<Output> {
    let (name, identity) = monitor_spec(message)?;
    let mut output = Output::new(name, identity, false);
    if !message.enter(b'a', c"(siiddada{sv})").ok()? {
        return None;
    }
    let mut count = 0;
    while message.enter(b'r', MODE).ok()? {
        count += 1;
        if count > 512 {
            return None;
        }
        if let Some(mode) = mode(message, &mut output.mode)? {
            output.modes.push(mode);
        }
        message.exit().ok()?;
    }
    message.exit().ok()?;
    properties(message, |name, value| {
        match name {
            "is-builtin" => output.builtin = bool_property(value)?,
            "is-for-lease" if bool_property(value)? => return None,
            "is-for-lease" => {}
            "is-underscanning" => output.underscan = Some(bool_property(value)?),
            "color-mode" => output.color_mode = Some(unsigned_property(value)?),
            _ => return Some(false),
        }
        Some(true)
    })?;
    output.builtin |= output.name.starts_with("DSI-");
    Some(output)
}

fn logical(message: &mut Message, outputs: &mut [Output]) -> Option<()> {
    let x = integer(message)?;
    let y = integer(message)?;
    let scale = message.basic(b'd')?.as_f64()?;
    let transform = message.unsigned()?;
    let primary = message.basic(b'b')?.as_bool()?;
    if transform >= 8 || !(0.5..=8.0).contains(&scale) || !message.enter(b'a', c"(ssss)").ok()? {
        return None;
    }
    let (name, identity) = monitor_spec(message)?;
    if !message.at_end() {
        // A mirrored layout has more than one physical monitor in this entry.
        return None;
    }
    message.exit().ok()?;
    message.skip(c"a{sv}")?;
    let output = outputs.iter_mut().find(|output| output.name == name && output.identity == identity)?;
    if output.enabled {
        return None;
    }
    output.enabled = true;
    output.x = x;
    output.y = y;
    output.scale = scale;
    output.transform = transform;
    output.priority = if primary { 1 } else { 2 };
    Some(())
}

fn parse(message: &mut Message) -> Option<Layout> {
    if !message.signature_is(CURRENT) {
        return None;
    }
    let mut result = Layout { serial: message.unsigned()?, layout_mode: 1, outputs: Vec::new() };
    if !message.enter(b'a', c"((ssss)a(siiddada{sv})a{sv})").ok()? {
        return None;
    }
    while message.enter(b'r', MONITOR).ok()? {
        if result.outputs.len() >= 16 {
            return None;
        }
        let output = monitor(message)?;
        if result.outputs.iter().any(|existing| existing.name == output.name) {
            return None;
        }
        result.outputs.push(output);
        message.exit().ok()?;
    }
    message.exit().ok()?;
    if !message.enter(b'a', c"(iiduba(ssss)a{sv})").ok()? {
        return None;
    }
    while message.enter(b'r', LOGICAL).ok()? {
        logical(message, &mut result.outputs)?;
        message.exit().ok()?;
    }
    message.exit().ok()?;
    properties(message, |name, value| {
        if name != "layout-mode" {
            return Some(false);
        }
        result.layout_mode = unsigned_property(value)?;
        Some(true)
    })?;
    message.at_end().then_some(result)
}

fn append_monitor(message: &mut Message, output: &Output) -> Option<()> {
    if output.mode.is_empty() || output.transform >= 8 || !(0.5..=8.0).contains(&output.scale) {
        return None;
    }
    message.open(b'r', APPLY_LOGICAL)?;
    message.append_i32(output.x)?;
    message.append_i32(output.y)?;
    message.append_f64(output.scale)?;
    message.append_u32(output.transform)?;
    message.append_bool(output.priority == 1)?;
    message.open(b'a', c"(ssa{sv})")?;
    message.open(b'r', c"ssa{sv}")?;
    message.append_string(&CString::new(output.name.as_str()).ok()?)?;
    message.append_string(&CString::new(output.mode.as_str()).ok()?)?;
    message.open(b'a', c"{sv}")?;
    if let Some(underscan) = output.underscan {
        message.open(b'e', c"sv")?;
        message.append_string(c"underscanning")?;
        message.open(b'v', c"b")?;
        message.append_bool(underscan)?;
        message.close()?;
        message.close()?;
    }
    if let Some(color) = output.color_mode {
        message.open(b'e', c"sv")?;
        message.append_string(c"color-mode")?;
        message.open(b'v', c"u")?;
        message.append_u32(color)?;
        message.close()?;
        message.close()?;
    }
    for _ in 0..4 {
        message.close()?;
    }
    Some(())
}

fn request(bus: &Bus, serial: u32, layout: &Layout, method: u32) -> Option<Message> {
    let mut message = bus.request(SERVICE, PATH, SERVICE, c"ApplyMonitorsConfig")?;
    message.forbid_activation()?;
    message.append_u32(serial)?;
    message.append_u32(method)?;
    message.open(b'a', c"(iiduba(ssa{sv}))")?;
    for output in layout.outputs.iter().filter(|output| output.enabled) {
        append_monitor(&mut message, output)?;
    }
    message.close()?;
    message.open(b'a', c"{sv}")?;
    message.close()?;
    Some(message)
}

pub(super) fn read(bus: &Bus) -> Option<Layout> {
    let mut reply = bus.call_bounded(SERVICE, PATH, SERVICE, c"GetCurrentState", &[],
        Instant::now() + READ_TIMEOUT, READ_TIMEOUT)?;
    parse(&mut reply)
}

pub(super) fn apply(bus: &Bus, serial: u32, layout: &Layout) -> bool {
    // Verify and apply temporarily under the same compositor serial.
    [0, 1].into_iter().all(|method| {
        request(bus, serial, layout, method).and_then(|message| bus.send(&message, APPLY_TIMEOUT))
            .is_some_and(|reply| reply.signature_is(c""))
    })
}
