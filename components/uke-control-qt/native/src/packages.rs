// SPDX-License-Identifier: MIT

use crate::client::text;
use serde_json::{json, Value};
use std::ffi::{c_char, OsString};

mod job;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Task {
    Check,
    Update,
    Channel(&'static str),
}

impl Task {
    fn parse(operation: &str, channel: Option<&str>) -> Option<Self> {
        match (operation, channel) {
            ("check", None) => Some(Self::Check),
            ("update", None) => Some(Self::Update),
            ("channel", Some("stable")) => Some(Self::Channel("stable")),
            ("channel", Some("dev")) => Some(Self::Channel("dev")),
            _ => None,
        }
    }

    pub fn from_words(words: &[OsString]) -> Option<Self> {
        match words {
            [operation] => Self::parse(operation.to_str()?, None),
            [operation, channel] => Self::parse(operation.to_str()?, Some(channel.to_str()?)),
            _ => None,
        }
    }

    pub fn control_arguments(self) -> Vec<&'static str> {
        match self {
            Self::Check => vec!["update", "--check"],
            Self::Update => vec!["update", "--yes"],
            Self::Channel(channel) => vec!["channel", "select", channel, "--yes"],
        }
    }

    fn helper_arguments(self) -> Vec<&'static str> {
        match self {
            Self::Check => vec!["check"],
            Self::Update => vec!["update"],
            Self::Channel(channel) => vec!["channel", channel],
        }
    }

    fn admitted(self, report: &Value, has_error: bool, offered: bool) -> bool {
        let selection = channel(report, has_error);
        let ready = selection["ready"] == true;
        match self {
            Self::Channel(target) => offered && (!ready || selection["active"] != target),
            _ => ready,
        }
    }
}

fn string<'a>(document: &'a Value, key: &str) -> &'a str {
    document[key].as_str().unwrap_or_default()
}

fn installation(profile: &Value) -> &'static str {
    match string(profile, "boot") {
        "singb" => "LinuxOnly",
        "multib" => "Linux+Android",
        "sbab" => "LinuxOnlyAB",
        _ => "",
    }
}

fn channel(report: &Value, has_error: bool) -> Value {
    let profile = std::fs::read("/usr/lib/uke-control/image-profile.json").ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or(Value::Null);
    let repositories = report["repositories"].as_array();
    let known = !has_error && repositories.is_some() && report["schema"] == "org.uke.control.channel.v1";
    let enabled = repositories.into_iter().flatten().filter(|repository| repository["enabled"] == true).count();
    let selected = string(report, "selected");
    let selected = if selected == "unstable" { "dev" } else { selected };
    let active = if known && enabled > 0 && matches!(selected, "stable" | "dev") { selected } else { "" };
    json!({
        "installation": installation(&profile), "active": active, "known": known, "multiple": known && enabled > 1 && active.is_empty(),
        "ready": !active.is_empty(), "kernel": string(report, "running_kernel"),
    })
}

fn operation(reply: &Value, success: bool, preview: bool) -> Value {
    let state = if preview { "preview_only" } else { "operation_completed" };
    let confirmed = success && reply["schema"] == "org.uke.control.packages.v1" && reply[state] == true;
    let packages = if confirmed && preview {
        reply["packages"].as_array().into_iter().flatten()
            .filter(|item| !matches!(string(item, "action"), "Replaced" | "Remove" | "Removed"))
            .take(60).map(|item| string(item, "package")).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    json!({ "confirmed": confirmed, "packages": packages, "detail": string(&reply["error"], "message") })
}

unsafe fn document(data: *const u8, len: usize) -> Value {
    if data.is_null() {
        return Value::Null;
    }
    serde_json::from_slice(unsafe { std::slice::from_raw_parts(data, len) }).unwrap_or(Value::Null)
}

/// The caller owns the input bytes for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_update_channel(data: *const u8, len: usize, has_error: bool) -> *mut c_char {
    text(channel(&unsafe { document(data, len) }, has_error).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_canonical_image_layouts() {
        for (boot, name) in [("singb", "LinuxOnly"), ("multib", "Linux+Android"), ("sbab", "LinuxOnlyAB"), ("", "")] {
            assert_eq!(installation(&json!({"boot":boot})), name);
        }
        assert_eq!(installation(&Value::Null), "");
    }

    #[test]
    fn admits_only_a_known_enabled_update_channel() {
        let mut report = json!({"schema":"org.uke.control.channel.v1","repositories":[{"enabled":true},{"enabled":false}],"selected":"unstable"});
        assert_eq!(channel(&report, false)["active"], "dev");
        assert_eq!(channel(&report, true)["ready"], false);
        report["repositories"][1]["enabled"] = json!(true);
        report["selected"] = json!("unknown");
        assert_eq!(channel(&report, false)["multiple"], true);
        report["repositories"] = Value::Null;
        assert_eq!(channel(&report, false)["known"], false);
    }

    #[test]
    fn update_and_channel_requests_keep_the_catalog_and_readiness_guards() {
        let report = json!({"schema":"org.uke.control.channel.v1","repositories":[{"enabled":true}],"selected":"dev"});
        assert!(Task::Check.admitted(&report, false, false));
        assert!(!Task::Update.admitted(&report, true, false));
        assert!(!Task::Channel("dev").admitted(&report, false, true));
        assert!(!Task::Channel("stable").admitted(&report, false, false));
        assert!(Task::Channel("stable").admitted(&report, false, true));
        assert!(Task::Channel("dev").admitted(&report, true, true));
        assert_eq!(Task::parse("check", Some("stable")), None);
        assert_eq!(Task::parse("channel", Some("stable\0extra")), None);
    }

    #[test]
    fn limits_package_previews_and_requires_a_confirmed_result() {
        let mut items = vec![json!({"package":"old","action":"Replaced"}), json!({"package":"gone","action":"Removed"})];
        items.extend((0..80).map(|index| json!({"package": format!("item-{index}"), "action":"Upgrade"})));
        let mut reply = json!({"schema":"org.uke.control.packages.v1","preview_only":true,"packages":items});
        let preview = operation(&reply, true, true);
        assert_eq!(preview["confirmed"], true);
        assert_eq!(preview["packages"].as_array().unwrap().len(), 60);
        assert_eq!(preview["packages"][0], "item-0");
        assert_eq!(operation(&reply, false, true)["packages"], json!([]));
        assert_eq!(operation(&reply, true, false)["confirmed"], false);
        reply["operation_completed"] = json!(true);
        assert_eq!(operation(&reply, true, false)["confirmed"], true);
    }
}
