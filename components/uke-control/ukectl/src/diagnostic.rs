// SPDX-License-Identifier: MIT

use crate::{collection, diagnostic_jobs as jobs, output, process};
pub use crate::diagnostic_events::event_summary;
pub use crate::diagnostic_events::boot_health::boot_health;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::Write;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const TOTAL: usize = 256 * collection::MIB;
const MAX_JOB: usize = 8 * collection::MIB;
const TAIL: usize = 512;
const MAX_FILE: u64 = 65_536;
const MAX_MATCHES: usize = 4096;

pub fn help() -> String {
    format!("Usage: uke-control diagnostics TOPIC\nTopics: all {}\n\
        Use uke-control diagnostics boot-events --json for recent kernel event counts on stdout.\n\n\
        Saves uke-diagnostic-TOPIC.log in the current directory with mode 0600.\n\
        Use sudo for system logs; existing output is never overwritten.\n\
        Reports are private and are not uploaded. Optional tools are not installed automatically.\n", jobs::TOPICS.join(" "))
}

struct Log {
    file: File,
    bytes: usize,
    deadline: Instant,
    ok: u32,
    failed: u32,
    bounded: bool,
}

impl Log {
    fn remaining(&self) -> Result<usize, String> {
        let available = collection::available(&self.file)?.saturating_sub(collection::DISK_RESERVE);
        let available = (available as usize).saturating_sub(TAIL);
        Ok(available.min((TOTAL - TAIL).saturating_sub(self.bytes)))
    }

    fn permits(&mut self) -> Result<bool, String> {
        self.bounded |= Instant::now() >= self.deadline || self.remaining()? == 0;
        Ok(!self.bounded)
    }

    fn text(&mut self, message: &str) -> Result<(), String> {
        self.write(message.as_bytes())
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.bounded { return Ok(()); }
        if bytes.len() > (TOTAL - TAIL).saturating_sub(self.bytes) {
            self.bounded = true;
            return Ok(());
        }
        self.file.write_all(bytes).map_err(|error| format!("Diagnostic log write failed: {error}"))?;
        self.bytes += bytes.len();
        Ok(())
    }

    fn raw(&mut self, bytes: &[u8], allowance: usize) -> Result<(), String> {
        let mut written = 0;
        let mut buffer = Vec::with_capacity(4096 * 4);
        for chunk in bytes.chunks(4096) {
            for &byte in chunk {
                let escaped = escape(byte);
                let data = escaped.as_ref().map_or(std::slice::from_ref(&byte), |value| &value[..]);
                if written + buffer.len() + data.len() > allowance {
                    self.write(&buffer)?;
                    self.bounded = true;
                    return Ok(());
                }
                buffer.extend_from_slice(data);
            }
            written += buffer.len();
            self.write(&buffer)?;
            buffer.clear();
        }
        Ok(())
    }

    fn run(&mut self, topic: &str, label: &str, args: &[&OsStr]) -> Result<(), String> {
        if !self.permits()? { return Ok(()); }
        let [program, arguments @ ..] = args else { return Err("No diagnostic collector program".into()) };
        let mut command_line = format!("\n===== {topic} / {label} =====\nCommand:");
        for argument in args {
            command_line.push(' ');
            output::quote(&mut command_line, &argument.to_string_lossy());
        }
        command_line.push('\n');
        self.text(&command_line)?;
        let began = Instant::now();
        let time = self.deadline.saturating_duration_since(began).min(Duration::from_secs(20));
        let allowance = self.remaining()?;
        if self.bounded || time.is_zero() || allowance == 0 {
            self.bounded = true;
            return Ok(());
        }
        let executable = if *program == OsStr::new("/usr/bin/ukectl") { OsStr::new("/proc/self/exe") } else { program };
        let report = process::bounded_report(Command::new(executable).args(arguments), time, MAX_JOB.min(allowance));
        self.raw(&report.output, allowance)?;
        self.text(&format!("\n[exit={} elapsed_ms={}]\n", report.status, began.elapsed().as_millis()))?;
        if report.status == 0 { self.ok += 1; } else { self.failed += 1; }
        Ok(())
    }

    fn command(&mut self, topic: &str, label: &str, args: &[&str]) -> Result<(), String> {
        self.run(topic, label, &args.iter().map(OsStr::new).collect::<Vec<_>>())
    }

    fn path_pattern(&mut self, topic: &str, pattern: &str) -> Result<(), String> {
        if !self.permits()? { return Ok(()); }
        let glob = Matches::open(pattern)?;
        if glob.status != 0 {
            self.text(&format!("\n===== {topic} / {pattern} =====\n[unavailable: no matching files or glob error={}]\n", glob.status))?;
            self.failed += 1;
            return Ok(());
        }
        let mut args: Vec<&OsStr> = ["/usr/bin/head", "-v", "-c", "65536", "--"].into_iter().map(OsStr::new).collect();
        let mut long = Vec::new();
        let mut nonregular = 0;
        for file in glob.paths() {
            let path = Path::new(OsStr::from_bytes(file.to_bytes()));
            // Sysfs links may address devices elsewhere in sysfs. Reject targets
            // outside sysfs before following a matched attribute path.
            if path.starts_with("/sys") && !path.canonicalize().is_ok_and(|target| target.starts_with("/sys")) {
                nonregular += 1;
                continue;
            }
            match fs::metadata(path) {
                Ok(info) if info.is_file() => {
                    if info.len() >= MAX_FILE { long.push(path.as_os_str()); }
                    args.push(path.as_os_str());
                }
                _ => nonregular += 1,
            }
        }
        if args.len() > 5 {
            self.run(topic, pattern, &args)?;
        }
        if nonregular != 0 {
            self.text(&format!("[unavailable: {nonregular} matches are missing or are not admitted regular files]\n"))?;
            self.failed += 1;
        }
        if glob.data.gl_pathc > MAX_MATCHES {
            self.text("[file match limit reached]\n")?;
            self.failed += 1;
        }
        for name in long {
            self.text("[file may be truncated at 65536 bytes: ")?;
            self.raw(name.as_bytes(), self.remaining()?)?;
            self.text("]\n")?;
        }
        Ok(())
    }
}

struct Matches {
    data: libc::glob_t,
    status: libc::c_int,
}

impl Matches {
    fn open(pattern: &str) -> Result<Self, String> {
        let text = CString::new(pattern).map_err(|_| "Invalid diagnostic pattern")?;
        let mut data = MaybeUninit::<libc::glob_t>::zeroed();
        // The input expression is fixed and globfree releases the resulting allocation.
        let status = unsafe { libc::glob(text.as_ptr(), libc::GLOB_NOSORT | libc::GLOB_BRACE, None, data.as_mut_ptr()) };
        Ok(Self { data: unsafe { data.assume_init() }, status })
    }

    fn paths(&self) -> impl Iterator<Item = &CStr> {
        let count = if self.data.gl_pathv.is_null() { 0 } else { self.data.gl_pathc.min(MAX_MATCHES) };
        (0..count).filter_map(|index| {
            let path = unsafe { *self.data.gl_pathv.add(index) };
            (!path.is_null()).then(|| unsafe { CStr::from_ptr(path) })
        })
    }
}

impl Drop for Matches {
    fn drop(&mut self) { unsafe { libc::globfree(&mut self.data); } }
}

fn escape(byte: u8) -> Option<[u8; 4]> {
    if byte == 127 || (byte < 32 && !matches!(byte, b'\t' | b'\n')) {
        let digits = b"0123456789abcdef";
        return Some([b'\\', b'x', digits[usize::from(byte >> 4)], digits[usize::from(byte & 15)]]);
    }
    None
}

fn collectors(log: &mut Log, selected: &str) -> Result<(), String> {
    let includes = |topic| selected == "all" || selected == topic;
    log.command("context", "Operating system", &["/usr/bin/cat", "/etc/os-release"])?;
    log.command("context", "Running kernel", &["/usr/bin/uname", "-a"])?;
    log.command("context", "Collector package", &["/usr/bin/rpm", "-q", "uke-control"])?;
    for &(topic, label, command) in jobs::COMMANDS {
        if includes(topic) { log.command(topic, label, command)?; }
    }
    for &(topic, patterns) in jobs::FILES {
        if includes(topic) {
            for pattern in patterns { log.path_pattern(topic, pattern)?; }
        }
    }
    for &(topic, path) in jobs::MOBILE_FILES {
        if includes(topic) && Path::new(path).is_file() { log.path_pattern(topic, path)?; }
    }
    for &(topic, unit) in jobs::UNITS {
        if !includes(topic) { continue; }
        log.command(topic, &format!("Service state: {unit}"),
            &["/usr/bin/systemctl", "status", unit, "--no-pager", "--full", "--lines=30"])?;
        log.command(topic, &format!("Service journal: {unit}"),
            &["/usr/bin/journalctl", "-b", "-u", unit, "--no-pager", "-n", "10000"])?;
    }
    for &(topic, filter) in jobs::KERNEL_FILTERS {
        if includes(topic) {
            log.command(topic, "Related kernel journal",
                &["/usr/bin/journalctl", "-k", "-b", "--no-pager", "--case-sensitive=no", "--grep", filter, "-n", "30000"])?;
        }
    }
    for &(topic, paths) in jobs::SUBSYSTEMS {
        if includes(topic) {
            let mut command = vec!["/usr/bin/ls", "-l"];
            command.extend_from_slice(paths);
            log.command(topic, "Subsystem device paths", &command)?;
        }
    }
    Ok(())
}

pub fn command(args: &[OsString]) -> Result<Option<String>, String> {
    if args.is_empty() || matches!(args, [option] if option == "--help" || option == "help") {
        print!("{}", help());
        return Ok(None);
    }
    let [topic] = args else { return Err("Expected one diagnostic topic; use uke-control diagnostics --help".into()) };
    let topic = topic.to_str().filter(|topic| *topic == "all" || jobs::TOPICS.contains(topic))
        .ok_or("Unknown diagnostic topic; use uke-control diagnostics --help")?;
    let directory = File::open(".").map_err(|_| "Cannot inspect diagnostic output directory")?;
    if collection::available(&directory)? <= collection::DISK_RESERVE + TAIL as u64 {
        return Err("Insufficient space or inodes for a diagnostic log and the filesystem reserve".into());
    }
    eprintln!("Collecting diagnostic {topic}; the log is private. Optional collectors may be unavailable.");
    let name = format!("uke-diagnostic-{topic}.log");
    let file = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW)
        .open(&name).map_err(|error| format!("Cannot create {name}: {error}. Existing reports are never overwritten; move the old file before retrying."))?;
    file.set_permissions(Permissions::from_mode(0o600)).map_err(|_| "Cannot protect diagnostic log")?;
    let mut log = Log { file, bytes: 0, deadline: Instant::now() + Duration::from_secs(900),
        ok: 0, failed: 0, bounded: false };
    let date = collection::utc_now()?;
    // geteuid has no pointer parameters.
    let uid = unsafe { libc::geteuid() };
    log.text(&format!("Uke Control diagnostic {}\nUTC: {date}\nTopic: {topic}\nEffective UID: {uid}\n\
        PRIVATE LOCAL LOG: may contain IP/MAC addresses, host/user names, device identifiers, repository URLs and journal contents. Review before sharing. No upload is performed.\n\
        Collection: IN PROGRESS until the final COLLECTION COMPLETE marker.\n\
        No active scan, pairing, stream, suspend, firmware control request, device setting or package transaction is requested.\n\
        Limits: 20 seconds and 8 MiB per command; 256 MiB and 15 minutes overall. Files: first 65536 bytes each, 4096 matches per pattern. Sysfs file sizes may not indicate truncation. Truncation and failures are recorded.\n\
        Missing tools, permissions, services and cached repository metadata remain unavailable. Collection success does not establish hardware support.\n\
        User-session tools use this process's existing session; sudo may have no desktop/audio session.\n", env!("CARGO_PKG_VERSION")))?;
    collectors(&mut log, topic)?;
    let bounded = if log.bounded { "yes; remaining collectors skipped" } else { "no" };
    writeln!(log.file, "\nCOLLECTION COMPLETE\nSuccessful collectors: {}\nUnavailable/failed collectors: {}\nOverall limit reached: {bounded}\nReview individual exit codes; missing data and bounded output are not device test results.",
        log.ok, log.failed).map_err(|error| format!("Diagnostic log write failed: {error}"))?;
    log.file.sync_all().map_err(|_| "Cannot sync diagnostic log")?;
    Ok(Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_safe_collector_arguments_and_exact_native_reentry_points() {
        assert_eq!(jobs::TOPICS.len(), 19);
        let native: Vec<_> = jobs::COMMANDS.iter()
            .filter_map(|(_, _, args)| args.strip_prefix(&["/usr/bin/ukectl"]))
            .collect();
        let expected: &[&[&str]] = &[
            &["hardware", "status"],
            &["sensors", "inventory"],
            &["display", "sensor"],
            &["wake", "status"],
            &["usb", "status"],
            &["display", "bits"],
            &["display", "compression"],
            &["hardware", "ufs-health", "--json"],
            &["firmware", "status"],
        ];
        assert_eq!(native.as_slice(), expected);
        assert!(jobs::COMMANDS.iter().all(|(_, _, args)| args[0].starts_with("/usr/")));
        for (_, _, args) in jobs::COMMANDS.iter().filter(|(_, _, args)| args[0] == "/usr/bin/dnf5") {
            assert!(args[1] == "--cacheonly" || *args == ["/usr/bin/dnf5", "--version"]);
        }
        assert_eq!(escape(0), Some(*b"\\x00"));
        assert_eq!(escape(127), Some(*b"\\x7f"));
        assert_eq!(escape(b'\n'), None);
    }
}
