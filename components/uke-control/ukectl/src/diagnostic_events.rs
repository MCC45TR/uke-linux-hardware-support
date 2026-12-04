// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use crate::collection::MIB;
use crate::process::capture_stdout_quiet;

pub(crate) mod boot_health;

const MAX_BOOTS: usize = 4;
const MAX_ENTRIES: usize = 6000;
const JOURNAL_TIMEOUT: Duration = Duration::from_secs(4);
const FILTER: &str = concat!(
    "^Linux version |Alternate GPT is invalid|Unhandled context fault|",
    "880000\\.i2c: GPI transfer failed|800000\\.qcom,gpi-dma: Error in Transaction|",
    "Touch matrix packet rejected|WARNING:.*vb2_start_streaming|PM: suspend (entry|exit)|",
    "dpm_run_callback.*returns|kauditd.*callbacks suppressed|watchdog did not stop|",
    "EXT4-fs error|I/O error, dev sd|[Oo]ut of memory:"
);

#[derive(Deserialize)]
struct Boot {
    index: i8,
    boot_id: String,
}

#[derive(Deserialize)]
struct Entry<'a> {
    #[serde(rename = "_BOOT_ID")]
    boot_id: &'a str,
    #[serde(rename = "__MONOTONIC_TIMESTAMP")]
    timestamp: &'a str,
    #[serde(rename = "MESSAGE", borrow)]
    message: std::borrow::Cow<'a, str>,
}

#[derive(Serialize)]
struct BootEvents {
    boot_offset: i8,
    kernel: Option<String>,
    available: bool,
    observed_entries: usize,
    invalid_entries: usize,
    clipped: bool,
    events: Vec<Event>,
}

#[derive(Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct EventKind {
    subsystem: &'static str,
    phase: &'static str,
    errno: Option<i32>,
}

#[derive(Serialize)]
struct Counts {
    count: u32,
    suppressed: u64,
    first_usec: u64,
    last_usec: u64,
}

#[derive(Serialize)]
struct Event {
    #[serde(flatten)]
    kind: EventKind,
    #[serde(flatten)]
    counts: Counts,
}

fn classify(message: &str) -> Option<(EventKind, u64)> {
    let (subsystem, phase, prefix) = [
        ("Alternate GPT is invalid", "storage", "backup_gpt", None),
        ("Unhandled context fault", "iommu", "context_fault", None),
        ("880000.i2c: GPI transfer failed", "camera_bus", "gpi_transfer", Some("failed: ")),
        ("800000.qcom,gpi-dma: Error in Transaction", "gpi", "transaction_error", None),
        ("Touch matrix packet rejected", "touch", "matrix_rejected", Some("rejected: ")),
        ("vb2_start_streaming", "video", "vb2_streamon_warning", None),
        ("PM: suspend entry", "sleep", "entry", None),
        ("PM: suspend exit", "sleep", "exit", None),
        ("dpm_run_callback", "sleep", "callback_error", Some("returns ")),
        ("callbacks suppressed", "audit", "rate_limited", None),
        ("watchdog did not stop", "shutdown", "watchdog_stop", None),
        ("EXT4-fs error", "storage", "ext4_error", None),
        ("I/O error, dev sd", "storage", "scsi_io_error", None),
        ("Out of memory:", "memory", "oom", None),
        ("out of memory:", "memory", "oom", None),
    ].into_iter().find_map(|(marker, subsystem, phase, prefix)|
        message.contains(marker).then_some((subsystem, phase, prefix)))?;
    let errno = prefix.and_then(|prefix| message.split_once(prefix)?.1.split_whitespace().next()?.parse().ok());
    let suppressed = if subsystem == "audit" {
        message.split_once(" callbacks suppressed").and_then(|(count, _)| count.split_whitespace().next_back()?.parse::<u32>().ok())
            .map_or(0, u64::from)
    } else { 0 };
    Some((EventKind { subsystem, phase, errno }, suppressed))
}

impl BootEvents {
    fn empty(boot_offset: i8) -> Self {
        Self { boot_offset, kernel: None, available: false, observed_entries: 0, invalid_entries: 0, clipped: false, events: Vec::new() }
    }

    fn summarize(boot: &Boot, bytes: &[u8], limit: usize) -> Self {
        let mut report = Self::empty(boot.index);
        let mut counts = BTreeMap::<EventKind, Counts>::new();
        for line in bytes.split_inclusive(|&byte| byte == b'\n') {
            if report.observed_entries == limit {
                report.clipped = true;
                break;
            }
            report.observed_entries += 1;
            let entry = serde_json::from_slice::<Entry<'_>>(line).ok().and_then(|entry|
                (entry.boot_id == boot.boot_id).then(|| (entry.timestamp.parse::<u64>().ok(), entry.message)));
            let Some((Some(stamp), message)) = entry else {
                report.invalid_entries += 1;
                continue;
            };
            report.available = true;
            if let Some(release) = message.strip_prefix("Linux version ").and_then(|value| value.split_whitespace().next()) {
                if !release.is_empty() && release.len() <= 96 && release.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-+".contains(&byte)) {
                    report.kernel.get_or_insert_with(|| release.to_owned());
                }
            } else if let Some((kind, suppressed)) = classify(&message) {
                let event = counts.entry(kind).or_insert(Counts { count: 0, suppressed: 0, first_usec: stamp, last_usec: stamp });
                event.count += 1;
                event.suppressed += suppressed;
                event.first_usec = event.first_usec.min(stamp);
                event.last_usec = event.last_usec.max(stamp);
            }
        }
        report.events = counts.into_iter().map(|(kind, counts)| Event { kind, counts }).collect();
        report
    }
}

fn journal() -> Command {
    let mut command = Command::new("/usr/bin/journalctl");
    command.env("LC_ALL", "C").args(["--no-pager", "--quiet", "--output=json"]);
    command
}

fn recent_boots() -> Result<Vec<Boot>, String> {
    let mut list = journal();
    list.args(["--list-boots", "--lines=4"]);
    let (status, raw) = capture_stdout_quiet(&mut list, JOURNAL_TIMEOUT, 4096)
        .map_err(|_| "Cannot read the bounded journal boot index")?;
    if !status.success() { return Err("Journal boot index unavailable".into()); }
    let boots: Vec<Boot> = serde_json::from_slice(&raw).map_err(|_| "Journal boot index unreadable")?;
    Ok(boots.into_iter().filter(|boot| (-3..=0).contains(&boot.index)
        && boot.boot_id.len() == 32 && boot.boot_id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .take(MAX_BOOTS).collect())
}

pub fn event_summary() -> Result<String, String> {
    let mut result = Vec::new();
    for boot in recent_boots()? {
        let mut read = journal();
        read.args(["--dmesg", "--boot", &boot.boot_id, "--reverse", "--output-fields=MESSAGE", "--grep", FILTER,
            &format!("--lines={}", MAX_ENTRIES + 1)]);
        let report = match capture_stdout_quiet(&mut read, JOURNAL_TIMEOUT, 2 * MIB) {
            Ok((status, raw)) if status.success() => BootEvents::summarize(&boot, &raw, MAX_ENTRIES),
            _ => BootEvents::empty(boot.index),
        };
        result.push(report);
    }
    result.sort_by_key(|entry| entry.boot_offset);
    serde_json::to_string(&result).map_err(|_| "Cannot render journal event summary".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_event_summary_excludes_input_messages_and_reports_coverage() {
        let boot = Boot { index: -2, boot_id: "private-boot".to_owned() };
        let journal = br#"{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"200","MESSAGE":"880000.i2c: GPI transfer failed: -5"}
{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"160","MESSAGE":"kauditd: 14 callbacks suppressed"}
{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"100","MESSAGE":"880000.i2c: GPI transfer failed: -5"}
{"_BOOT_ID":"wrong-boot","__MONOTONIC_TIMESTAMP":"50","MESSAGE":"880000.i2c: GPI transfer failed: -6"}
{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"40","MESSAGE":"Touch matrix packet rejected"}
{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"0","MESSAGE":"Linux version 7.3.7-3-unstable (private path)"}
{"_BOOT_ID":"private-boot","__MONOTONIC_TIMESTAMP":"0","MESSAGE":"PM: suspend exit"}
"#;
        let summary = BootEvents::summarize(&boot, journal, 6);
        assert!(summary.available && summary.clipped);
        assert_eq!((summary.observed_entries, summary.invalid_entries), (6, 1));
        assert_eq!(summary.kernel.as_deref(), Some("7.3.7-3-unstable"));
        assert_eq!(summary.events.len(), 3);
        let camera = &summary.events[1];
        assert_eq!(camera.kind.errno, Some(-5));
        assert_eq!((camera.counts.count, camera.counts.first_usec, camera.counts.last_usec), (2, 100, 200));
        assert_eq!(summary.events[0].counts.suppressed, 14);
        assert_eq!(summary.events[2].kind.errno, None);
        let output = serde_json::to_string(&summary).unwrap();
        for secret in ["private", "wrong-boot", "MESSAGE", "880000", "kauditd"] {
            assert!(!output.contains(secret));
        }
        assert!(!BootEvents::summarize(&boot, b"", 6).available);
    }
}
