// SPDX-License-Identifier: MIT

use crate::{drm, sysfs::Sysfs};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::path::Path;

use super::{compression_status, profiles};

const MIXERS: u64 = 4;
const MIXER_WIDTH: u64 = 2560;
const OPTIONS_PER_OUTPUT: usize = 4;

fn mixers(width: u64, internal: bool) -> u64 {
    if internal { 2 } else { width.div_ceil(MIXER_WIDTH) }
}

fn link_capacity(profile: &Value) -> Option<u64> {
    let link = if profile["observed_mst_link"].is_object() {
        &profile["observed_mst_link"]
    } else {
        &profile["observed_link"]
    };
    let lanes @ (1 | 2 | 4) = link["lanes"].as_u64()? else { return None };
    let rate @ (162_000 | 270_000 | 540_000 | 810_000) = link["rate_khz"].as_u64()? else {
        return None;
    };
    Some(lanes * rate * 8)
}

fn refresh_millihertz(mode: &Value) -> Option<u64> {
    let clock = mode["pixel_clock_khz"].as_u64()?;
    let pixels = mode["htotal"].as_u64()?.checked_mul(mode["vtotal"].as_u64()?)?;
    clock.checked_mul(1_000_000)?.checked_div(pixels)
}

fn card_options(card: &Value, profile: &Value, dsc: &Value, bpc: u64) -> Value {
    let Some(all) = card["connectors"].as_array() else { return Value::Null };
    let connected: Vec<_> = all.iter().filter(|output| output["connected"] == true).collect();
    let capacity = link_capacity(profile);
    let dsc_policy = dsc["policy"].as_str();
    let outputs: Vec<_> = connected.iter().map(|&target| {
        let internal = target["kind"] == "DSI";
        // Hold other active outputs at their current timing. The kernel still owns
        // the exact mixer pairing, DSC engines and MST payload slot allocation.
        let others: Vec<_> = connected.iter().copied()
            .filter(|output| output["connector_id"] != target["connector_id"])
            .filter(|output| output["active_mode"].is_object()).collect();
        let mixer_baseline: u64 = others.iter().map(|output| {
            mixers(output["active_mode"]["width"].as_u64().unwrap_or(0), output["kind"] == "DSI")
        }).sum();
        let stream_baseline = others.iter().filter(|output| output["kind"] == "DisplayPort").count();
        let dp_clock_baseline = others.iter().filter(|output| output["kind"] == "DisplayPort")
            .try_fold(0_u64, |total, output| {
                let clock = output["active_mode"]["pixel_clock_khz"].as_u64().filter(|&clock| clock > 0)?;
                total.checked_add(clock)
            });

        let mut modes: Vec<_> = target["cached_modes"].as_array().into_iter().flatten()
            .filter_map(|mode| {
                let width = mode["width"].as_u64()?;
                let height = mode["height"].as_u64()?;
                let clock = mode["pixel_clock_khz"].as_u64()?;
                let refresh = refresh_millihertz(mode)?;
                if width == 0 || height == 0 || clock == 0 || refresh == 0 || mode["interlaced"] != false {
                    return None;
                }
                Some((mode, width, height, clock, refresh))
            }).collect();
        modes.sort_by_key(|(_, width, height, _, refresh)| Reverse((*width * *height, *refresh)));

        let mut options = Vec::new();
        let mut rejected = Vec::new();
        let mut needs_link_data = Vec::new();
        for (mode, width, height, clock, refresh) in modes {
            let min_mixers = mixer_baseline + mixers(width, internal);
            let dp_streams = stream_baseline + if internal { 0 } else { 1 };
            let demand = dp_clock_baseline.and_then(|baseline| {
                baseline.checked_add(if internal { 0 } else { clock })?.checked_mul(bpc * 3)
            });
            let reason = if width > 2 * MIXER_WIDTH {
                "mode_width_exceeds_two_mixers"
            } else if min_mixers > MIXERS {
                "mixer_budget_exceeded"
            } else if !internal && target["requested_max_bpc"].as_u64().is_some_and(|max| bpc > max) {
                "requested_depth_exceeds_connector_limit"
            } else if dp_streams > 1 && profile["mst"]["driver_available"] == false {
                "driver_mst_unavailable"
            } else if dp_streams > 1 && profile["mst"]["sink_capable"] == false {
                "sink_mst_unavailable"
            } else if profile["mst"]["max_streams"].as_u64().is_some_and(|max| dp_streams as u64 > max) {
                "mst_stream_budget_exceeded"
            } else if demand.is_none() {
                "active_stream_timing_unavailable"
            } else if (dp_streams > 1 && profile["mst"]["sink_capable"].is_null())
                || (dp_streams > 0 && capacity.is_none())
            {
                "link_budget_unavailable"
            } else if capacity.zip(demand).is_some_and(|(max, demand)| demand >= max) {
                match dsc_policy {
                    Some("auto" | "on") => "requires_dsc_negotiation",
                    Some("off") => "uncompressed_link_budget_exceeded",
                    _ => "dsc_policy_unavailable",
                }
            } else {
                "within_known_budgets"
            };
            let destination = match reason {
                "within_known_budgets" => &mut options,
                "link_budget_unavailable" | "active_stream_timing_unavailable" | "dsc_policy_unavailable"
                    | "requires_dsc_negotiation" => &mut needs_link_data,
                _ => &mut rejected,
            };
            if destination.len() < OPTIONS_PER_OUTPUT {
                destination.push(json!({"width":width, "height":height, "refresh_millihertz":refresh,
                    "pixel_clock_khz":clock, "preferred":mode["preferred"],
                    "minimum_mixers":min_mixers, "uncompressed_dp_kbps":demand, "reason":reason}));
            }
        }
        json!({"id":target["connector_id"], "kind":target["kind"], "reference_active_mode":target["active_mode"],
            "options":options, "requires_link_information_or_dsc":needs_link_data, "rejected":rejected})
    }).collect();
    json!({"card":card["card_index"], "outputs":outputs})
}

pub fn snapshot(bpc: u64) -> Result<Value, String> {
    if !matches!(bpc, 8 | 10) { return Err("Choose RGB 8 or 10 bits per component".into()); }
    let sysfs = Sysfs::new(Path::new("/"))?;
    let compatible = sysfs.attribute_bytes(&sysfs.root().join("sys/firmware/devicetree/base/compatible"))?
        .unwrap_or_default();
    if !compatible.split(|value| *value == 0).any(|value| value == b"xiaomi,uke") {
        return Err("The Cliffs display budget is available on POCO Pad X1".into());
    }
    let profile = profiles(sysfs.root())?;
    let dsc = compression_status(sysfs.root())?;
    let cards = drm::usb_kms_snapshot(Path::new("/dev/dri"), |_| Ok(()))?;
    if cards.is_empty() { return Err("The MSM DRM card could not be read".into()); }
    let planned: Vec<_> = cards.iter().map(|card| card_options(card, &profile, &dsc, bpc)).collect();
    Ok(json!({"schema":"org.uke.control.display.plan.v1", "rgb_bpc":bpc, "layer_mixers":MIXERS,
        "mixer_width":MIXER_WIDTH, "dp_payload_kbps":link_capacity(&profile),
        "mst":profile["mst"], "dsc_policy":dsc["policy"], "cards":planned, "kms_test_only":false}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_mixer_pressure_and_lower_mode_alternative() {
        let mode = |width, clock| json!({"width":width,"height":1080,"pixel_clock_khz":clock,
            "htotal":4000,"vtotal":1100,"interlaced":false,"preferred":true});
        let card = json!({"connectors":[
            {"connector_id":1,"kind":"DSI","connected":true,"active_mode":{"width":3200}},
            {"connector_id":2,"kind":"DisplayPort","connected":true,"cached_modes":[mode(3840, 594000), mode(1920, 148500)]},
            {"connector_id":3,"kind":"DisplayPort","connected":true,"active_mode":{"width":1920,"pixel_clock_khz":148500}}
        ]});
        let profile = json!({"observed_link":{"lanes":2,"rate_khz":810000},
            "mst":{"sink_capable":true,"max_streams":2}});
        let report = card_options(&card, &profile, &json!({"policy":"auto"}), 8);
        let output = &report["outputs"][1];
        assert_eq!(output["rejected"][0]["reason"], "mixer_budget_exceeded");
        assert_eq!(output["options"][0]["width"], 1920);
        assert_eq!(output["options"][0]["minimum_mixers"], 4);
        let report = card_options(&card, &json!({}), &json!({}), 8);
        assert_eq!(report["outputs"][1]["requires_link_information_or_dsc"][0]["reason"], "link_budget_unavailable");
    }

    #[test]
    fn explains_mst_transport_and_incomplete_stream_state() {
        let card = json!({"connectors":[
            {"connector_id":1,"kind":"DisplayPort","connected":true,"active_mode":{"width":1920,"pixel_clock_khz":148500}},
            {"connector_id":2,"kind":"DisplayPort","connected":true,"cached_modes":[
                {"width":3840,"height":2160,"pixel_clock_khz":594000,"htotal":4400,"vtotal":2250,"interlaced":false},
                {"width":1920,"height":1080,"pixel_clock_khz":148500,"htotal":2200,"vtotal":1125,"interlaced":false}
            ]}
        ]});
        let profile = json!({"observed_mst_link":{"lanes":2,"rate_khz":810000,"bpp":null,"mst_active":true},
            "mst":{"driver_available":true,"sink_capable":true,"max_streams":2}});
        let output = |card: &Value, profile: &Value, dsc| card_options(card, profile, &dsc, 8)["outputs"][1].clone();
        let planned = output(&card, &profile, json!({"policy":"auto"}));
        assert_eq!(planned["options"][0]["uncompressed_dp_kbps"], 7_128_000);
        let large = &planned["requires_link_information_or_dsc"][0];
        assert_eq!(large["reason"], "requires_dsc_negotiation");
        assert_eq!(large["uncompressed_dp_kbps"], 17_820_000);
        assert_eq!(output(&card, &profile, json!({"policy":"off"}))["rejected"][0]["reason"],
            "uncompressed_link_budget_exceeded");
        assert_eq!(output(&card, &profile, json!({}))["requires_link_information_or_dsc"][0]["reason"],
            "dsc_policy_unavailable");

        let mut incomplete = card.clone();
        incomplete["connectors"][0]["active_mode"]["pixel_clock_khz"] = Value::Null;
        let planned = output(&incomplete, &profile, json!({"policy":"auto"}));
        assert!(planned["options"].as_array().unwrap().is_empty());
        assert!(planned["requires_link_information_or_dsc"][0]["uncompressed_dp_kbps"].is_null());
        assert_eq!(planned["requires_link_information_or_dsc"][0]["reason"], "active_stream_timing_unavailable");

        let mut unavailable = profile.clone();
        unavailable["mst"]["driver_available"] = Value::Bool(false);
        assert_eq!(output(&card, &unavailable, json!({}))["rejected"][0]["reason"], "driver_mst_unavailable");
    }
}
