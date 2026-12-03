// SPDX-License-Identifier: MIT

use regex::RegexSetBuilder;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::{c_char, CStr};

const MAX_QUERY: usize = 2 * 1024 * 1024;

fn action_area(id: &[u8], category: &[u8], maintenance: bool) -> i32 {
    if matches!(id, b"boot.set-slot" | b"boot.slot-preview" | b"overview.workload")
        || category == b"sensors"
    {
        9
    } else if category == b"updates" || id == b"overview.recovery" {
        6
    } else if maintenance || matches!(category, b"recovery" | b"developer") {
        8
    } else if matches!(category, b"battery" | b"charge" | b"wake") {
        1
    } else if matches!(category, b"display" | b"desktop" | b"lights") {
        2
    } else if matches!(category, b"usb" | b"network") || id.starts_with(b"nfc.") || id == b"overview.nfc" {
        3
    } else if matches!(id, b"overview.camera" | b"hardware.status" | b"firmware.status" | b"overview.hardware") {
        6
    } else {
        match category {
            b"media" => 4,
            b"storage" => 5,
            b"diagnostics" => 7,
            _ if matches!(id, b"status" | b"overview.all") => 0,
            _ => 6,
        }
    }
}

/// # Safety
/// Both pointers refer to readable NUL-terminated strings for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_area(
    id: *const c_char,
    category: *const c_char,
    maintenance: bool,
) -> i32 {
    if id.is_null() || category.is_null() {
        return 6;
    }
    let id = unsafe { CStr::from_ptr(id) };
    let category = unsafe { CStr::from_ptr(category) };
    action_area(id.to_bytes(), category.to_bytes(), maintenance)
}

fn allows_effect(kind: &str, effect: &str) -> bool {
    match kind {
        "read" => effect == "read",
        "change" => matches!(effect, "device" | "packages"),
        "files" => matches!(effect, "local_file" | "publish"),
        "maintenance" => effect == "maintenance",
        _ => true,
    }
}

fn select(actions: &[Value], request: &Value) -> Option<Value> {
    let query = request["query"].as_str()?;
    let mut words: Vec<_> = query.split_whitespace().map(regex::escape).collect();
    words.sort_unstable();
    words.dedup();
    let matches = RegexSetBuilder::new(&words).case_insensitive(true).build().ok()?;
    let kind = request["kind"].as_str().unwrap_or_default();
    let area = request["area"].as_i64().filter(|area| *area >= 0);
    let grouped = request["grouped"] == true;
    let mut found = Vec::new();
    let mut groups = BTreeMap::<i32, Vec<&str>>::new();
    for action in actions {
        let id = action["id"].as_str()?;
        let category = action["category"].as_str()?;
        let effect = action["effect"].as_str()?;
        let section = action_area(id.as_bytes(), category.as_bytes(), effect == "maintenance");
        if area.is_some_and(|area| area != i64::from(section)) || !allows_effect(kind, effect) {
            continue;
        }
        if !words.is_empty() {
            let haystack = [id, action["title"]["en"].as_str()?, action["title"]["tr"].as_str()?,
                action["description"]["en"].as_str()?, action["description"]["tr"].as_str()?,
                request["labels"][id].as_str().unwrap_or_default()].join(" ");
            if matches.matches(&haystack).iter().count() != words.len() {
                continue;
            }
        }
        if grouped {
            groups.entry(section).or_default().push(id);
        } else {
            found.push(id);
        }
    }
    Some(if grouped {
        Value::Array(groups.into_iter().map(|(area, actions)| json!({"area":area, "actions":actions})).collect())
    } else {
        json!(found)
    })
}

fn actions() -> Option<&'static [Value]> {
    let catalog = crate::client::catalog_document().ok()?;
    catalog["actions"].as_array().map(Vec::as_slice)
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_navigate(document: *const u8, length: usize) -> *mut c_char {
    let selected = if document.is_null() || length > MAX_QUERY {
        None
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(document, length) };
        serde_json::from_slice(bytes).ok().and_then(|request| select(actions()?, &request))
    };
    crate::client::text(selected.map_or_else(|| "[]".into(), |selected| selected.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn special_actions_keep_their_settings_sections() {
        assert_eq!(action_area(b"boot.set-slot", b"recovery", true), 9);
        assert_eq!(action_area(b"overview.recovery", b"recovery", true), 6);
        assert_eq!(action_area(b"overview.workload", b"storage", false), 9);
        assert_eq!(action_area(b"display.diagnostic", b"display", true), 8);
        assert_eq!(action_area(b"overview.camera", b"media", false), 6);
        assert_eq!(action_area(b"nfc.status", b"overview", false), 3);
        assert_eq!(action_area(b"status", b"overview", false), 0);
    }

    #[test]
    fn filters_bilingual_catalog_terms_and_grouped_effects() {
        let actions = actions().unwrap();
        let found = select(actions, &json!({"query":"BATTERY status\tstatus"})).unwrap();
        assert!(found.as_array().unwrap().iter().any(|id| id == "battery.status"));
        let found = select(actions, &json!({"query":"ŞARJ", "area":1, "kind":"change", "grouped":true})).unwrap();
        let group = &found[0];
        assert_eq!(group["area"], 1);
        assert!(group["actions"].as_array().unwrap().iter().any(|id| id == "charge.limit"));
        assert!(group["actions"].as_array().unwrap().iter().all(|id| id != "charge.status"));
        let labels = json!({"boot.set-slot":"Localized-only label"});
        let found = select(actions, &json!({"query":"localized-only", "labels":labels})).unwrap();
        assert_eq!(found, json!(["boot.set-slot"]));
        assert_eq!(select(actions, &json!({"query":"", "area":999, "grouped":true})), Some(json!([])));
    }
}
