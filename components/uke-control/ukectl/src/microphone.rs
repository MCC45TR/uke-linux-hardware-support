// SPDX-License-Identifier: MIT

use crate::{login, microphone_engine, microphone_graph as graph, overview, process, state};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const SELECTION: &str = "uke.microphone.selection";
const PROCESSING: &str = "uke.microphone.processing";
const AGC: &str = "uke.microphone.agc";
const EFFECTS: &[&str] = &["aec", "ns", "hpf", "agc"];

fn parse(data: &[u8]) -> Result<Value, String> {
    if data.len() > 4 * 1024 * 1024 { return Err("Microphone snapshot exceeds its size limit".into()); }
    let data = overview::parse(data).map_err(|_| "Invalid microphone snapshot")?;
    let mut pending = vec![(&data, 0)];
    while let Some((node, depth)) = pending.pop() {
        if depth > 48 { return Err("Invalid microphone snapshot".into()); }
        if let Some(children) = node.as_array() { pending.extend(children.iter().map(|child| (child, depth + 1))); }
        if let Some(fields) = node.as_object() { pending.extend(fields.values().map(|child| (child, depth + 1))); }
    }
    Ok(data)
}

fn kernel_marker(components: &str) -> bool {
    let Some(release) = components.strip_prefix("mic:uke-4ch-v4 kernel:") else { return false };
    let release = release.strip_suffix("-unstable").unwrap_or(release);
    let Some((base, build)) = release.split_once('-') else { return false };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    digits(build) && base.split('.').count() == 3 && base.split('.').all(digits)
}

fn admitted_array(props: &Value) -> Result<bool, String> {
    if props["media.class"] != "Audio/Source" || props["device.api"] != "alsa" || props["audio.channels"] != 4 {
        return Ok(false);
    }
    if !props["alsa.components"].as_str().is_some_and(kernel_marker)
        || (props["alsa.card_name"] != "POCO-Pad-X1" && props["alsa.long_card_name"] != "Xiaomi Pad 7")
    {
        return Ok(false);
    }
    let positions = parse(props["audio.position"].as_str().unwrap_or("[]").as_bytes())?;
    Ok(positions == json!(["AUX0", "AUX1", "AUX2", "AUX3"]))
}

fn base(session: bool) -> Value {
    let mut result = json!({"schema_version": 1, "selection": "auto",
        "selection_scope": "new_implicit_mono_or_stereo_streams", "local_session": session, "supported": false,
        "policy_available": false, "processing_policy_available": false, "processing_profile": "off",
        "agc_requested": false, "ready": false, "reason": "no_qualified_v4_array", "cpu_acceptance": "not measured",
        "energy_acceptance": "not measured", "orientation_calibrated": false, "camera_calibrated": false,
        "oem_dsp_algorithms": "not_observable_from_pipewire_definitions_are_not_runtime_evidence",
        "capture_streams": [], "processing": {}});
    let unverified = json!({"enabled":false,"supported":false,"reason":"no_verified_processing_path"});
    for effect in EFFECTS.iter().copied().chain(["occlusion"]) { result["processing"][effect] = unverified.clone(); }
    result
}

fn layout() -> Value {
    let path = Path::new("/usr/share/senemos/uke/audio/microphone-layout.json");
    let data = state::read_bounded(path, 32_768).ok().and_then(|bytes| parse(&bytes).ok()).unwrap_or(Value::Null);
    let document = &data["microphones"];
    let valid = document.as_array().is_some_and(|mics| mics.len() == graph::MICROPHONES.len()
        && mics.iter().zip(graph::MICROPHONES).enumerate().all(|(index, (entry, id))|
            entry["id"] == *id && entry["pcm_index"] == index as u64));
    if valid { document.clone() } else { json!([]) }
}

fn snapshot() -> Result<Value, String> {
    let mut result = base(login::active_local_wayland_session());
    if result["local_session"] == false {
        result["reason"] = json!("requires_one_active_local_wayland_session");
        return Ok(result);
    }
    let (status, data) = process::report(&mut Command::new("/usr/bin/pw-dump"), Duration::from_secs(5), 4 * 1024 * 1024);
    if status != 0 {
        result["reason"] = json!("pipewire_unavailable");
        return Ok(result);
    }
    let objects = parse(&data)?;
    let objects = objects.as_array().filter(|objects| objects.len() <= 8192).ok_or("Invalid PipeWire object list")?;
    let mut arrays = 0;
    let mut internal = Vec::new();
    for object in objects {
        match object["type"].as_str() {
            Some("PipeWire:Interface:Node") => {
                let properties = graph::props(object);
                if admitted_array(properties)? {
                    arrays += 1;
                    result["source_id"] = object["id"].clone();
                    result["source_name"] = properties["node.name"].clone();
                    result["components"] = properties["alsa.components"].clone();
                    result["capture_state"] = object["info"]["state"].clone();
                }
                if graph::yes(&properties["uke.microphone.internal"]) { internal.push(object); }
            }
            Some("PipeWire:Interface:Metadata") => {
                let name = &object["props"]["metadata.name"];
                if let Some(metadata) = object["metadata"].as_array() {
                    for entry in metadata.iter().filter(|entry| entry["subject"] == 0) {
                        match (name.as_str(), entry["key"].as_str()) {
                            (Some("schema-sm-settings"), Some(SELECTION)) => result["policy_available"] = json!(true),
                            (Some("schema-sm-settings"), Some(PROCESSING)) => result["processing_policy_available"] = json!(true),
                            (Some("sm-settings"), Some(SELECTION)) if entry["value"].is_string() => result["selection"] = entry["value"].clone(),
                            (Some("sm-settings"), Some(PROCESSING)) if entry["value"].is_string() => result["processing_profile"] = entry["value"].clone(),
                            (Some("sm-settings"), Some(AGC)) => result["agc_requested"] = json!(graph::yes(&entry["value"])),
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let supported = arrays == 1 && result["policy_available"] == true;
    result["supported"] = json!(supported);
    result["reason"] = json!(match (arrays, supported) {
        (0, _) => "no_qualified_v4_array",
        (1, true) => "qualified_policy",
        (1, false) => "policy_not_loaded",
        _ => "ambiguous_array",
    });

    let topology = graph::Snapshot::new(objects)?;
    let raw = if arrays == 1 { result["source_id"].as_u64().map(|id| id as u32).unwrap_or(0) } else { 0 };
    result["capture_streams"] = topology.streams(raw);
    let backend = microphone_engine::available();
    result["processing_backend_available"] = json!(backend);
    let mut paths = Vec::new();
    for object in internal {
        let props = graph::props(object);
        if props["uke.microphone.stage"] != "source" { continue; }
        if supported && props["uke.microphone.id"] == result["selection"] && props["uke.microphone.processing"] == "none" {
            result["ready"] = json!(true);
        }
        if props["uke.microphone.processing"] == "webrtc" {
            paths.push(topology.source(object["id"].as_u64().map(|id| id as u32).unwrap_or(0), raw));
        }
    }
    let available = supported && backend && result["processing_policy_available"] == true;
    for effect in EFFECTS.iter().copied() {
        let requested = available && matches!(result["processing_profile"].as_str(), Some("calls" | "all"))
            && (effect != "agc" || result["agc_requested"] == true);
        let enabled = paths.iter().any(|path| path["physical_route_verified"] == true && path["state"] == "running"
            && path["effects_configured"].as_str().is_some_and(|effects| effects.split(',').any(|item| item == effect))
            && (effect != "aec" || path["aec_reference_running"] == true));
        let reason = if available { "webrtc_graph_inspection_required_for_active_route" }
            else { "processing_policy_or_backend_unavailable" };
        result["processing"][effect] = json!({"enabled":enabled,"supported":available,"requested":requested,
            "reason":reason,"acoustic_acceptance":"not_measured"});
    }
    if result["selection"] == "auto" { result["ready"] = json!(supported); }
    result["processing_paths"] = json!(paths);
    result["microphones"] = layout();
    Ok(result)
}

fn save(setting: &str, value: Value, error: &str) -> Result<(), String> {
    let mut command = Command::new("/usr/bin/wpctl");
    command.args(["settings", "--save", setting]).arg(value.to_string());
    if process::report(&mut command, Duration::from_secs(5), 65_536).0 != 0 {
        return Err(error.into());
    }
    Ok(())
}

pub fn command(args: &[OsString]) -> Result<(u8, Value), (u8, String)> {
    let usage = |message: &str| (64, message.into());
    let failed = |message: String| (1, message);
    match args {
        [operation] if matches!(operation.to_str(), Some("status" | "list" | "streams")) => {}
        [operation, selection] if operation == "select" => {
            let selection = selection.to_str().filter(|selection| *selection == "auto" || graph::MICROPHONES.contains(selection))
                .ok_or_else(|| usage("expected auto|uke-amic1|uke-amic3|uke-amic4|uke-amic5"))?;
            let status = snapshot().map_err(failed)?;
            if status["local_session"] != true || status["policy_available"] != true
                || (selection != "auto" && status["supported"] != true)
            {
                return Err(failed(format!("Microphone selection unavailable: {}", status["reason"].as_str().unwrap_or(""))));
            }
            save(SELECTION, json!(selection), "WirePlumber refused the microphone preference").map_err(failed)?;
            let mut result = snapshot().map_err(failed)?;
            result["requested_selection"] = json!(selection);
            result["applies_to"] = json!("new_streams_existing_recordings_are_preserved");
            return Ok((0, result));
        }
        [operation, command] if operation == "processing" && command == "status" => {}
        [operation, command] if operation == "processing" && command == "verify" => {
            let result = microphone_engine::verify().map_err(failed)?;
            return Ok((u8::from(result["runnable"] != true), result));
        }
        [operation, command, profile] if operation == "processing" && command == "select" => {
            let profile = profile.to_str().filter(|profile| matches!(*profile, "off" | "calls" | "all"))
                .ok_or_else(|| usage("expected processing select off|calls|all"))?;
            let current = snapshot().map_err(failed)?;
            if current["local_session"] != true || current["processing_policy_available"] != true
                || (profile != "off" && current["processing"]["aec"]["supported"] != true)
            {
                return Err(failed("Speech processing policy or WebRTC backend unavailable".into()));
            }
            if profile != "off" && microphone_engine::verify().map_err(failed)?["runnable"] != true {
                return Err(failed("WebRTC failed its synthetic runtime verification".into()));
            }
            save(PROCESSING, json!(profile), "WirePlumber refused the speech processing preference").map_err(failed)?;
            let mut result = snapshot().map_err(failed)?;
            result["applies_to"] = json!("new_streams_existing_recordings_are_preserved");
            return Ok((0, result));
        }
        [operation, command, choice] if operation == "processing" && command == "agc" => {
            let enabled = match choice.to_str() {
                Some("on") => true,
                Some("off") => false,
                _ => return Err(usage("expected processing agc off|on")),
            };
            let current = snapshot().map_err(failed)?;
            if current["local_session"] != true || current["processing"]["agc"]["supported"] != true {
                return Err(failed("Speech processing policy or WebRTC backend unavailable".into()));
            }
            save(AGC, json!(enabled), "WirePlumber refused the digital AGC preference").map_err(failed)?;
        }
        [operation, ..] if matches!(operation.to_str(), Some("processing" | "profile")) => {
            return Err(failed("Unsupported processing option; beamforming and automatic acoustic profiles remain unavailable".into()));
        }
        _ => return Err(usage("expected microphone status|list|streams|select ID|processing status|processing select off|calls|all|processing agc off|on")),
    }
    snapshot().map(|status| (0, status)).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_only_the_qualified_four_channel_provider() {
        let mut provider = json!({"media.class":"Audio/Source","device.api":"alsa","audio.channels":4,
            "alsa.components":"mic:uke-4ch-v4 kernel:7.3.6-39-unstable","alsa.card_name":"POCO-Pad-X1",
            "audio.position":"[\"AUX0\",\"AUX1\",\"AUX2\",\"AUX3\"]"});
        assert!(admitted_array(&provider).unwrap());
        provider["alsa.components"] = json!("mic:uke-4ch-v4 kernel:7.3.6-39-unstable extra");
        assert!(!admitted_array(&provider).unwrap());
        assert!(!kernel_marker("mic:uke-4ch-v4 kernel:7.3-39"));
        let state = base(false);
        assert_eq!(state["processing"]["agc"]["supported"], false);
        assert_eq!(state["orientation_calibrated"], false);
    }
}
