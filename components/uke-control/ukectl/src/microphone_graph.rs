// SPDX-License-Identifier: MIT

use crate::state;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub const MICROPHONES: &[&str; 4] = &["uke-amic1", "uke-amic3", "uke-amic4", "uke-amic5"];

fn number(value: &Value) -> u32 {
    value.as_u64().or_else(|| value.as_str().and_then(|text| state::decimal(text).ok()))
        .and_then(|value| value.try_into().ok()).unwrap_or_default()
}

pub fn props(object: &Value) -> &Value { &object["info"]["props"] }

fn text(value: &Value) -> String {
    value.as_str().filter(|value| value.len() <= 160).map(|value|
        value.chars().map(|c| if c < ' ' { ' ' } else { c }).collect()).unwrap_or_default()
}

pub fn yes(value: &Value) -> bool { value == true || value == "true" }

fn physical(channel: &str) -> Option<&'static str> {
    match channel {
        "AUX0" => Some(MICROPHONES[0]),
        "AUX1" => Some(MICROPHONES[1]),
        "AUX2" => Some(MICROPHONES[2]),
        "AUX3" => Some(MICROPHONES[3]),
        _ => None,
    }
}

#[derive(Default)]
struct PathStages {
    capture: Option<u32>,
    reference: Option<u32>,
    ambiguous: bool,
}

pub struct Snapshot<'a> {
    nodes: BTreeMap<u32, &'a Value>,
    ports: BTreeMap<u32, &'a Value>,
    incoming: BTreeMap<u32, Vec<&'a Value>>,
    stages: BTreeMap<String, PathStages>,
}

impl<'a> Snapshot<'a> {
    pub fn new(objects: &'a [Value]) -> Result<Self, String> {
        if objects.len() > 8192 { return Err("Invalid audio graph snapshot".into()); }
        let mut ids = BTreeSet::new();
        let mut nodes = BTreeMap::new();
        let mut ports = BTreeMap::new();
        let mut links = Vec::new();
        let mut stages: BTreeMap<_, PathStages> = BTreeMap::new();
        for object in objects {
            let id = object["id"].as_u64().and_then(|id| u32::try_from(id).ok()).ok_or("Ambiguous audio graph object identity")?;
            if !ids.insert(id) { return Err("Ambiguous audio graph object identity".into()); }
            match object["type"].as_str() {
                Some("PipeWire:Interface:Node") => {
                    nodes.insert(id, object);
                    let p = props(object);
                    let path = text(&p["uke.microphone.path"]);
                    let stage = p["uke.microphone.stage"].as_str();
                    if !path.is_empty() && matches!(stage, Some("capture" | "reference")) {
                        let stages = stages.entry(path).or_default();
                        let previous = if stage == Some("capture") { stages.capture.replace(id) } else { stages.reference.replace(id) };
                        stages.ambiguous |= previous.is_some();
                    }
                }
                Some("PipeWire:Interface:Port") => { ports.insert(id, object); }
                Some("PipeWire:Interface:Link") => links.push(object),
                _ => {}
            }
        }
        let mut incoming: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for link in links {
            let info = &link["info"];
            let source = ports.get(&number(&info["output-port-id"]));
            let target = ports.get(&number(&info["input-port-id"]));
            if let (Some(source), Some(target)) = (source, target) {
                let output_node = number(&info["output-node-id"]);
                let input_node = number(&info["input-node-id"]);
                if number(&props(source)["node.id"]) == output_node && number(&props(target)["node.id"]) == input_node {
                    incoming.entry(input_node).or_default().push(link);
                }
            }
        }
        Ok(Self { nodes, ports, incoming, stages })
    }

    fn inputs(&self, node: u32) -> &[&Value] {
        self.incoming.get(&node).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn source(&self, id: u32, raw: u32) -> Value {
        let Some(object) = self.nodes.get(&id) else { return json!({"kind":"unknown"}) };
        let p = props(object);
        let mut result = json!({"node_id":id, "node_name":text(&p["node.name"]), "state":object["info"]["state"]});
        if id == raw && raw != 0 {
            result["kind"] = json!("raw_array");
            return result;
        }
        let path = text(&p["uke.microphone.path"]);
        if path.is_empty() || !yes(&p["uke.microphone.internal"]) {
            result["kind"] = json!("external_or_unverified_source");
            return result;
        }
        let engine = text(&p["uke.microphone.processing"]);
        let expected = text(&p["uke.microphone.id"]);
        result["kind"] = json!(if engine == "webrtc" { "speech" } else { "selected_channel" });
        result["claimed_microphone"] = json!(expected);
        let mut microphones = BTreeSet::new();
        let mut verified = false;
        let mut linked = false;
        let mut running = false;
        if let Some(stages) = self.stages.get(&path).filter(|stages| !stages.ambiguous) {
            if let Some(capture) = stages.capture.filter(|&id| id != 0) {
                let links = self.inputs(capture);
                for link in links {
                    let info = &link["info"];
                    if number(&info["output-node-id"]) != raw { continue; }
                    let port = self.ports[&number(&info["output-port-id"])];
                    if let Some(mic) = props(port)["audio.channel"].as_str().and_then(physical) { microphones.insert(mic); }
                }
                verified = links.len() == 1 && microphones.len() == 1 && microphones.contains(expected.as_str());
            }
            if let Some(reference) = stages.reference.filter(|&id| id != 0) {
                for link in self.inputs(reference) {
                    let info = &link["info"];
                    if self.nodes.get(&number(&info["output-node-id"])).is_some_and(|sink| props(sink)["media.class"] == "Audio/Sink") {
                        linked = true;
                        running |= info["state"] == "active";
                    }
                }
            }
        }
        result["physical_microphones"] = json!(microphones);
        result["physical_route_verified"] = json!(verified);
        result["aec_reference_linked"] = json!(linked);
        result["aec_reference_running"] = json!(running);
        result["engine_requested"] = json!(engine);
        result["effects_configured"] = json!(text(&p["uke.microphone.effects"]));
        result["acoustic_acceptance"] = json!("not_measured");
        result
    }

    pub fn streams(&self, raw: u32) -> Value {
        let mut result = Vec::new();
        for (&id, object) in &self.nodes {
            let p = props(object);
            if p["media.class"] != "Stream/Input/Audio" || yes(&p["uke.microphone.internal"]) { continue; }
            let mut routes = Vec::new();
            for link in self.inputs(id) {
                let info = &link["info"];
                let source = number(&info["output-node-id"]);
                let mut route = self.source(source, raw);
                let port = self.ports[&number(&info["output-port-id"])];
                let input = self.ports[&number(&info["input-port-id"])];
                let channel = text(&props(port)["audio.channel"]);
                if source == raw && raw != 0 {
                    if let Some(microphone) = physical(&channel) {
                        route["physical_microphones"] = json!([microphone]);
                        route["physical_route_verified"] = json!(true);
                    }
                }
                route["source_channel"] = json!(channel);
                route["application_channel"] = json!(text(&props(input)["audio.channel"]));
                route["link_state"] = info["state"].clone();
                routes.push(route);
            }
            let status = if routes.is_empty() { "not_linked_or_not_observable" } else { "linked" };
            result.push(json!({"node_id":id, "application":text(&p["application.name"]), "state":object["info"]["state"],
                "requested_channels":number(&p["audio.channels"]), "application_internal_processing":"not_observable",
                "routes":routes, "route_status":status}));
        }
        json!(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_actual_port_ownership_before_attributing_physical_microphones() {
        let node = |id, name| json!({"type":"PipeWire:Interface:Node", "id":id, "info":{"state":"running","props":{"media.class":name}}});
        let port = |id, owner, channel| json!({"type":"PipeWire:Interface:Port","id":id,"info":{"props":{"node.id":owner,"audio.channel":channel}}});
        let mut objects = vec![node(1, "Audio/Source"), node(2, "Stream/Input/Audio"), port(3, 1, "AUX2"), port(4, 2, "MONO"),
            json!({"type":"PipeWire:Interface:Link", "id":5, "info":{"output-node-id":1,"input-node-id":2,"output-port-id":3,"input-port-id":4,"state":"active"}})];
        let graph = Snapshot::new(&objects).unwrap();
        let streams = graph.streams(1);
        assert_eq!(streams[0]["routes"][0]["physical_microphones"], json!(["uke-amic4"]));
        assert_eq!(streams[0]["routes"][0]["physical_route_verified"], true);
        objects[2]["info"]["props"]["node.id"] = json!(2);
        assert_eq!(Snapshot::new(&objects).unwrap().streams(1)[0]["routes"], json!([]));
        objects.push(node(1, "Audio/Source"));
        assert!(Snapshot::new(&objects).is_err());
    }
}
