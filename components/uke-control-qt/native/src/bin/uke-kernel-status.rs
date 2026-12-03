// SPDX-License-Identifier: MIT

use serde_json::Value;
use std::ffi::CStr;
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::process::ExitCode;
use uke_control_qt_native::resource::{snapshot, Roots};

fn status(value: &str) -> &str {
    match value {
        "available" => "OK",
        "not-exported" => "not provided by this kernel",
        "kernel-support-missing" => "kernel support missing",
        "permission-denied" => "permission denied",
        "no-data" => "driver has no data",
        "read-failed" => "reading failed",
        "module" => "module support; runtime provider still required",
        _ => value,
    }
}

fn plain(value: &str) -> String {
    value.chars().map(|ch| if ch < ' ' && ch != '\n' && ch != '\t' { '?' } else { ch }).collect()
}

fn release() -> String {
    let mut details = MaybeUninit::<libc::utsname>::uninit();
    if unsafe { libc::uname(details.as_mut_ptr()) } != 0 { return String::new(); }
    // A successful uname fills the structure and terminates its release field.
    let details = unsafe { details.assume_init() };
    unsafe { CStr::from_ptr(details.release.as_ptr()) }.to_string_lossy().into_owned()
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn report(mut out: impl Write, kernel: &str, document: &Value) -> io::Result<()> {
    writeln!(out, "Senemos Kernel Manager\nKernel: {kernel}")?;
    for section in rows(document, "sections") {
        writeln!(out, "\n{}", field(section, "title"))?;
        for row in rows(section, "rows") {
            let value = plain(field(row, "value"));
            let value = if value.is_empty() { "Not reported" } else { &value };
            writeln!(out, "  {}: {value} [{}]", field(row, "title"), status(field(row, "status")))?;
        }
    }
    let controls = rows(document, "controls");
    if !controls.is_empty() {
        writeln!(out, "\nRuntime settings (not saved for the next boot)")?;
    }
    for control in controls {
        writeln!(out, "  {}: {} {} [{}]", field(control, "title"), plain(field(control, "value")),
            field(control, "unit"), status(field(control, "status")))?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let domain = match args.as_slice() {
        [] => "manager-overview",
        [domain] => domain.to_str().unwrap_or_default(),
        _ => "",
    };
    if !matches!(domain, "manager-overview" | "cpu" | "gpu" | "memory" | "storage" | "thermal" | "profiles" | "diagnostics") {
        eprintln!("Usage: uke-kernel-status [cpu|gpu|memory|storage|thermal|profiles|diagnostics]");
        return ExitCode::from(64);
    }
    match report(io::stdout().lock(), &release(), &snapshot(domain, Roots::default())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn preserves_cli_sections_statuses_and_control_character_handling() {
        let document = json!({"sections":[{"title":"Fixture", "rows":[
            {"title":"Absent", "value":"", "status":"not-exported"},
            {"title":"Present", "value":"a\u{001b}b\tc", "status":"available"}
        ]}], "controls":[{"title":"Setting", "value":"25", "unit":"%", "status":"available"}]});
        let mut output = Vec::new();
        report(&mut output, "fixture-release", &document).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), concat!(
            "Senemos Kernel Manager\nKernel: fixture-release\n",
            "\nFixture\n  Absent: Not reported [not provided by this kernel]\n  Present: a?b\tc [OK]\n",
            "\nRuntime settings (not saved for the next boot)\n  Setting: 25 % [OK]\n",
        ));
    }
}
