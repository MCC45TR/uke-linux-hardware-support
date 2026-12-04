// SPDX-License-Identifier: MIT

use crate::client::text;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::ffi::c_char;
use std::process::Command;
use std::time::{Duration, Instant};
use ukectl::process::bounded_report;

const MAX_ROWS: usize = 1000;
const MAX_OUTPUT: usize = 12 * 1024 * 1024;
const JOURNAL_OPTIONS: [&str; 3] = ["--quiet", "--no-pager", "--output=json"];
const OUTPUT_FIELDS: &str = "--output-fields=MESSAGE,PRIORITY,_SYSTEMD_UNIT,_SYSTEMD_USER_UNIT,SYSLOG_IDENTIFIER,_COMM";

const ERROR_PATTERN: &str = concat!(
    r#"(?:\b(?:error|warn(?:ing)?|failed|failure|fatal|oops|panic|assertion|timeout|segfault|deadlock|denied|traceback)\b|"#,
    r#"timed out|device or resource busy|operation not permitted|"#,
    r#"\b(?:errno|status|rc|result|ret(?:urn(?:ed)?)?)\s*(?:[=:]|was)?\s*-[0-9]{1,4}\b|"#,
    r#"\bE(?:2BIG|ACCES|ADDRINUSE|ADDRNOTAVAIL|AGAIN|ALREADY|BADF|BADMSG|BUSY|CANCELED|CHILD|COMM|CONNABORTED|CONNREFUSED|CONNRESET|DEADLK|DESTADDRREQ|DOM|EXIST|FAULT|FBIG|HOSTDOWN|HOSTUNREACH|IDRM|ILSEQ|INPROGRESS|INTR|INVAL|IO|ISCONN|ISDIR|LOOP|MEDIUMTYPE|MFILE|MLINK|MSGSIZE|MULTIHOP|NAMETOOLONG|NETDOWN|NETRESET|NETUNREACH|NFILE|NOBUFS|NODATA|NODEV|NOENT|NOEXEC|NOKEY|NOLCK|NOLINK|NOMEDIUM|NOMEM|NOMSG|NOPROTOOPT|NOSPC|NOSR|NOSTR|NOSYS|NOTBLK|NOTCONN|NOTDIR|NOTEMPTY|NOTRECOVERABLE|NOTSOCK|NOTSUP|NOTTY|NXIO|OPNOTSUPP|OVERFLOW|OWNERDEAD|PERM|PIPE|PROTO|PROTONOSUPPORT|PROTOTYPE|RANGE|REMOTE|REMOTEIO|RESTARTSYS|ROFS|SHUTDOWN|SPIPE|SRCH|STALE|TIME|TIMEDOUT|TXTBSY|UCLEAN|UNATCH|USERS|WOULDBLOCK|XDEV)\b)"#,
);

#[derive(Default)]
struct Journal {
    output: Vec<u8>,
    complete: bool,
}

fn collect(arguments: &[String], start: Instant) -> Journal {
    let remaining = Duration::from_secs(20).saturating_sub(start.elapsed());
    if remaining.is_zero() {
        return Journal::default();
    }
    let result = bounded_report(
        Command::new("/usr/bin/journalctl").env("LC_ALL", "C").args(JOURNAL_OPTIONS).args(arguments),
        remaining,
        MAX_OUTPUT,
    );
    Journal { complete: result.status == 0 && !result.truncated, output: result.output }
}

fn string<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap_or_default()
}

fn number(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn field(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    let Some(bytes) = value.as_array().filter(|bytes| bytes.len() <= 4096
        && bytes.first().is_some_and(Value::is_number)) else { return String::new() };
    let bytes = bytes.iter().map(|value| value.as_i64().unwrap_or_default() as u8).collect::<Vec<_>>();
    String::from_utf8_lossy(&bytes).replace('\0', "�")
}

fn text_prefix(text: &str, limit: usize) -> &str {
    let mut room = limit;
    for (byte, ch) in text.char_indices() {
        let size = ch.len_utf16();
        if size > room {
            return &text[..byte];
        }
        room -= size;
    }
    text
}

fn log_row(entry: &Value, cursor: &str) -> Value {
    let source = ["_SYSTEMD_USER_UNIT", "_SYSTEMD_UNIT", "SYSLOG_IDENTIFIER", "_COMM"]
        .into_iter().map(|key| field(&entry[key])).find(|value| !value.is_empty()).unwrap_or_default();
    let message = field(&entry["MESSAGE"]);
    let level = match number(&entry["PRIORITY"]) {
        Some(priority) if priority < 4 => "error",
        Some(4) => "warning",
        _ => "message",
    };
    json!({
        "cursor": cursor,
        "message": text_prefix(&message, 4096),
        "source": text_prefix(&source, 160),
        "time_ms": number(&entry["__REALTIME_TIMESTAMP"]).unwrap_or_default() / 1000,
        "monotonic": number(&entry["__MONOTONIC_TIMESTAMP"]).unwrap_or_default(),
        "level": level,
    })
}

fn boot_groups(reply: &Journal) -> Option<Vec<Value>> {
    if !reply.complete {
        return None;
    }
    let boots: Vec<Value> = serde_json::from_slice(&reply.output).ok()?;
    if boots.is_empty() {
        return None;
    }
    Some(boots.into_iter().rev().map(|boot| json!({
        "id": string(&boot, "boot_id"),
        "index": number(&boot["index"]).unwrap_or_default(),
        "start_ms": number(&boot["first_entry"]).unwrap_or_default() / 1000,
    })).collect())
}

fn valid_boot(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn read_rows(journal: &Journal, entries: &mut BTreeMap<String, Value>) -> (bool, String) {
    let mut last = String::new();
    let mut lines = journal.output.split(|byte| *byte == b'\n').filter(|line| !line.is_empty());
    for line in lines.by_ref().take(MAX_ROWS) {
        let Ok(entry) = serde_json::from_slice::<Value>(line) else { continue };
        let cursor = string(&entry, "__CURSOR");
        if cursor.is_empty() {
            continue;
        }
        last = cursor.to_owned();
        entries.entry(last.clone()).or_insert_with(|| log_row(&entry, cursor));
    }
    (lines.next().is_some(), last)
}

fn scan(previous: Vec<Value>, older: Option<usize>, mut reader: impl FnMut(&[String]) -> Journal) -> Value {
    let mut groups = match older {
        Some(_) => previous,
        None => {
            let Some(groups) = boot_groups(&reader(&["--list-boots".into(), "--lines=3".into()])) else {
                return json!({"notice": "unreadable"});
            };
            groups
        }
    };
    let mut incomplete = false;
    for (index, group) in groups.iter_mut().enumerate() {
        if older.is_some_and(|selected| selected != index) || !valid_boot(string(group, "id")) {
            continue;
        }
        let options = [format!("--boot={}", string(group, "id")), "--reverse".into(),
            format!("--lines={}", MAX_ROWS + 1), OUTPUT_FIELDS.to_owned()];
        let mut entries = group["rows"].as_array().into_iter().flatten()
            .map(|row| (string(row, "cursor").to_owned(), row.clone())).collect::<BTreeMap<_, _>>();
        let mut cursors = [String::new(), String::new()];
        if let Some(previous) = group["cursors"].as_array() {
            for (cursor, saved) in cursors.iter_mut().zip(previous) {
                *cursor = saved.as_str().unwrap_or_default().to_owned();
            }
        }
        let expression = format!("--grep={ERROR_PATTERN}");
        let filters = [vec!["--priority=warning"], vec!["--case-sensitive=no", expression.as_str()]];
        for (cursor, filter) in cursors.iter_mut().zip(filters) {
            let mut arguments = options.to_vec();
            arguments.extend(filter.into_iter().map(str::to_owned));
            if older.is_some() {
                if cursor.is_empty() {
                    continue;
                }
                arguments.push(format!("--after-cursor={cursor}"));
            }
            let journal = reader(&arguments);
            incomplete |= !journal.complete;
            let (limited, last) = read_rows(&journal, &mut entries);
            if journal.complete || !last.is_empty() {
                *cursor = if limited || !journal.complete { last } else { String::new() };
            }
        }
        let mut rows = entries.into_values().collect::<Vec<_>>();
        rows.sort_by_key(|row| std::cmp::Reverse(number(&row["monotonic"]).unwrap_or_default()));
        group["rows"] = json!(rows);
        group["limited"] = json!(cursors.iter().any(|cursor| !cursor.is_empty()));
        group["cursors"] = json!(cursors);
    }
    json!({"boots": groups, "notice": if incomplete { "incomplete" } else { "" }})
}

/// The Qt caller owns the serialized JSON list for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_scan_system_errors(data: *const u8, size: usize, older: i32) -> *mut c_char {
    if data.is_null() || older < -1 {
        return std::ptr::null_mut();
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, size) };
    let Ok(previous) = serde_json::from_slice::<Vec<Value>>(bytes) else { return std::ptr::null_mut() };
    let older = usize::try_from(older).ok();
    if older.is_some_and(|index| index >= previous.len()) {
        return std::ptr::null_mut();
    }
    let start = Instant::now();
    text(scan(previous, older, |arguments| collect(arguments, start)).to_string())
}

#[cfg(test)]
mod tests;
