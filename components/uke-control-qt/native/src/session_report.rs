// SPDX-License-Identifier: MIT

use crate::timeline::Timeline;
use serde_json::{json, Value};
use std::ffi::c_char;
use std::fmt::Write;
use std::ptr;

const MAX_INPUT: usize = 4 * 1024 * 1024;
const MAX_SUMMARY: usize = 131_072;
const MAX_REPORT: usize = 1_048_576;

fn label<'a>(record: &'a Value, name: &str) -> &'a str {
    record[name].as_str().unwrap_or_default()
}

fn summary(document: &Value) -> String {
    let mut report = format!("{}\n{}\n", label(document, "heading"), label(document, "page"));
    for section in document["sections"].as_array().into_iter().flatten() {
        let _ = writeln!(report, "\n{}", label(section, "title"));
        for row in section["rows"].as_array().into_iter().flatten() {
            let _ = writeln!(report, "  {}: {} [{}]", label(row, "title"), label(row, "value"), label(row, "status"));
        }
    }
    for event in document["events"].as_array().into_iter().flatten() {
        let _ = writeln!(report, "{} {}: {}", label(event, "time"), label(event, "title"), label(event, "value"));
    }
    let mut units = 0;
    report.chars().take_while(|ch| {
        units += ch.len_utf16();
        units <= MAX_SUMMARY
    }).collect()
}

fn trim_decimal(value: &str) -> &str {
    if value.contains('.') { value.trim_end_matches('0').trim_end_matches('.') } else { value }
}

fn sample_value(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    // Keep the existing 12 significant digits and decimal/exponent cutover.
    let scientific = format!("{value:.11e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else { return scientific };
    let Ok(exponent) = exponent.parse::<i32>() else { return scientific };
    if (-4..12).contains(&exponent) {
        let decimals = (11 - exponent) as usize;
        trim_decimal(&format!("{value:.decimals$}")).to_owned()
    } else {
        format!("{}e{exponent:+03}", trim_decimal(mantissa))
    }
}

fn report(document: &Value, timeline: &Timeline) -> String {
    let mut report = summary(document);
    let _ = writeln!(report, "\n{}", label(document, "samples"));
    let mut units = report.encode_utf16().count();
    for (name, time, value) in timeline.samples() {
        let value = value.map_or_else(|| "missing".into(), sample_value);
        let line = format!("{time:.3}\t{name}\t{value}\n");
        units += line.encode_utf16().count();
        if units > MAX_REPORT {
            break;
        }
        report.push_str(&line);
    }
    report
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_session_report(
    timeline: &Timeline, document: *const u8, length: usize, include_samples: bool,
) -> *mut c_char {
    if document.is_null() || length > MAX_INPUT {
        return ptr::null_mut();
    }
    let bytes = unsafe { std::slice::from_raw_parts(document, length) };
    let Ok(document) = serde_json::from_slice(bytes) else { return ptr::null_mut() };
    let output = if include_samples { report(&document, timeline) } else { summary(&document) };
    crate::client::text(json!({"report": output}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_sections_events_and_bounded_timeline_samples_for_export() {
        let mut timeline = Timeline::new();
        timeline.sample("temperature", Some(1.23456789012345e12));
        timeline.sample("frequency", None);
        timeline.sample("pressure", Some(0.00001));
        let document = json!({"heading":"Oturum", "page":"Sayfa: bellek", "samples":"Örnekler",
            "sections":[{"title":"Bellek", "rows":[{"title":"ZRAM", "value":"4 GiB", "status":"read"}]}],
            "events":[{"time":"18:07:00", "title":"Güç profili", "value":"balanced"}]});
        let text = summary(&document);
        assert_eq!(text, "Oturum\nSayfa: bellek\n\nBellek\n  ZRAM: 4 GiB [read]\n18:07:00 Güç profili: balanced\n");
        let export = report(&document, &timeline);
        assert!(export.starts_with(&format!("{text}\nÖrnekler\n")));
        assert!(export.contains("\tfrequency\tmissing\n"));
        assert!(export.contains("\tpressure\t1e-05\n"));
        assert!(export.contains("\ttemperature\t1.23456789012e+12\n"));
        assert_eq!(sample_value(-0.0), "0");
        assert_eq!(sample_value(0.0001), "0.0001");
        let title = "📱".repeat(MAX_SUMMARY);
        assert_eq!(summary(&json!({"heading": title})).encode_utf16().count(), MAX_SUMMARY);
        let long_name = "é".repeat(MAX_REPORT);
        timeline.sample(&long_name, Some(1.0));
        assert_eq!(report(&document, &timeline), export);
    }
}
