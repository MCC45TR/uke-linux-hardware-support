// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use super::{journal, recent_boots, Boot};
use crate::process::capture_stdout_quiet;

const LIMIT: usize = 128;
const CONSOLE_LIMIT: u64 = 2 * 1024 * 1024;
const FIELDS: &str = "--output-fields=MESSAGE,MESSAGE_ID,UNIT,_SYSTEMD_UNIT,_PID,_TRANSPORT,_SOURCE_MONOTONIC_TIMESTAMP";
const KERNEL: &str = concat!(
    "^Linux version |^Run /init as init process$|^Running in initrd\\.$|^ramoops: using |",
    "^Kernel panic - not syncing:|^Oops:|^Unable to handle kernel |^VFS: Cannot open root device"
);
const STARTING: &str = "7d4958e842da4a758f6c1cdc7b36dcc5";
const STARTED: &str = "39f53479d3a045ac8e11786248231fbf";
const FAILED: &str = "be02cf6855d2428ba40df7e9d022f03d";
const FAILURE_RESULT: &str = "d9b373ed55a64feb8242e02dbe79a49c";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    KernelStarted,
    KernelLaunchedInit,
    InitramfsEntry,
    RamoopsReady,
    RootGuardStarted,
    RootAdmitted,
    RootDeviceReached,
    RootMountStarted,
    RootMounted,
    InitrdRootFsReached,
    SwitchRootStarted,
    UserspaceBasicTarget,
    GraphicalTarget,
    HealthServiceStarted,
    HealthWindowStarted,
    HealthWindowPassed,
    KernelApproved,
    KernelPanic,
    KernelOops,
    RootUnavailable,
    RootGuardFailed,
    RootMountFailed,
    SwitchRootFailed,
    PlymouthFailed,
    HealthRejected,
    HealthServiceFailed,
}

impl Kind {
    fn failure(self) -> bool {
        matches!(self, Self::KernelPanic | Self::KernelOops | Self::RootUnavailable
            | Self::RootGuardFailed | Self::RootMountFailed | Self::SwitchRootFailed | Self::PlymouthFailed
            | Self::HealthRejected | Self::HealthServiceFailed)
    }
}

#[derive(Debug, Eq, PartialEq, Serialize)]
struct Observation {
    kind: Kind,
    monotonic_usec: u64,
}

#[derive(Deserialize)]
struct Entry<'a> {
    #[serde(rename = "_BOOT_ID")]
    boot: &'a str,
    #[serde(rename = "__MONOTONIC_TIMESTAMP")]
    timestamp: &'a str,
    #[serde(rename = "_SOURCE_MONOTONIC_TIMESTAMP")]
    source_timestamp: Option<&'a str>,
    #[serde(rename = "_TRANSPORT")]
    transport: &'a str,
    #[serde(rename = "MESSAGE", borrow)]
    message: Option<std::borrow::Cow<'a, str>>,
    #[serde(rename = "MESSAGE_ID")]
    message_id: Option<&'a str>,
    #[serde(rename = "_PID")]
    pid: Option<&'a str>,
    #[serde(rename = "UNIT")]
    unit: Option<&'a str>,
    #[serde(rename = "_SYSTEMD_UNIT")]
    producer: Option<&'a str>,
}

fn kernel_message(message: &str) -> Option<Kind> {
    Some(match message {
        value if value.starts_with("Linux version ") => Kind::KernelStarted,
        "Run /init as init process" => Kind::KernelLaunchedInit,
        "Running in initrd." => Kind::InitramfsEntry,
        value if value.starts_with("ramoops: using ") => Kind::RamoopsReady,
        value if value.starts_with("Kernel panic - not syncing:") => Kind::KernelPanic,
        value if value.starts_with("Oops:") || value.starts_with("Unable to handle kernel ") => Kind::KernelOops,
        value if value.starts_with("VFS: Cannot open root device") => Kind::RootUnavailable,
        _ => return None,
    })
}

fn manager_message(unit: &str, id: &str) -> Option<Kind> {
    Some(match (unit, id) {
        ("uke-root-guard.service", STARTING) => Kind::RootGuardStarted,
        ("uke-root-guard.service", FAILED | FAILURE_RESULT) => Kind::RootGuardFailed,
        ("initrd-root-device.target", STARTED) => Kind::RootDeviceReached,
        ("sysroot.mount", STARTING) => Kind::RootMountStarted,
        ("sysroot.mount", STARTED) => Kind::RootMounted,
        ("sysroot.mount", FAILED | FAILURE_RESULT) => Kind::RootMountFailed,
        ("initrd-root-fs.target", STARTED) => Kind::InitrdRootFsReached,
        ("initrd-switch-root.service", STARTING) => Kind::SwitchRootStarted,
        ("initrd-switch-root.service", FAILED | FAILURE_RESULT) => Kind::SwitchRootFailed,
        ("basic.target", STARTED) => Kind::UserspaceBasicTarget,
        ("graphical.target", STARTED) => Kind::GraphicalTarget,
        ("uke-userdata-accept.service", STARTING) => Kind::HealthServiceStarted,
        ("uke-userdata-accept.service", FAILED | FAILURE_RESULT) => Kind::HealthServiceFailed,
        ("plymouth-start.service", FAILED | FAILURE_RESULT) => Kind::PlymouthFailed,
        _ => return None,
    })
}

impl Entry<'_> {
    fn classify(&self) -> Option<Kind> {
        let message = self.message.as_deref().unwrap_or_default();
        if self.transport == "kernel" {
            return kernel_message(message);
        }
        if self.transport == "journal" && self.pid == Some("1") {
            return manager_message(self.unit?, self.message_id?);
        }
        if self.transport != "stdout" { return None; }
        match self.producer? {
            "uke-root-guard.service" if message.starts_with("UKE_ROOT_ADMITTED: ") => Some(Kind::RootAdmitted),
            "uke-root-guard.service" if message.starts_with("UKE_ROOT_REJECTED: ") => Some(Kind::RootGuardFailed),
            "uke-userdata-accept.service" => match message {
                "Healthy kernel accepted userdata kernel in slot a"
                | "Healthy kernel accepted userdata kernel in slot b" => Some(Kind::KernelApproved),
                other => match other.strip_prefix("UKE_KERNEL_HEALTH schema=1 verdict=")?.split_ascii_whitespace().next()? {
                    "observing" => Some(Kind::HealthWindowStarted),
                    "healthy-unapproved" => Some(Kind::HealthWindowPassed),
                    "rejected" => Some(Kind::HealthRejected),
                    _ => None,
                },
            },
            _ => None,
        }
    }

    fn monotonic(&self) -> Option<u64> {
        let received = self.timestamp.parse::<u64>().ok()?;
        let origin = self.source_timestamp.and_then(|value| value.parse::<u64>().ok());
        Some(origin.filter(|stamp| *stamp <= received).unwrap_or(received))
    }
}

fn release(message: &str) -> Option<&str> {
    let token = message.strip_prefix("Linux version ")?.split_ascii_whitespace().next()?;
    (!token.is_empty() && token.len() <= 96 && token.as_bytes()[0].is_ascii_alphanumeric()
        && token.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))).then_some(token)
}

#[derive(Default, Serialize)]
struct Coverage {
    readable: bool,
    clipped: bool,
    invalid_entries: usize,
}

fn collect_entries(boot: &Boot, data: &[u8], kernel: &mut Option<(u64, String)>,
    observations: &mut Vec<Observation>) -> Coverage
{
    let mut coverage = Coverage { readable: true, ..Coverage::default() };
    for (index, line) in data.split_inclusive(|&byte| byte == b'\n').enumerate() {
        if index == LIMIT {
            coverage.clipped = true;
            break;
        }
        let entry = serde_json::from_slice::<Entry<'_>>(line).ok().filter(|entry| entry.boot == boot.boot_id);
        let Some((entry, stamp)) = entry.and_then(|entry| {
            let stamp = entry.monotonic()?;
            Some((entry, stamp))
        }) else {
            coverage.invalid_entries += 1;
            continue;
        };
        if let Some(kind) = entry.classify() {
            if kind == Kind::KernelStarted && kernel.as_ref().is_none_or(|(previous, _)| stamp < *previous) {
                if let Some(token) = entry.message.as_deref().and_then(release) {
                    *kernel = Some((stamp, token.to_owned()));
                }
            }
            observations.push(Observation { kind, monotonic_usec: stamp });
        }
    }
    coverage
}

fn finish_timeline(mut events: Vec<Observation>) -> Vec<Observation> {
    let handoff = events.iter().filter(|entry| entry.kind == Kind::SwitchRootStarted)
        .map(|entry| entry.monotonic_usec).min();
    events.retain(|entry| entry.kind != Kind::UserspaceBasicTarget
        || handoff.is_some_and(|start| entry.monotonic_usec > start));
    events.sort_by_key(|entry| entry.monotonic_usec);
    events.dedup();
    events
}

fn query(boot: &Boot, filters: &[&str], kernel: &mut Option<(u64, String)>,
    observations: &mut Vec<Observation>) -> Coverage
{
    let mut command = journal();
    command.args(["--boot", &boot.boot_id, "--reverse", FIELDS, &format!("--lines={}", LIMIT + 1)])
        .args(filters);
    match capture_stdout_quiet(&mut command, Duration::from_secs(3), 256 * 1024) {
        Ok((status, data)) if status.success() => collect_entries(boot, &data, kernel, observations),
        _ => Coverage::default(),
    }
}

#[derive(Default, Serialize)]
struct Pstore {
    readable: bool,
    clipped: bool,
    panic_fragments: usize,
    oops_fragments: usize,
    unknown_fragments: usize,
    console_retained: bool,
    console_observations: Vec<Kind>,
}

fn ramoops_name(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|suffix|
        !suffix.is_empty() && suffix.len() <= 20 && suffix.bytes().all(|byte| byte.is_ascii_digit()))
}

fn console_observations(data: &[u8]) -> Vec<Kind> {
    let mut observations = Vec::new();
    // The console can start or end in the middle of a line after a reset.
    for line in data.split_inclusive(|&byte| byte == b'\n') {
        let Some(line) = line.strip_suffix(b"\n").and_then(|line| std::str::from_utf8(line).ok()) else { continue; };
        let message = line.split_once("] ").and_then(|(prefix, message)| {
            let stamp = prefix.strip_prefix('[')?.trim_ascii();
            (!stamp.is_empty() && stamp.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')).then_some(message)
        }).unwrap_or(line);
        if let Some(kind) = kernel_message(message).filter(|kind| !observations.contains(kind)) {
            observations.push(kind);
        }
    }
    observations
}

fn pstore(path: &Path) -> Pstore {
    let Ok(entries) = fs::read_dir(path) else { return Pstore::default(); };
    let mut report = Pstore { readable: true, ..Pstore::default() };
    for (index, entry) in entries.enumerate() {
        if index == 32 {
            report.clipped = true;
            break;
        }
        let Ok(entry) = entry else { report.clipped = true; break; };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue; };
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) { continue; }
        let open = || OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(entry.path());
        if name == "console-ramoops-0" {
            report.console_retained = true;
            let mut bytes = Vec::new();
            if open().and_then(|file| file.take(CONSOLE_LIMIT + 1).read_to_end(&mut bytes)).is_ok() {
                report.clipped |= bytes.len() as u64 > CONSOLE_LIMIT;
                bytes.truncate(CONSOLE_LIMIT as usize);
                report.console_observations = console_observations(&bytes);
            } else {
                report.clipped = true;
            }
        } else if ramoops_name(name, "dmesg-ramoops-") {
            let mut bytes = [0; 96];
            let header = open().and_then(|mut file| file.read(&mut bytes)).ok()
                .map(|count| &bytes[..count]).unwrap_or_default();
            if header.starts_with(b"Panic#") { report.panic_fragments += 1; }
            else if header.starts_with(b"Oops#") { report.oops_fragments += 1; }
            else { report.unknown_fragments += 1; }
        }
    }
    report
}

pub fn boot_health(previous: bool) -> Value {
    let boot_offset = if previous { -1 } else { 0 };
    let boots = recent_boots();
    let boot = boots.as_ref().ok().and_then(|boots| boots.iter().find(|boot| boot.index == boot_offset));
    let mut kernel = None;
    let mut events = Vec::new();
    let (kernel_coverage, manager_coverage) = if let Some(boot) = boot {
        let before = query(boot, &["--grep", KERNEL, "_TRANSPORT=kernel"], &mut kernel, &mut events);
        let units = query(boot, &[
            "_PID=1", "UNIT=uke-root-guard.service", "UNIT=initrd-root-device.target", "UNIT=sysroot.mount",
            "UNIT=initrd-root-fs.target", "UNIT=initrd-switch-root.service", "UNIT=basic.target",
            "UNIT=graphical.target", "UNIT=plymouth-start.service", "UNIT=uke-userdata-accept.service",
            "+", "_SYSTEMD_UNIT=uke-root-guard.service", "_SYSTEMD_UNIT=uke-userdata-accept.service",
        ], &mut kernel, &mut events);
        (before, units)
    } else { (Coverage::default(), Coverage::default()) };
    let events = finish_timeline(events);
    let last_milestone = events.iter().rev().find(|event| !event.kind.failure());
    let last_failure = events.iter().rev().find(|event| event.kind.failure());
    let journal = if boot.is_some() { "retained" } else if boots.is_ok() { "not_retained" } else { "unavailable" };
    json!({
        "schema": "org.uke.control.boot-health.v1",
        "boot_offset": boot_offset,
        "journal": journal,
        "kernel_release": kernel.map(|(_, release)| release),
        "journal_coverage": {"kernel": kernel_coverage, "userspace": manager_coverage},
        "last_milestone": last_milestone,
        "last_failure": last_failure,
        "timeline": events,
        "retained_pstore": {
            "boot_association": "unknown",
            "live": pstore(Path::new("/sys/fs/pstore")),
            "archived": pstore(Path::new("/var/lib/systemd/pstore")),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: &str = "11111111111111111111111111111111";

    fn read_test(entries: &[Value]) -> (Coverage, Option<(u64, String)>, Vec<Observation>) {
        let boot = Boot { index: 0, boot_id: BOOT.into() };
        let text = entries.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
        let mut release = None;
        let mut events = Vec::new();
        let coverage = collect_entries(&boot, text.as_bytes(), &mut release, &mut events);
        (coverage, release, finish_timeline(events))
    }

    fn manager(time: &str, unit: &str, message_id: &str) -> Value {
        json!({
            "_BOOT_ID": BOOT, "__MONOTONIC_TIMESTAMP": time, "_TRANSPORT": "journal",
            "_PID": "1", "UNIT": unit, "MESSAGE_ID": message_id, "MESSAGE": "Localized status"
        })
    }

    fn stdout(time: &str, unit: &str, message: &str) -> Value {
        json!({
            "_BOOT_ID": BOOT, "__MONOTONIC_TIMESTAMP": time, "_TRANSPORT": "stdout",
            "_SYSTEMD_UNIT": unit, "MESSAGE": message,
        })
    }

    #[test]
    fn orders_early_phases_and_uses_the_original_kernel_timestamp() {
        let input = [
            manager("43000000", "graphical.target", STARTED),
            stdout("42000000", "uke-userdata-accept.service", "Healthy kernel accepted userdata kernel in slot b"),
            stdout("41000000", "uke-userdata-accept.service", "UKE_KERNEL_HEALTH schema=1 verdict=healthy-unapproved detail=private"),
            manager("8500000", "uke-userdata-accept.service", STARTING),
            manager("5800000", "basic.target", STARTED),
            manager("2500000", "initrd-switch-root.service", STARTING),
            manager("2321000", "initrd-root-fs.target", STARTED),
            manager("2320000", "sysroot.mount", STARTED),
            manager("2290000", "sysroot.mount", STARTING),
            manager("2280000", "initrd-root-device.target", STARTED),
            stdout("2100000", "uke-root-guard.service", "UKE_ROOT_ADMITTED: private disk identity"),
            manager("1800000", "basic.target", STARTED),
            manager("1300000", "uke-root-guard.service", STARTING),
            json!({"_BOOT_ID":BOOT,"__MONOTONIC_TIMESTAMP":"810000","_SOURCE_MONOTONIC_TIMESTAMP":"650000",
                "_TRANSPORT":"kernel","MESSAGE":"Running in initrd."}),
            json!({"_BOOT_ID":BOOT,"__MONOTONIC_TIMESTAMP":"790000","_SOURCE_MONOTONIC_TIMESTAMP":"0",
                "_TRANSPORT":"kernel","MESSAGE":"Linux version 7.3.7-20-unstable (private builder)"}),
        ];
        let (coverage, kernel, timeline) = read_test(&input);
        assert!(coverage.readable && !coverage.clipped && coverage.invalid_entries == 0);
        assert_eq!(kernel, Some((0, "7.3.7-20-unstable".into())));
        assert_eq!(timeline.iter().map(|event| event.kind).collect::<Vec<_>>(),
            [Kind::KernelStarted, Kind::InitramfsEntry, Kind::RootGuardStarted, Kind::RootAdmitted,
                Kind::RootDeviceReached, Kind::RootMountStarted, Kind::RootMounted, Kind::InitrdRootFsReached, Kind::SwitchRootStarted,
                Kind::UserspaceBasicTarget, Kind::HealthServiceStarted, Kind::HealthWindowPassed,
                Kind::KernelApproved, Kind::GraphicalTarget]);
        let output = serde_json::to_string(&timeline).unwrap();
        assert!(!output.contains("private") && !output.contains(BOOT));
    }

    #[test]
    fn reports_a_stopped_initrd_without_claiming_a_reboot_outcome() {
        let (_, _, events) = read_test(&[
            manager("10", "uke-root-guard.service", STARTING),
            manager("20", "uke-root-guard.service", FAILED),
            manager("21", "plymouth-start.service", FAILURE_RESULT),
        ]);
        assert_eq!(events.len(), 3);
        assert_eq!(events[1].kind, Kind::RootGuardFailed);
        assert_eq!(events[2].kind, Kind::PlymouthFailed);
        assert!(events[1].kind.failure() && events[2].kind.failure());
    }

    #[test]
    fn rejects_wrong_boot_and_untrusted_milestones() {
        let mut foreign = manager("100", "graphical.target", STARTED);
        foreign["_BOOT_ID"] = json!("22222222222222222222222222222222");
        let mut fake_manager = manager("20", "plymouth-start.service", FAILED);
        fake_manager["_PID"] = json!("50");
        let input = [
            foreign,
            fake_manager,
            stdout("21", "another.service", "Kernel panic - not syncing: injected"),
            stdout("22", "another.service", "Healthy kernel accepted userdata kernel in slot a"),
            json!({"_BOOT_ID":BOOT,"__MONOTONIC_TIMESTAMP":"40","_TRANSPORT":"kernel","MESSAGE":"Kernel panic - not syncing: text"}),
            stdout("50", "uke-userdata-accept.service", "UKE_KERNEL_HEALTH schema=1 verdict=rejected"),
        ];
        let (coverage, _, events) = read_test(&input);
        assert_eq!(coverage.invalid_entries, 1);
        assert_eq!(events.iter().map(|event| event.kind).collect::<Vec<_>>(),
            [Kind::KernelPanic, Kind::HealthRejected]);
    }

    #[test]
    fn reports_clipping_without_guessing_an_early_phase() {
        let repeated = vec![manager("10", "basic.target", STARTED); LIMIT + 1];
        let (coverage, kernel, events) = read_test(&repeated);
        assert!(coverage.clipped);
        assert!(kernel.is_none() && events.is_empty());
    }

    #[test]
    fn pstore_only_reads_regular_numbered_ramoops_files() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("uke-boot-health-pstore-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("dmesg-ramoops-0"), "Panic#1 Part1\nprivate").unwrap();
        fs::write(root.join("dmesg-ramoops-1"), "Oops#2 Part1\nprivate").unwrap();
        fs::write(root.join("dmesg-ramoops-2"), "retained without a classified header").unwrap();
        fs::write(root.join("console-ramoops-0"), concat!("[    0.000000] Linux version private\n",
            "[    0.589000] Running in initrd.\n", "[    0.909000] Kernel panic - not syncing: private\n",
            "[    0.910000] Oops: truncated")).unwrap();
        fs::write(root.join("dmesg-ramoops-test"), "Panic#3 Part1").unwrap();
        symlink(root.join("dmesg-ramoops-0"), root.join("dmesg-ramoops-3")).unwrap();
        let evidence = pstore(&root);
        fs::remove_dir_all(root).unwrap();
        assert!(evidence.readable && !evidence.clipped && evidence.console_retained);
        assert_eq!((evidence.panic_fragments, evidence.oops_fragments, evidence.unknown_fragments), (1, 1, 1));
        assert_eq!(evidence.console_observations, [Kind::KernelStarted, Kind::InitramfsEntry, Kind::KernelPanic]);
        assert!(!serde_json::to_string(&evidence).unwrap().contains("private"));
    }
}
