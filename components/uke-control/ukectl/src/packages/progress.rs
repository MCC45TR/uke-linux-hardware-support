// SPDX-License-Identifier: MIT
// Terminal presentation only. Measurements must never influence the solver,
// transaction checks, confirmation, or DNF exit status.

use serde_json::Value;
use std::fmt::Write as _;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub(super) struct Progress {
    pub enabled: bool,
    color: bool,
}

fn interactive(json: bool, stdout: bool, stderr: bool, term: Option<&str>) -> bool {
    !json && stdout && stderr && term != Some("dumb")
}

fn columns() -> usize {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(libc::STDERR_FILENO, libc::TIOCGWINSZ, &mut size) } == 0 && size.ws_col > 0 {
        usize::from(size.ws_col).min(120)
    } else { 80 }
}

fn bytes(n: u64) -> String {
    for (scale, unit) in [(1 << 30, "GiB"), (1 << 20, "MiB"), (1 << 10, "KiB")] {
        if n >= scale { return format!("{:.1} {unit}", n as f64 / scale as f64); }
    }
    format!("{n} B")
}

#[derive(Clone, Copy)]
enum Meter { Busy, Download(u64, u64), Count(usize, usize) }

fn frame(label: &str, meter: Meter, tick: usize, width: usize, color: bool) -> String {
    // Keep the rightmost column free to avoid wrapping the next redraw.
    let room = width.saturating_sub(1);
    let (percent, mut detail) = match meter {
        Meter::Download(n, total) if n > 0 && total > 0 => {
            let percent = (u128::from(n) * 100 / u128::from(total)).min(99) as usize;
            (Some(percent), format!(" ~{percent}%  {}", bytes(n)))
        }
        Meter::Count(n, total) if total > 0 => {
            let percent = n.min(total).saturating_mul(100) / total;
            (Some(percent), format!(" {percent}%  {n}/{total}"))
        }
        _ => (None, format!(" {}s", tick / 4)),
    };
    if room < 12 { return label.chars().take(room).collect(); }
    if room < label.len() + detail.len() + 10 {
        detail = percent.map(|n| format!(" {}{n}%", if matches!(meter, Meter::Download(..)) { "~" } else { "" })).unwrap_or_default();
    }
    let name: String = label.chars().take(room.saturating_sub(detail.len() + 9)).collect();
    let size = (room - name.len() - detail.len() - 4).min(52);
    let mut bar = String::with_capacity(size);
    if let Some(percent) = percent {
        let filled = size * percent / 100;
        bar.push_str(&"=".repeat(filled));
        if filled < size { bar.push('>'); }
        bar.push_str(&" ".repeat(size - bar.len()));
    } else {
        let span = size - 2;
        let pos = span - (tick % (2 * span)).abs_diff(span);
        bar.push_str(&" ".repeat(pos));
        bar.push_str("==");
        bar.push_str(&" ".repeat(size - bar.len()));
    }
    if color { format!("{name}  [\x1b[1;32m{bar}\x1b[0m]{detail}") }
    else { format!("{name}  [{bar}]{detail}") }
}

// Inspect only regular files in this private DNF attempt. In particular,
// do not walk the global DNF cache or include earlier downloads.
fn staged_bytes(path: &Path) -> Option<u64> {
    let dir = path.join("packages");
    if !dir.symlink_metadata().ok()?.is_dir() { return None; }
    let mut total = 0u64;
    for (index, item) in dir.read_dir().ok()?.enumerate() {
        if index >= 2048 { return None; }
        let item = item.ok()?;
        if item.file_type().ok()?.is_file() {
            total = total.checked_add(item.metadata().ok()?.len())?;
        }
    }
    Some(total)
}

fn draw(line: &str) {
    let mut stderr = io::stderr().lock();
    let _ = write!(stderr, "\r\x1b[2K{line}");
    let _ = stderr.flush();
}

impl Progress {
    pub fn new(json: bool) -> Self {
        let term = std::env::var("TERM").ok();
        let enabled = interactive(json, io::stdout().is_terminal(), io::stderr().is_terminal(), term.as_deref());
        Self { enabled, color: enabled && std::env::var_os("NO_COLOR").is_none() }
    }

    pub fn note(self, text: &str) {
        if self.enabled { let _ = writeln!(io::stderr().lock(), "{text}"); }
    }

    pub fn busy<T>(self, label: &str, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.watch(label, None, work)
    }

    pub fn download<T>(self, path: &Path, bound: u64, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.watch("Downloading packages", Some((path, bound)), work)
    }

    fn watch<T>(self, label: &str, download: Option<(&Path, u64)>, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if !self.enabled { return work(); }
        draw(&frame(label, Meter::Busy, 0, columns(), self.color));
        let start = Instant::now();
        let result = std::thread::scope(|scope| {
            let (stop, rx) = std::sync::mpsc::channel::<()>();
            // All package work stays on the caller thread. A missing display
            // worker must not prevent the transaction from running.
            let worker = std::thread::Builder::new().name("update-display".into()).spawn_scoped(scope, move || {
                let mut meter = Meter::Busy;
                let mut last = None;
                let mut previous = String::new();
                while rx.recv_timeout(Duration::from_millis(250)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    let elapsed = start.elapsed();
                    if let Some((dir, bound)) = download {
                        if last != Some(elapsed.as_secs()) {
                            meter = Meter::Download(staged_bytes(dir).unwrap_or_default(), bound);
                            last = Some(elapsed.as_secs());
                        }
                    }
                    let line = frame(label, meter, (elapsed.as_millis() / 250) as usize, columns(), self.color);
                    if line != previous {
                        draw(&line);
                        previous = line;
                    }
                }
            });
            let result = work();
            drop(stop);
            if let Ok(handle) = worker { let _ = handle.join(); }
            result
        });
        draw("");
        if result.is_ok() {
            self.note(&format!("{label}... Done"));
        }
        result
    }

    pub fn counter(self, label: &'static str, total: usize) -> Counter {
        let visible = self.enabled && total > 0;
        if visible { draw(&frame(label, Meter::Count(0, total), 0, columns(), self.color)); }
        Counter { visible, color: self.color, label, total, done: 0, last: Instant::now() }
    }

    pub fn review(self, report: &Value) -> String { review(report, self.color) }
}

pub(super) struct Counter {
    visible: bool,
    color: bool,
    label: &'static str,
    total: usize,
    done: usize,
    last: Instant,
}

impl Counter {
    pub fn advance(&mut self) {
        if !self.visible { return; }
        self.done += 1;
        if self.done == self.total || self.last.elapsed() >= Duration::from_millis(100) {
            draw(&frame(self.label, Meter::Count(self.done, self.total), 0, columns(), self.color));
            self.last = Instant::now();
        }
        if self.done == self.total {
            let _ = writeln!(io::stderr().lock());
            self.visible = false;
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        if self.visible { draw(""); }
    }
}

fn review(report: &Value, color: bool) -> String {
    let (bold, reset) = if color { ("\x1b[1m", "\x1b[0m") } else { ("", "") };
    let mut out = String::new();
    let channel = report["channel"].as_str().unwrap_or_default();
    let _ = writeln!(out, "\n{bold}Package plan  /  {channel}{reset}");
    let items = report["packages"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut counts = Vec::new();
    for (action, title, summary) in [
        ("Upgrade", "Upgrading", "upgraded"), ("Install", "Installing", "newly installed"),
        ("Reinstall", "Reinstalling", "reinstalled"), ("Downgrade", "Downgrading", "downgraded"),
        ("Remove", "Removing", "to remove"), ("Replaced", "Replacing", "replaced"),
    ] {
        let mut n = 0;
        for item in items.iter().filter(|item| item["action"] == action) {
            if n == 0 { let _ = writeln!(out, "\n{bold}{title}{reset}"); }
            n += 1;
            let name = item["package"].as_str().unwrap_or_default();
            let source = item["repository"].as_str().unwrap_or_default();
            let source = source.strip_prefix("copr:copr.fedorainfracloud.org:mcc45tr:").unwrap_or(source);
            let _ = writeln!(out, "  {name}  ({source})");
        }
        if n > 0 && action != "Replaced" { counts.push(format!("{n} {summary}")); }
    }
    if let Some(held) = report["retained_packages"].as_array().filter(|v| !v.is_empty()) {
        let _ = writeln!(out, "\n{bold}Kept back{reset}");
        for item in held {
            let reason = item["reason"].as_str().unwrap_or_default().replace('_', " ");
            let _ = writeln!(out, "  {}  ({reason})", item["package"].as_str().unwrap_or_default());
        }
        counts.push(format!("{} kept back", held.len()));
    }
    out.push('\n');
    if let Some(kernel) = report["selected_kernels"].as_str().filter(|s| !s.is_empty()) {
        let _ = writeln!(out, "Kernel  {kernel}");
    }
    if let Some(notice) = report["kernel_update_notice"].as_str().filter(|s| !s.is_empty()) { let _ = writeln!(out, "{notice}"); }
    if report["kernel_activation_pending"] == true { out.push_str("Kernel activation pending. Check sudo uke-control update status before rebooting.\n"); }
    if report["boot_helper"]["required"] == true && report["boot_helper"]["ready"] != true {
        out.push_str(if report["boot_helper"]["provided_by_transaction"] == true { "Boot helper included in this transaction.\n" }
            else { "Required boot helper is unavailable.\n" });
    }
    if report["repository_changes"] == true { out.push_str("The selected Uke repository settings will be updated.\n"); }
    if items.is_empty() { out.push_str("No package changes.\n"); }
    else {
        let sizes = &report["space"];
        let archives = sizes["download_upper_bound_bytes"].as_u64().unwrap_or_default();
        let inbound = sizes["rpm_payload_inbound_bytes"].as_u64().unwrap_or_default();
        let outbound = sizes["rpm_payload_outbound_bytes"].as_u64().unwrap_or_default();
        let change = if inbound >= outbound { "more" } else { "less" };
        let _ = writeln!(out, "Archives  {}   RPM payload  {} {change}", bytes(archives), bytes(inbound.abs_diff(outbound)));
    }
    if !counts.is_empty() { let _ = writeln!(out, "{bold}{}{reset}.", counts.join(", ")); }
    if report["preview_only"] == true { out.push_str("Preview only. No changes applied.\n"); }
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redirected_json_and_dumb_terminals_never_get_a_bar() {
        assert!(interactive(false, true, true, Some("xterm")));
        assert!(!interactive(true, true, true, Some("xterm")));
        assert!(!interactive(false, true, false, None));
        assert!(!interactive(false, false, true, None));
        assert!(!interactive(false, true, true, Some("dumb")));
    }

    #[test]
    fn progress_fits_small_terminals_and_never_claims_early_completion() {
        let label = "Downloading packages";
        for width in 1..=180 {
            for meter in [Meter::Busy, Meter::Download(150, 100), Meter::Count(5, 8)] {
                let row = frame(label, meter, 21, width, false);
                assert!(row.len() < width);
                assert!(!row.contains("100%"));
                assert!(row.is_ascii() && !row.contains('\x1b'));
            }
        }
        let partial = frame("Checking signatures", Meter::Count(3, 4), 5, 80, false);
        assert!(partial.contains("75%") && partial.contains("3/4") && partial.contains('['));
        let complete = frame(label, Meter::Count(4, 4), 4, 80, false);
        assert!(complete.contains("100%"));
        assert!(frame(label, Meter::Download(1024, 2048), 5, 80, false).contains("~50%"));
        assert!(!frame(label, Meter::Busy, 5, 80, false).contains('%'));
        assert_ne!(frame(label, Meter::Busy, 1, 80, false), frame(label, Meter::Busy, 3, 80, false));
    }

    #[test]
    fn disabled_display_preserves_the_original_result_and_runs_once() {
        let ui = Progress::new(true);
        let mut calls = 0;
        let result = ui.download(Path::new("/unused"), 1024, || {
            calls += 1;
            Err::<(), _>("download failed".to_owned())
        });
        assert_eq!(calls, 1);
        assert_eq!(result, Err("download failed".into()));
    }

    #[test]
    fn interactive_review_preserves_every_action_and_kernel_notice() {
        let payload = json!({"channel":"dev","kernel_update_notice":"Pending trial","selected_kernels":"kernel-1",
            "space":{"download_upper_bound_bytes":2097152,"rpm_payload_inbound_bytes":3145728,"rpm_payload_outbound_bytes":1048576},
            "packages":[{"action":"Upgrade","package":"uke-control-2.0","repository":"copr:copr.fedorainfracloud.org:mcc45tr:uke-linux-dev"},
                {"action":"Replaced","package":"uke-control-1.0","repository":"@System"},
                {"action":"Remove","package":"old-1","repository":"@System"},
                {"action":"Downgrade","package":"other-1","repository":"dev"}],
            "retained_packages":[{"package":"kept","reason":"newer_installed"}]});
        let report = review(&payload, false);
        for text in ["uke-control-2.0  (uke-linux-dev)", "uke-control-1.0", "old-1", "other-1", "kept", "newer installed", "Pending trial",
            "kernel-1", "2.0 MiB", "1 upgraded", "1 downgraded", "1 to remove"] {
            assert!(report.contains(text), "{text} missing in {report}");
        }
        assert!(!report.contains("Item 1") && !report.contains('\x1b'));
        let empty = review(&json!({"channel":"dev","packages":[],"retained_packages":[]}), false);
        assert!(empty.contains("No package changes"));
    }
}
