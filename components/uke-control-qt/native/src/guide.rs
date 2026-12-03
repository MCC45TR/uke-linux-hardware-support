// SPDX-License-Identifier: MIT

use serde_json::{json, Map, Value};
use std::ffi::c_char;
use std::fmt::Write;
use std::ptr;

const MAX_CONTEXT: usize = 4 * 1024;
const WIDGET_MAXIMUM: u64 = i32::MAX as u64;

fn choices(parameter: &Value) -> &[Value] {
    parameter["choices"].as_array().map_or(&[], Vec::as_slice)
}

fn language_text<'a>(entry: &'a Value, field: &str, language: &str) -> &'a str {
    entry[field][language].as_str().unwrap_or_default()
}

fn english_charge_help(value: &str) -> &'static str {
    match value {
        "firmware" => "Let firmware manage charging.",
        "charge80" => "Request an 80% charge cap without forced discharge.",
        "hold70-80" => "Request a 70–80% charging band for daily use.",
        "hold80-90" => "Request an 80–90% charging band.",
        "slow" => "Request the provider's supported slow-charge limit.",
        _ => "Use the charging provider's reviewed automatic limits.",
    }
}

fn percent_caption(id: &str, key: &str) -> &'static str {
    match (id, key) {
        ("flashlight.level", "percent") => "flashlight",
        ("charge.limit", "percent") => "charge-limit",
        ("led.color", "percent") => "led",
        _ => "",
    }
}

fn parameter(id: &str, entry: &Value, language: &str, slot_known: bool, details: &mut String) -> Option<Value> {
    let key = entry["id"].as_str()?;
    let title = language_text(entry, "title", language);
    let description = language_text(entry, "description", language);
    let kind = entry["kind"].as_str()?;
    let minimum = entry["minimum"].as_u64().unwrap_or_default();
    let maximum = entry["maximum"].as_u64().unwrap_or_default();
    let initial = entry["default"].as_str().unwrap_or_default();
    let integer = kind == "integer";
    let _ = write!(details, "\n\n{title}: {description}");
    if integer {
        let _ = write!(details, "\nAllowed range: {minimum}–{maximum}");
    }
    let mut options = Vec::new();
    for choice in choices(entry) {
        let value = choice["value"].as_str()?;
        let title = language_text(choice, "title", language);
        let description = language_text(choice, "description", language);
        let _ = write!(details, "\n{title} — {description}");
        if id == "boot.set-slot" && key == "slot" && slot_known && value == "next" {
            continue;
        }
        let help = if id == "charge.mode" && key == "mode" && language == "en" {
            english_charge_help(value)
        } else {
            description
        };
        options.push(json!({"title":title, "value":value, "description":help}));
    }
    let caption = percent_caption(id, key);
    if caption == "flashlight" {
        options = [("off", "0"), ("low", "50"), ("high", "100")].into_iter()
            .map(|(label, value)| json!({"label":label, "value":value, "description":""}))
            .collect();
    }
    let kind = match kind {
        "interface" | "usb_device" | "input_device" | "clock_time" => kind,
        "path" | "absolute_path" if key == "directory" => "directory",
        "path" | "absolute_path" => "path",
        "rgb_hex" => "color",
        _ => "",
    };
    let lookup = options.is_empty() && matches!(kind, "interface" | "usb_device" | "input_device");
    Some(json!({
        "key":key,"title":title,"description":description,"value":initial,"choices":options,
        "kind":kind,"integer":integer && maximum <= WIDGET_MAXIMUM,
        "minimum":minimum.min(WIDGET_MAXIMUM),"maximum":maximum.min(WIDGET_MAXIMUM),
        "slider":!caption.is_empty(),"caption":caption,"lookup":lookup,
    }))
}

fn selected_draft<'a>(id: &str, key: &str, initial: &'a str, context: &'a Value) -> &'a str {
    match (id, key) {
        ("usb.role", "role") => match context["role"].as_str() {
            Some(role @ ("host" | "device")) => role,
            _ => initial,
        },
        ("boot.set-slot", "slot") => match context["slot"].as_str() {
            Some("a") => "b",
            Some("b") => "a",
            _ => initial,
        },
        _ => initial,
    }
}

fn draft_guide(actions: &[Value], context: &Value) -> Option<Value> {
    let id = context["id"].as_str()?;
    let action = actions.iter().find(|action| action["id"] == id)?;
    let language = if context["turkish"] == true { "tr" } else { "en" };
    let slot_known = context["slot"].as_str().is_some_and(|slot| !slot.is_empty());
    let effect = action["effect"].as_str()?;
    let access = action["access"].as_str()?;
    let relation = |field: &str| {
        action[field].as_str().filter(|id| !id.is_empty())
            .and_then(|id| actions.iter().find(|related| related["id"] == id))
    };
    let inspect = relation("inspect_action");
    let preview = relation("preview_action");

    let mut details = language_text(action, "description", language).to_owned();
    let mut parameters = Vec::new();
    let mut draft = Map::new();
    for entry in action["parameters"].as_array()? {
        let model = parameter(id, entry, language, slot_known, &mut details)?;
        let key = model["key"].as_str()?;
        let initial = model["value"].as_str()?;
        draft.insert(key.to_owned(), selected_draft(id, key, initial, context).into());
        parameters.push(model);
    }
    Some(json!({"draft":draft,"guide":{
        "id":id,"details":details,"parameters":parameters,"administrator":access == "root",
        "diagnostic":action["optional_tests_package"] == true, "effect":effect,"access":access,
        "read":effect == "read","capture":action["presentation"] == "capture",
        "inspect":inspect.is_some(),"inspectTerminal":inspect.is_some_and(|related| related["presentation"] == "terminal"),
        "preview":preview.is_some(),"previewTerminal":preview.is_some_and(|related| related["presentation"] == "terminal"),
    }}))
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_action_guide(document: *const u8, length: usize) -> *mut c_char {
    if document.is_null() || length > MAX_CONTEXT {
        return ptr::null_mut();
    }
    let Ok(context) = serde_json::from_slice(unsafe { std::slice::from_raw_parts(document, length) }) else {
        return ptr::null_mut();
    };
    let model = (|| {
        let actions = crate::client::catalog_document().ok()?["actions"].as_array()?;
        draft_guide(actions, &context)
    })();
    model.map_or(ptr::null_mut(), |model| crate::client::text(model.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(context: Value) -> Value {
        let actions = crate::client::catalog_document().unwrap()["actions"].as_array().unwrap();
        draft_guide(actions, &context).unwrap()
    }

    #[test]
    fn presents_every_catalog_action_with_its_defaults_and_preview_types() {
        let actions = crate::client::catalog_document().unwrap()["actions"].as_array().unwrap();
        for action in actions {
            let id = action["id"].as_str().unwrap();
            let model = draft_guide(actions, &json!({"id":id,"turkish":true})).unwrap();
            let view = &model["guide"];
            assert_eq!(view["id"], id);
            let parameters = action["parameters"].as_array().unwrap();
            assert_eq!(view["parameters"].as_array().unwrap().len(), parameters.len());
            for entry in parameters {
                let key = entry["id"].as_str().unwrap();
                assert_eq!(model["draft"][key].as_str().unwrap(), entry["default"].as_str().unwrap_or_default());
            }
            for (source, visible, terminal) in [
                ("preview_action", "preview", "previewTerminal"), ("inspect_action", "inspect", "inspectTerminal"),
            ] {
                let related = action[source].as_str().unwrap_or_default();
                assert_eq!(view[visible], !related.is_empty(), "{id}: {source}");
                if !related.is_empty() {
                    let action = actions.iter().find(|action| action["id"] == related).unwrap();
                    assert_eq!(view[terminal], action["presentation"] == "terminal", "{id}: {source}");
                }
            }
        }
    }

    #[test]
    fn preserves_guide_choices_and_live_boot_and_usb_drafts() {
        for (current, target) in [("a", "b"), ("b", "a")] {
            let model = guide(json!({"id":"boot.set-slot","slot":current}));
            assert_eq!(model["draft"]["slot"], target);
            assert!(choices(&model["guide"]["parameters"][0]).iter().all(|choice| choice["value"] != "next"));
        }
        let model = guide(json!({"id":"boot.set-slot"}));
        assert!(choices(&model["guide"]["parameters"][0]).iter().any(|choice| choice["value"] == "next"));
        assert_eq!(guide(json!({"id":"usb.role","role":"host"}))["draft"]["role"], "host");
        assert_eq!(guide(json!({"id":"usb.role","role":"unsupported"})), guide(json!({"id":"usb.role"})));
    }

    #[test]
    fn keeps_flashlight_steps_and_bilingual_choice_descriptions() {
        let model = guide(json!({"id":"flashlight.level"}));
        let parameter = &model["guide"]["parameters"][0];
        assert_eq!(parameter["caption"], "flashlight");
        assert_eq!(parameter["slider"], true);
        assert_eq!(choices(parameter).iter().map(|choice| choice["value"].as_str().unwrap()).collect::<Vec<_>>(), ["0", "50", "100"]);
        assert!(model["guide"]["details"].as_str().unwrap().contains("Allowed range:"));
        let charge = |turkish| guide(json!({"id":"charge.mode","turkish":turkish}));
        let english = charge(false);
        let turkish = charge(true);
        let firmware = |model: &Value| choices(&model["guide"]["parameters"][0]).iter()
            .find(|choice| choice["value"] == "firmware").unwrap()["description"].clone();
        assert_eq!(firmware(&english), "Let firmware manage charging.");
        assert_ne!(firmware(&english), firmware(&turkish));
    }
}
