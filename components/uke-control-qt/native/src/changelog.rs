// SPDX-License-Identifier: MIT

use chrono::NaiveDate;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::ffi::c_char;
use std::ptr;
use std::sync::LazyLock;
use ukectl::tui::text;

const MAX_BYTES: usize = 128 * 1024;
static TRANSITION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]+\.[0-9]+\.[0-9]+ → [0-9]+\.[0-9]+\.[0-9]+$").unwrap());

fn label(value: &Value, maximum: usize) -> String {
    let value = value.as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let mut total = 0;
    let shortened: String = value.chars().take_while(|character| {
        total += character.len_utf16();
        total <= maximum
    }).collect();
    text::sanitize(shortened.as_bytes())
}

fn parse_date(value: &Value) -> Option<NaiveDate> {
    let value = value.as_str()?;
    if value.len() != 10 {
        return None;
    }
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    (date.to_string() == value && !value.starts_with("0000")).then_some(date)
}

fn cards(records: &Value, kernel: bool) -> Vec<Value> {
    let mut versions = HashSet::new();
    records.as_array().into_iter().flatten().filter_map(|record| {
        let version = label(&record["version"], 64);
        let summary = label(&record["summary"], 120);
        let date = parse_date(&record["date"])?;
        if version.is_empty() || summary.is_empty() || (kernel && !TRANSITION.is_match(&version)) {
            return None;
        }
        let rows: Vec<_> = record["changes"].as_array().into_iter().flatten()
            .map(|change| label(change, 240)).filter(|description| !description.is_empty())
            .take(64).map(|description| json!({"title": description, "value": ""})).collect();
        if rows.is_empty() || !versions.insert(version.clone()) {
            return None;
        }
        Some(json!({"key": format!("{version}-{date}"), "title": summary,
                    "version": version, "date": date.to_string(), "rows": rows, "previewCount": 3}))
    }).take(if kernel { 32 } else { 512 }).collect()
}

fn read(bytes: &[u8]) -> Option<Value> {
    let report: Value = serde_json::from_slice(bytes).ok()?;
    if report["schema"] != "org.uke.control.changelog.v1" {
        return None;
    }
    Some(json!({"entries": cards(&report["entries"], false),
                "kernel_releases": cards(&report["kernel_releases"], true)}))
}

/// # Safety
/// The input buffer is readable for `length` bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_read_changelog(data: *const u8, length: usize) -> *mut c_char {
    if data.is_null() || length > MAX_BYTES {
        return ptr::null_mut();
    }
    let data = unsafe { std::slice::from_raw_parts(data, length) };
    read(data).map_or(ptr::null_mut(), |report| crate::client::text(report.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_full_shipped_history_and_all_rows() {
        let source: Value = serde_json::from_str(include_str!("../../changelog/index.json")).unwrap();
        let report = read(include_bytes!("../../changelog/index.json")).unwrap();
        for key in ["entries", "kernel_releases"] {
            let input = source[key].as_array().unwrap();
            let output = report[key].as_array().unwrap();
            assert_eq!(input.len(), output.len());
            for (entry, card) in input.iter().zip(output) {
                assert_eq!(entry["version"], card["version"]);
                assert_eq!(entry["summary"], card["title"]);
                let changes = entry["changes"].as_array().unwrap();
                let rows = card["rows"].as_array().unwrap();
                assert_eq!(changes.len(), rows.len());
                for (change, row) in changes.iter().zip(rows) {
                    assert_eq!(change, &row["title"]);
                }
            }
        }
        assert!(read(&vec![b' '; MAX_BYTES + 1]).is_none());
    }

    #[test]
    fn keeps_one_card_per_valid_kernel_transition() {
        let record = json!({"version": "7.3.5 → 7.3.6", "date": "2026-11-30",
            "summary": "First release", "changes": ["One"]});
        let mut invalid = record.clone();
        invalid["date"] = "2026-02-30".into();
        let mut empty = record.clone();
        empty["changes"] = json!([" "]);
        let list = json!([invalid, empty, record, record]);
        let cards = cards(&list, true);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0]["key"], "7.3.5 → 7.3.6-2026-11-30");
    }
}
