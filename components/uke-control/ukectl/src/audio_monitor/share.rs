// SPDX-License-Identifier: MIT
use crate::{boot, process};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::{fs::OpenOptionsExt, process::CommandExt};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const HELP: &str = "Usage: ukectl audio share list | SERIAL SERIAL [SERIAL ...] | broadcast-config NEW.conf\nChoose 2 to 8 connected Bluetooth outputs. Select Uke Share for the intended application. Ctrl+C removes it.\nThe optional private LC3 configuration requires a broadcast-capable BlueZ setup. Keep the generated code private.";

fn sinks(graph: &Value) -> Result<Vec<u64>, String> {
    let mut result = Vec::new();
    for entry in graph.as_array().ok_or("Invalid PipeWire inventory")? {
        let props = &entry["info"]["props"];
        if entry["type"] == "PipeWire:Interface:Node"
            && props["media.class"] == "Audio/Sink"
            && props["node.name"]
                .as_str()
                .is_some_and(|n| n.starts_with("bluez_output."))
        {
            let id = props["object.serial"]
                .as_u64()
                .filter(|s| *s > 0)
                .ok_or("Missing Bluetooth serial")?;
            if result.contains(&id) {
                return Err("Ambiguous Bluetooth serial".into());
            }
            result.push(id);
        }
    }
    Ok(result)
}

fn arguments(available: &[u64], selected: &[OsString]) -> Result<String, String> {
    if !(2..=8).contains(&selected.len()) {
        return Err(HELP.into());
    }
    let mut ids = Vec::new();
    let mut matches = String::new();
    for word in selected {
        let serial = word
            .to_str()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|id| available.contains(id))
            .ok_or("Choose a connected Bluetooth sink serial from 'audio share list'")?;
        if ids.contains(&serial) {
            return Err("Choose distinct receivers".into());
        }
        ids.push(serial);
        matches.push_str(&format!(
            " {{media.class=Audio/Sink object.serial={serial}}}"
        ));
    }
    Ok(format!("{{ combine.mode=sink node.name=uke_share node.description=\"Uke Share\" \
        combine.latency-compensate=true combine.props={{ audio.position=[ FL FR ] priority.session=0 }} \
        stream.props={{ node.dont-reconnect=true node.dont-fallback=true }} \
        stream.rules=[{{ matches=[{matches} ] actions={{ create-stream={{}} }} }}] }}"))
}

// Emit a private WirePlumber fragment only. Do not restart the user's session,
// choose a default sink, or begin broadcasting from the command line.
fn fragment(bytes: &[u8; 16]) -> String {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let code: String = bytes
        .iter()
        .map(|b| alphabet[usize::from(b & 63)] as char)
        .collect();
    let config = json!([{"broadcast_code":code,"encryption":true,"sync_factor":2,
        "bis":[{"qos_preset":"24_2_1","audio_channel_allocation":1},
               {"qos_preset":"24_2_1","audio_channel_allocation":2}]}]);
    format!("monitor.bluez.properties = {{\n  bluez5.roles = [ a2dp_sink a2dp_source bap_sink bap_source hfp_hf hfp_ag bap_bcast_source ]\n  bluez5.bcast_source.config = {config}\n}}\n")
}

fn export(path: &Path) -> Result<(), String> {
    if path.extension().is_none_or(|v| v != "conf") {
        return Err(HELP.into());
    }
    let mut seed = [0; 16];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut seed))
        .map_err(|_| "Cannot create a private broadcast code")?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| "Choose a new private .conf file")?;
    if output
        .write_all(fragment(&seed).as_bytes())
        .and_then(|_| output.sync_all())
        .is_err()
    {
        let _ = fs::remove_file(path);
        return Err("Could not save the private configuration".into());
    }
    println!("Private WirePlumber fragment saved. Review existing roles before placing it in wireplumber.conf.d. No stream started.");
    Ok(())
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    if matches!(args,[a] if a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(0);
    }
    if unsafe { libc::geteuid() } == 0 {
        return Err("Use the desktop account".into());
    }
    boot::require_board()?;
    if let [op, path] = args {
        if op == "broadcast-config" {
            return export(Path::new(path)).map(|_| 0);
        }
    }
    let (status, bytes) = process::capture_stdout_quiet(
        &mut Command::new("/usr/bin/pw-dump"),
        Duration::from_secs(4),
        8 << 20,
    )
    .map_err(|_| "Cannot inspect the PipeWire session")?;
    if !status.success() {
        return Err("PipeWire session unavailable".into());
    }
    let graph: Value = serde_json::from_slice(&bytes).map_err(|_| "Invalid PipeWire graph")?;
    let available = sinks(&graph)?;
    if matches!(args,[a] if a=="list") {
        if available.is_empty() {
            println!("No Bluetooth audio output connected");
        }
        for entry in graph.as_array().unwrap() {
            let p = &entry["info"]["props"];
            if let Some(id) = p["object.serial"]
                .as_u64()
                .filter(|id| available.contains(id))
            {
                let name: String = p["node.description"]
                    .as_str()
                    .unwrap_or("Bluetooth")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect();
                println!("{id}  {name}");
            }
        }
        return Ok(0);
    }
    if graph
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["info"]["props"]["node.name"] == "uke_share")
    {
        return Err("Uke Share is already active".into());
    }
    let rules = arguments(&available, args)?;
    eprintln!("Select Uke Share in your player. Press Ctrl+C to stop sharing.");
    let error = Command::new("/usr/bin/pw-cli")
        .args([
            "-m",
            "load-module",
            "libpipewire-module-combine-stream",
            &rules,
        ])
        .exec();
    Err(format!("Cannot start the PipeWire audio route: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share_pins_only_two_explicit_bluetooth_outputs() {
        let node = |id, name, class| {
            json!({"type":"PipeWire:Interface:Node","info":{"props":{
            "node.name":name,"media.class":class,"object.serial":id}}})
        };
        let graph = json!([
            node(20, "bluez_output.a", "Audio/Sink"),
            node(21, "bluez_output.b", "Audio/Sink"),
            node(22, "alsa_output.b", "Audio/Sink"),
            node(23, "bluez_output.c", "Audio/Source")
        ]);
        let ids = sinks(&graph).unwrap();
        assert_eq!(ids, [20, 21]);
        for invalid in ["20", "22", "23", "21}", "-1"] {
            assert!(arguments(&ids, &["20".into(), invalid.into()]).is_err());
        }
        let rules = arguments(&ids, &["20".into(), "21".into()]).unwrap();
        assert!(rules.contains("node.dont-fallback=true") && rules.contains("object.serial=21"));
    }
    #[test]
    fn share_private_broadcast_uses_distinct_left_and_right_channels() {
        let text = fragment(&[63; 16]);
        let line = text
            .lines()
            .find_map(|l| l.split_once("config = "))
            .unwrap()
            .1;
        let groups: Value = serde_json::from_str(line).unwrap();
        assert_eq!(groups[0]["encryption"], true);
        assert_eq!(groups[0]["broadcast_code"].as_str().unwrap().len(), 16);
        assert_eq!(groups[0]["bis"][0]["audio_channel_allocation"], 1);
        assert_eq!(groups[0]["bis"][1]["audio_channel_allocation"], 2);
    }
}
