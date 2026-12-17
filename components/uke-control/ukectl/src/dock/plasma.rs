// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Component, Path};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::bus::Bus;
use crate::{process, state};

use super::layout::{Layout, Mode, Output};

const ROTATIONS: [u64; 8] = [1, 2, 4, 8, 16, 32, 64, 128];
const TRANSFORMS: [&str; 8] = [
    "none", "left", "inverted", "right", "flipped", "flipped90", "flipped180", "flipped270",
];
const OUTPUT_LIMIT: usize = 1024 * 1024;
const BUS_TIMEOUT: Duration = Duration::from_secs(2);

fn wayland_socket(runtime: &Path, display: &Path) -> bool {
    let valid_path = if display.is_absolute() {
        display.parent() == Some(runtime)
    } else {
        let mut components = display.components();
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
    };
    valid_path && fs::symlink_metadata(runtime.join(display)).is_ok_and(|info| {
        info.file_type().is_socket() && info.uid() == unsafe { libc::geteuid() }
    })
}

fn manager_display(bus: &Bus, runtime: &Path) -> Option<OsString> {
    let mut reply = bus.call_bounded(c"org.freedesktop.systemd1", c"/org/freedesktop/systemd1",
        c"org.freedesktop.DBus.Properties", c"Get", &[c"org.freedesktop.systemd1.Manager", c"Environment"],
        Instant::now() + BUS_TIMEOUT, BUS_TIMEOUT)?;
    if !reply.signature_is(c"v") || !reply.enter(b'v', c"as").ok()? || !reply.enter(b'a', c"s").ok()? {
        return None;
    }
    for _ in 0..4096 {
        let entry = reply.string_up_to(b's', 131_072)?;
        if let Some(display) = entry.strip_prefix("WAYLAND_DISPLAY=") {
            if wayland_socket(runtime, Path::new(display)) {
                return Some(display.into());
            }
        }
    }
    None
}

pub(super) fn display(bus: &Bus, runtime: &Path, inherited: Option<&OsStr>) -> Option<OsString> {
    if !runtime.is_absolute() {
        return None;
    }
    manager_display(bus, runtime).or_else(|| {
        inherited.filter(|name| wayland_socket(runtime, Path::new(name))).map(OsStr::to_owned)
    })
}

pub(super) fn doctor(bus: &Bus, arguments: &[String]) -> Option<Vec<u8>> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let inherited = std::env::var_os("WAYLAND_DISPLAY");
    let display = display(bus, Path::new(&runtime), inherited.as_deref())?;
    let mut command = Command::new("/usr/bin/timeout");
    command.args(["--kill-after=1s", "4s", crate::plasma::KSCREEN_DOCTOR])
        .args(arguments)
        .env("WAYLAND_DISPLAY", display)
        .env("LC_ALL", crate::plasma::KSCREEN_LOCALE);
    let (status, output) = process::capture_stdout(&mut command, Duration::from_secs(6), OUTPUT_LIMIT).ok()?;
    status.success().then_some(output)
}

fn edid_identity(sysfs: &Path, connector: &str) -> Option<Vec<u8>> {
    let suffix = format!("-{connector}");
    let mut identity: Option<Vec<u8>> = None;
    for entry in fs::read_dir(sysfs).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue; };
        if !name.starts_with("card") || !name.ends_with(&suffix) {
            continue;
        }
        let Ok(file) = File::open(entry.path().join("edid")) else { continue; };
        let mut bytes = Vec::new();
        if file.take(4097).read_to_end(&mut bytes).is_err()
            || !(128..=4096).contains(&bytes.len()) || bytes.len() % 128 != 0
        {
            continue;
        }
        if identity.as_ref().is_some_and(|found| *found != bytes) {
            return None;
        }
        identity = Some(bytes);
    }
    identity
}

fn parse(data: &[u8], identify: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Layout> {
    let json = state::strict_json(data, 32).ok()?;
    let outputs = json["outputs"].as_array()?;
    if outputs.len() > 16 {
        return None;
    }
    let mut layout = Layout::default();
    for row in outputs.iter().filter(|row| row["connected"].as_bool() == Some(true)) {
        let name = row["name"].as_str()?;
        if name.is_empty() || name.len() > 64
            || row.get("replicationSource").is_some_and(|value| !value.is_null() && value.as_u64() != Some(0))
            || layout.outputs.iter().any(|output| output.name == name)
        {
            return None;
        }
        let builtin = name.starts_with("DSI-");
        let identity = if name.starts_with("DP-") { identify(name)? } else { name.as_bytes().into() };
        let mut output = Output::new(name.into(), identity, builtin);
        output.enabled = row["enabled"].as_bool().unwrap_or(false);
        output.priority = u32::try_from(row["priority"].as_u64().unwrap_or_default()).ok()?;
        output.scale = row["scale"].as_f64()?;
        if !(0.5..=8.0).contains(&output.scale) {
            return None;
        }
        output.x = i32::try_from(row["pos"]["x"].as_i64().unwrap_or_default()).ok()?;
        output.y = i32::try_from(row["pos"]["y"].as_i64().unwrap_or_default()).ok()?;
        output.mode = row["currentModeId"].as_str().unwrap_or_default().into();
        let rotation = row["rotation"].as_u64()?;
        output.transform = ROTATIONS.iter().position(|value| *value == rotation)? as u32;
        let modes = row["modes"].as_array()?;
        let preferred = row["preferredModes"].as_array();
        if modes.len() > 512 || preferred.is_some_and(|values| values.len() > 512) {
            return None;
        }
        for item in modes {
            let Some(mode) = parse_mode(item, preferred.map(Vec::as_slice).unwrap_or_default()) else { continue; };
            if mode.valid() {
                output.modes.push(mode);
            }
        }
        layout.outputs.push(output);
    }
    Some(layout)
}

fn parse_mode(item: &serde_json::Value, preferred: &[serde_json::Value]) -> Option<Mode> {
    let id = item["id"].as_str()?;
    Some(Mode {
        id: id.into(),
        width: i32::try_from(item["size"]["width"].as_i64()?).ok()?,
        height: i32::try_from(item["size"]["height"].as_i64()?).ok()?,
        refresh: item["refreshRate"].as_f64()?,
        preferred: preferred.iter().any(|value| value.as_str() == Some(id)),
    })
}

fn arguments(layout: &Layout, identify: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<String>> {
    let mut arguments = Vec::new();
    let mut priority = Vec::new();
    for output in &layout.outputs {
        if output.name.starts_with("DP-") && identify(&output.name).as_ref() != Some(&output.identity) {
            return None;
        }
        let prefix = format!("output.{}.", output.name);
        arguments.push(format!("{prefix}{}", if output.enabled { "enable" } else { "disable" }));
        if !output.enabled {
            continue;
        }
        let rotation = TRANSFORMS.get(output.transform as usize)?;
        arguments.push(format!("{prefix}mode.{}", output.mode));
        arguments.push(format!("{prefix}position.{},{}", output.x, output.y));
        arguments.push(format!("{prefix}scale.{:.6}", output.scale));
        arguments.push(format!("{prefix}rotation.{rotation}"));
        if output.priority > 0 {
            priority.push(output);
        }
    }
    // KScreen renumbers enabled outputs after each assignment.
    priority.sort_by_key(|output| std::cmp::Reverse(output.priority));
    for output in priority {
        arguments.push(format!("output.{}.priority.{}", output.name, output.priority));
    }
    Some(arguments)
}

pub(super) fn read(bus: &Bus, sysfs: &Path) -> Option<Layout> {
    let data = doctor(bus, &["-j".into()])?;
    parse(&data, |name| edid_identity(sysfs, name))
}

pub(super) fn apply(bus: &Bus, sysfs: &Path, layout: &Layout) -> bool {
    arguments(layout, |name| edid_identity(sysfs, name)).is_some_and(|arguments| doctor(bus, &arguments).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::layout::{self, tests::output};

    #[test]
    fn parses_kscreen_modes_without_losing_binary_edid_identity() {
        let source = br#"{"outputs":[{"connected":true,"name":"DP-1","enabled":true,"priority":1,
          "scale":1.25,"pos":{"x":-8,"y":12},"currentModeId":"uhd","rotation":2,"replicationSource":0,
          "preferredModes":["uhd"],"modes":[{"id":"uhd","size":{"width":3840,"height":2160},"refreshRate":59.94},
          {"id":"bad","size":{"width":9999999999999,"height":2160},"refreshRate":59.94}]},
          {"connected":false,"name":"DP-2"}]}"#;
        let edid = vec![0, 255, 31];
        let parsed = parse(source, |name| (name == "DP-1").then(|| edid.clone())).unwrap();
        let output = &parsed.outputs[0];
        assert_eq!(output.identity, edid);
        assert_eq!((output.x, output.y, output.scale, output.transform), (-8, 12, 1.25, 1));
        assert_eq!(output.modes.len(), 1);
        assert!(output.modes[0].preferred);
        assert!(parse(source, |_| None).is_none());
        let clone = String::from_utf8(source.to_vec()).unwrap().replace("replicationSource\":0", "replicationSource\":2");
        assert!(parse(clone.as_bytes(), |_| Some(edid.clone())).is_none());
    }

    #[test]
    fn applies_one_kscreen_transaction_with_priorities_last_and_fresh_edids() {
        let open = Layout { outputs: vec![
            output("DSI-1", true, true, 1),
            output("DP-1", false, true, 2),
            output("DP-2", false, false, 0),
        ], ..Layout::default() };
        let dock = layout::plan(&open).unwrap();
        let args = arguments(&dock.target, |name| Some(name.as_bytes().into())).unwrap();
        assert!(args.contains(&"output.DSI-1.disable".into()));
        assert!(args.contains(&"output.DP-1.scale.1.000000".into()));
        assert_eq!(&args[args.len() - 2..], ["output.DP-2.priority.2", "output.DP-1.priority.1"]);
        assert!(arguments(&dock.target, |_| Some(b"changed edid".to_vec())).is_none());
    }
}
