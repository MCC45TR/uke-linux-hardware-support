// SPDX-License-Identifier: MIT

use regex::RegexSetBuilder;
use serde_json::{json, Value};
use std::ffi::c_char;
use std::ptr;

const MAX_CONTEXT: usize = 2 * 1024 * 1024;

fn canonical(id: &str) -> &str {
    match id {
        "battery" | "health" | "charger" | "sleep" => "charging",
        "external" | "serial" => "usb",
        "display-expert" => "display",
        _ => id,
    }
}

fn aliases(id: &str) -> &'static str {
    match id {
        "battery" => "pil batarya güç geçmiş",
        "charging" => "pil batarya güç geçmiş sağlık şarj sınır politika uyku",
        "health" => "sağlık döngü kapasite",
        "kernel" => "çekirdek slot açılış",
        "updates" => "güncelleme yazılım kanal",
        "storage" => "depolama alan",
        "memory" => "bellek ram",
        "flashlight" => "fener ışık",
        "sound" => "ses mikrofon",
        "display" => "ekran parlaklık döndürme",
        _ => "",
    }
}

fn filter(input: &Value, actions: &[Value]) -> Option<Value> {
    let mut words: Vec<_> = input["search"].as_str().unwrap_or_default()
        .split_whitespace().map(regex::escape).collect();
    words.sort_unstable();
    words.dedup();
    let matches = RegexSetBuilder::new(&words).case_insensitive(true).build().ok()?;
    let area = input["area"].as_i64().filter(|&area| area >= 0);
    let mut ids = Vec::new();
    for topic in input["topics"].as_array()? {
        let id = topic["id"].as_str()?;
        if area.is_some_and(|area| topic["area"].as_i64() != Some(area) || id == "changelog") {
            continue;
        }
        if !words.is_empty() {
            let mut candidates = vec![id, topic["title"].as_str().unwrap_or_default(),
                topic["subtitle"].as_str().unwrap_or_default(), aliases(id)];
            for id in topic["actions"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if let Some(action) = actions.iter().find(|action| action["id"] == id) {
                    candidates.push(id);
                    for field in ["title", "description"] {
                        for locale in ["en", "tr"] {
                            candidates.push(action[field][locale].as_str().unwrap_or_default());
                        }
                    }
                }
            }
            if matches.matches(&candidates.join(" ")).iter().count() != words.len() {
                continue;
            }
        }
        ids.push(id);
    }
    Some(json!({"ids":ids}))
}

fn admission(context: &Value) -> Value {
    let ready = context["busy"] != true && context["failed"] != true;
    match context["id"].as_str() {
        Some("charging") => {
            let status = &context["observation"]["admission"];
            let admitted = ["threshold_admission_ready", "automatic_admission_ready", "standard_client_admission_ready"]
                .into_iter().any(|field| status[field] == true);
            let reason = if status["reason"] == "control_profile_unqualified" {
                "charging-unqualified"
            } else {
                "charging-unavailable"
            };
            json!({"canApply":ready && admitted,"reason":reason})
        }
        Some("kernel") => json!({"canApply":ready && context["observation"]["complete"] == true,"reason":"boot-metadata"}),
        _ => json!({"canApply":true}),
    }
}

fn route(input: &Value) -> Option<Value> {
    match input["operation"].as_str()? {
        "canonical" => Some(json!({"id":canonical(input["id"].as_str()?)})),
        "admission" => Some(admission(input)),
        "filter" => {
            let actions = crate::client::catalog_document().ok()?["actions"].as_array()?;
            filter(input, actions)
        }
        _ => None,
    }
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_topics(document: *const u8, length: usize) -> *mut c_char {
    if document.is_null() || length > MAX_CONTEXT {
        return ptr::null_mut();
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(document, length) }).ok()
        .and_then(|input| route(&input)).map_or(ptr::null_mut(), |value| crate::client::text(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_localized_topics_and_shared_action_terms_in_their_original_order() {
        let actions = [json!({"id":"battery.status","title":{"en":"Battery","tr":"Pil"},
            "description":{"tr":"Sıcaklık"}})];
        let mut query = json!({"area":6,"search":"pil sıcaklık","topics":[
            {"id":"about","title":"Cihaz","area":6,"actions":["battery.status"]},
            {"id":"changelog","title":"PİL sıcaklık","area":6},
            {"id":"charging","title":"Charging","area":1,"actions":["battery.status"]},
        ]});
        assert_eq!(filter(&query, &actions).unwrap()["ids"], json!(["about"]));
        query["area"] = (-1).into();
        query["search"] = "".into();
        assert_eq!(filter(&query, &actions).unwrap()["ids"], json!(["about","changelog","charging"]));
        assert_eq!(canonical("charger"), "charging");
        assert_eq!(canonical("display-expert"), "display");
    }

    #[test]
    fn keeps_charging_and_boot_admission_tied_to_current_provider_data() {
        let mut context = json!({"id":"charging","observation":{"admission":{"threshold_admission_ready":true}}});
        assert_eq!(admission(&context)["canApply"], true);
        context["busy"] = true.into();
        assert_eq!(admission(&context)["canApply"], false);
        context = json!({"id":"kernel","observation":{"complete":true},"failed":true});
        assert_eq!(admission(&context)["canApply"], false);
        context["failed"] = false.into();
        assert_eq!(admission(&context)["canApply"], true);
    }
}
