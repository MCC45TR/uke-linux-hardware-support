// SPDX-License-Identifier: MIT
//! Read-only observations. No provider starts, reboot requests or storage decisions.
use super::{Bus, Command, Duration, Instant, Path, PROPERTIES};
use crate::process::capture_stdout_quiet;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

const RUN: &str = "/run/uke-splash";
const RESULTS: &str = "/var/lib/uke-splash";
const PK: &str = "/var/lib/PackageKit/offline-update-competed"; // PackageKit's public spelling
const DNF: &str = "/usr/lib/sysimage/libdnf5/offline";
const LOGIN: &std::ffi::CStr = c"org.freedesktop.login1";
const MANAGER: &std::ffi::CStr = c"org.freedesktop.login1.Manager";
const LOGIN_PATH: &std::ffi::CStr = c"/org/freedesktop/login1";
const LIMIT: Duration = Duration::from_millis(100);

fn trusted(meta: &fs::Metadata) -> bool {
    meta.uid() == 0 && meta.mode() & 0o022 == 0
}

fn read(path: impl AsRef<Path>, max: usize) -> Option<(String, String)> {
    let path = path.as_ref();
    if path.starts_with(RUN) || path.starts_with(RESULTS) {
        let dir = path.parent()?.symlink_metadata().ok()?;
        if !dir.is_dir() || !trusted(&dir) {
            return None;
        }
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let m = file.metadata().ok()?;
    if !trusted(&m) || !m.is_file() || m.len() > max as u64 {
        return None;
    }
    let mut text = String::new();
    file.take(max as u64 + 1).read_to_string(&mut text).ok()?;
    if text.len() > max {
        return None;
    }
    Some((
        text,
        format!("{}-{}-{}-{}", m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    ))
}

fn save(dir: &str, key: &str, value: &str) -> io::Result<()> {
    let dir = Path::new(dir);
    match fs::create_dir(dir) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || !trusted(&meta) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // Root-owned direct children of /run and /var/lib. Keep internal records
    // private even when a provider has a restrictive per-service umask.
    if meta.mode() & 0o777 != 0o755 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    }
    let tmp = dir.join(format!(".{key}.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        writeln!(file, "{value}")?;
        if matches!(key, "result" | "preparation") {
            file.set_permissions(fs::Permissions::from_mode(0o644))?;
            if key == "result" {
                file.sync_data()?;
            }
        }
        fs::rename(&tmp, dir.join(key))?;
        if key == "result" {
            fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn send(name: &str) {
    let _ = capture_stdout_quiet(
        Command::new("/usr/bin/plymouth").args(["update", &format!("--status=uke-event:{name}")]),
        LIMIT,
        256,
    );
}

fn event(name: &str) {
    let _ = save(RUN, "event", name);
    send(name);
}

fn value<'a>(text: &'a str, section: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    let mut found = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == section;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                if found.is_some() {
                    return None;
                }
                found = Some(v.trim());
            }
        }
    }
    found
}

fn dnf_stage(text: &str) -> Option<&'static str> {
    let field = |key| value(text, "[offline-transaction-state]", key);
    match field("status")? {
        "\"ready\"" | "'ready'" => (),
        _ => return None,
    }
    Some(match field("verb") {
        Some("\"system-upgrade download\"" | "'system-upgrade download'") => "upgrade",
        _ => "install",
    })
}

fn provider() -> Option<(&'static str, &'static str)> {
    // Follow only a root-created trigger pointing at the provider's actual input.
    let trigger = ["/system-update", "/etc/system-update"]
        .into_iter()
        .find(|p| fs::symlink_metadata(p).is_ok())?;
    let meta = fs::symlink_metadata(trigger).ok()?;
    if !meta.is_symlink() || meta.uid() != 0 {
        return None;
    }
    let target = fs::canonicalize(trigger).ok()?;
    if !trusted(&target.metadata().ok()?) {
        return None;
    }
    Some(match target.to_str()? {
        DNF => (
            "dnf",
            dnf_stage(&read(target.join("offline-transaction-state.toml"), 65536)?.0)?,
        ),
        "/var/lib/PackageKit/prepared-update" => ("pk", "install"),
        "/var/lib/PackageKit/prepared-upgrade" => ("pk", "upgrade"),
        _ => return None,
    })
}

fn preparation_status(owner: Option<(&str, &str)>, dnf: &str, pk: bool) -> Option<&'static str> {
    if let Some((name, _)) = owner {
        return Some(if name == "dnf" {
            "DNF5 update scheduled for the next restart."
        } else {
            "PackageKit update scheduled for the next restart."
        });
    }
    let status = value(dnf, "[offline-transaction-state]", "status");
    match status {
        Some("'download-incomplete'" | "\"download-incomplete\"") => Some("DNF5 download incomplete."),
        Some("'download-complete'" | "'ready'" | "\"download-complete\"" | "\"ready\"") => {
            Some("DNF5 packages downloaded. No restart scheduled.")
        }
        _ if pk => Some("PackageKit update prepared. No restart scheduled."),
        _ => None,
    }
}

// Only count explicit inbound entries. Outgoing RPM replacements are separate
// rows in libdnf5 and must never double the package count.
fn dnf_count(text: &str) -> Option<usize> {
    let document = crate::state::strict_json(text.as_bytes(), 12).ok()?;
    if document["version"] != "1.0" {
        return None;
    }
    let rows = document["rpms"].as_array()?;
    if rows.len() > 32768 {
        return None;
    }
    let mut inbound = std::collections::BTreeSet::new();
    for row in rows {
        let id = row["nevra"].as_str().filter(|v| !v.is_empty())?;
        match row["action"].as_str()? {
            "Install" | "Upgrade" | "Downgrade" | "Reinstall" => {
                if !inbound.insert(id) {
                    return None;
                }
            }
            "Replaced" | "Remove" => (),
            _ => return None,
        }
    }
    (!inbound.is_empty()).then_some(inbound.len())
}

fn pk_count(text: &str) -> Option<usize> {
    // PackageKit 1.4 prepared_ids uses GKeyFile with a comma separator.
    // Do not guess if quoting, escaping or an older format is encountered.
    let items = value(text, "[update]", "prepared_ids")?;
    if items.contains('\\') {
        return None;
    }
    let mut ids = std::collections::BTreeSet::new();
    for id in items.split_terminator(',') {
        let mut fields = id.split(';');
        if !(0..3).all(|_| fields.next().is_some_and(|v| !v.is_empty()))
            || fields.next().is_none()
            || fields.next().is_some()
            || !ids.insert(id)
            || ids.len() > 32768
        {
            return None;
        }
    }
    (!ids.is_empty()).then_some(ids.len())
}

fn preparation() {
    let dnf = read(format!("{DNF}/offline-transaction-state.toml"), 65536);
    let pk = [
        "/var/lib/PackageKit/prepared-update",
        "/var/lib/PackageKit/prepared-upgrade",
    ]
    .iter()
    .any(|p| fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && trusted(&m) && m.len() > 0));
    let owner = provider();
    let state = dnf.as_ref().map_or("", |d| &d.0);
    let mut status = preparation_status(owner, state, pk)
        .unwrap_or_default()
        .to_owned();
    let count = match owner {
        Some(("pk", "upgrade")) => None,
        Some(("pk", "install")) => {
            read("/var/lib/PackageKit/prepared-update", 1 << 20).and_then(|p| pk_count(&p.0))
        }
        _ if matches!(
            value(state, "[offline-transaction-state]", "status"),
            Some("'download-complete'" | "'ready'" | "\"download-complete\"" | "\"ready\"")
        ) =>
        {
            read(format!("{DNF}/transaction.json"), 4 << 20).and_then(|p| dnf_count(&p.0))
        }
        None if pk
            && !matches!(
                value(state, "[offline-transaction-state]", "status"),
                Some("'download-incomplete'" | "\"download-incomplete\"")
            )
            && !Path::new("/var/lib/PackageKit/prepared-upgrade").exists() =>
        {
            read("/var/lib/PackageKit/prepared-update", 1 << 20).and_then(|p| pk_count(&p.0))
        }
        _ => None,
    };
    if let Some(count) = count {
        status.push_str(&format!(
            " {count} package{} listed.",
            if count == 1 { "" } else { "s" }
        ));
    }
    let _ = save(RUN, "preparation", &status);
}

fn pk_result(previous: &str, latest: Option<(String, String)>) -> &'static str {
    let Some((text, stamp)) = latest else {
        return "unknown";
    };
    if stamp == previous {
        return "unknown";
    }
    match value(&text, "[PackageKit Offline Update Results]", "Success") {
        Some("true") => "success",
        Some("false") if !text.contains("The transaction did not complete") => "failure",
        _ => "unknown",
    }
}

fn dnf_result(invocation: &str, failed: bool) -> &'static str {
    // libdnf5/transaction/offline.hpp OFFLINE_FINISHED_ID. Exiting zero can
    // also mean "not our transaction", so the unit status alone never suffices.
    let reply = capture_stdout_quiet(
        Command::new("/usr/bin/journalctl").args([
            "--quiet",
            "-b",
            "-n1",
            "-o",
            "cat",
            "--output-fields=MESSAGE_ID",
            "_UID=0",
            "_SYSTEMD_UNIT=dnf5-offline-transaction.service",
            &format!("_SYSTEMD_INVOCATION_ID={invocation}"),
            "MESSAGE_ID=8cec00a1566f4d3594f116450395f06c",
        ]),
        Duration::from_millis(300),
        512,
    );
    if reply.is_ok_and(|(status, text)| status.success() && text == b"8cec00a1566f4d3594f116450395f06c\n") {
        "success"
    } else if failed {
        "failure"
    } else {
        "unknown"
    }
}

fn summary(result: &str) -> &'static str {
    match result {
        "success" => "Packages updated successfully.",
        "partial" => "Packages updated. Kernel staging failed.",
        "failure" => "The offline update failed.",
        _ => "The offline update result could not be verified.",
    }
}

fn begin(expected: &str, id: &str) {
    let Some((owner, phase)) = provider() else { return };
    if expected != owner {
        return;
    }
    let _ = save(RUN, "finished", "");
    let before = read(PK, 1024 * 1024).map_or_else(|| "-".into(), |v| v.1);
    if save(RUN, "transaction", &format!("{id} {owner} {phase} {before}")).is_err() {
        return;
    }
    // Replacing the previous result first also covers a power loss.
    let _ = save(RESULTS, "result", summary("unknown"));
    event(phase);
}

fn transaction_stamp<'a>(record: &'a str, id: &str, owner: &str) -> Option<&'a str> {
    let (phase, stamp) = record
        .trim()
        .strip_prefix(&format!("{id} {owner} "))?
        .split_once(' ')?;
    (matches!(phase, "install" | "upgrade") && !stamp.is_empty() && !stamp.contains(' ')).then_some(stamp)
}

fn end(expected: &str, id: &str) {
    let Some((record, _)) = read(format!("{RUN}/transaction"), 256) else {
        return;
    };
    let Some(previous) = transaction_stamp(&record, id, expected) else {
        return;
    };
    let mut result = if expected == "dnf" {
        dnf_result(id, std::env::var("SERVICE_RESULT").as_deref() == Ok("exit-code"))
    } else {
        pk_result(previous, read(PK, 1024 * 1024))
    };
    if result == "success" && read(format!("{RUN}/stage-failed"), 64).is_some_and(|s| s.0.trim() == id) {
        result = "partial";
    }
    let _ = save(RESULTS, "result", summary(result));
    if save(RUN, "finished", result).is_ok() {
        let _ = fs::remove_file(format!("{RUN}/transaction"));
    }
    event(result);
}

// The updater never starts a process or waits on a renderer during a protected
// write. The systemd path unit coalesces intermediate changes on slow systems.
pub(crate) fn kernel(name: &str) {
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    if matches!(
        name,
        "stage" | "write-a" | "write-b" | "verify" | "failed" | "staged"
    ) {
        let Some((transaction, _)) = read(format!("{RUN}/transaction"), 256) else {
            return;
        };
        let mut fields = transaction.split_whitespace();
        let (Some(id), Some(owner), Some(phase)) = (fields.next(), fields.next(), fields.next()) else {
            return;
        };
        let group = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
        if !belongs(owner, &group) {
            return;
        }
        if name == "failed" {
            let _ = save(RUN, "stage-failed", id);
        }
        if matches!(name, "staged" | "failed") {
            let _ = save(RUN, "event", phase);
            return;
        }
    }
    let _ = save(RUN, "event", name);
}

fn belongs(owner: &str, group: &str) -> bool {
    let unit = match owner {
        "dnf" => "dnf5-offline-transaction.service",
        "pk" => "packagekit.service",
        _ => return false,
    };
    group
        .trim()
        .split('/')
        .any(|item| item == unit || owner == "pk" && item == "packagekit-offline-update.service")
}

fn reboot_target(action: &str, parameter: &str, board: bool, pending: bool) -> &'static str {
    match (action, parameter) {
        ("reboot", "recovery") if board => "recovery",
        ("reboot", "bootloader") if board => "bootloader",
        ("reboot", "") if pending => "pending",
        ("reboot", _) => "reboot",
        ("poweroff" | "halt", _) => "poweroff",
        _ => "cancel",
    }
}

fn metadata(bus: &Bus) -> Option<String> {
    // Snapshot equivalent of PrepareForShutdownWithMetadata, without a daemon.
    let mut msg = bus.call_bounded(
        LOGIN,
        LOGIN_PATH,
        PROPERTIES,
        c"Get",
        &[MANAGER, c"PreparingForShutdownWithMetadata"],
        Instant::now() + LIMIT,
        LIMIT,
    )?;
    if !msg.enter(b'v', c"a{sv}").ok()? || !msg.enter(b'a', c"{sv}").ok()? {
        return None;
    }
    let mut active = false;
    let mut action = String::new();
    while msg.enter(b'e', c"sv").ok()? {
        match msg.string(b's')?.as_str() {
            "preparing" => active = msg.variant(b'b').ok()?.as_bool()?,
            "type" => action = msg.variant(b's').ok()?.as_str()?.to_owned(),
            _ => msg.skip_variant().ok()?,
        }
        msg.exit().ok()?;
    }
    Some(if active { action } else { "cancel".into() })
}

fn power(action: &str) {
    if action == "poweroff" && super::thermal::shutdown() {
        event("thermal");
        return;
    }
    if action == "cancel" {
        event("cancel");
        return;
    }
    let finished = read(format!("{RUN}/finished"), 32).map(|s| s.0);
    let final_event = finished
        .as_deref()
        .map(str::trim)
        .filter(|s| matches!(*s, "success" | "partial" | "failure" | "unknown"));
    if action != "reboot" {
        event(final_event.unwrap_or("poweroff"));
        return;
    }
    let bus = Bus::open(false);
    let kind = bus.as_ref().and_then(metadata).unwrap_or_else(|| action.into());
    if kind != "reboot" {
        event("cancel");
        return;
    }
    // logind may already be stopped. PID 1 consumes the same reboot argument.
    let parameter = bus
        .and_then(|b| {
            b.call_bounded(
                LOGIN,
                LOGIN_PATH,
                PROPERTIES,
                c"Get",
                &[MANAGER, c"RebootParameter"],
                Instant::now() + LIMIT,
                LIMIT,
            )
        })
        .and_then(|mut msg| msg.variant(b's').ok())
        .and_then(|v| v.as_str().map(str::to_owned))
        .or_else(|| read("/run/systemd/reboot-param", 256).map(|s| s.0.trim().to_owned()))
        .unwrap_or_default();
    let board = crate::kernel_update::device::board(Path::new("/"));
    let target = reboot_target(&kind, &parameter, board, provider().is_some());
    event(if target == "reboot" {
        final_event.unwrap_or(target)
    } else {
        target
    });
}

pub fn command(action: &str) {
    if action == "notify" {
        if unsafe { libc::geteuid() } != 0 {
            let _ = notify();
        }
        return;
    }
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    let Ok(id) = std::env::var("INVOCATION_ID") else {
        return;
    };
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    match action {
        "preparation" => preparation(),
        "begin-pk" => begin("pk", &id),
        "begin-dnf" => begin("dnf", &id),
        "end-pk" => end("pk", &id),
        "end-dnf" => end("dnf", &id),
        "poweroff" | "halt" | "reboot" | "cancel" => power(action),
        "dispatch" => {
            if let Some((value, _)) = read(format!("{RUN}/event"), 32) {
                let name = value.trim();
                if matches!(
                    name,
                    "stage"
                        | "write-a"
                        | "write-b"
                        | "verify"
                        | "install"
                        | "upgrade"
                        | "trial-a"
                        | "trial-b"
                        | "rollback-a"
                        | "rollback-b"
                ) {
                    send(name);
                }
            }
        }
        "gdm" => super::observe_gdm(),
        "wait" => {
            let jobs = capture_stdout_quiet(
                Command::new("/usr/bin/systemctl").args([
                    "list-jobs",
                    "--no-legend",
                    "--no-pager",
                    "--plain",
                ]),
                LIMIT,
                65536,
            );
            if jobs
                .is_ok_and(|(status, output)| status.success() && slow_job(&String::from_utf8_lossy(&output)))
            {
                send("waiting");
            }
        }
        "maintenance" | "login" | "fsck" | "setup" => send(action),
        "clear" => {
            let current = read(format!("{RUN}/event"), 32);
            let restore = current
                .as_ref()
                .map(|v| v.0.trim())
                .filter(|name| matches!(*name, "trial-a" | "trial-b" | "rollback-a" | "rollback-b"));
            send(restore.unwrap_or("cancel"));
        }
        _ => (),
    }
}

fn slow_job(list: &str) -> bool {
    list.lines().any(|line| {
        let mut fields = line.split_ascii_whitespace();
        let _ = fields.next();
        fields.next().is_some_and(|unit| {
            unit.ends_with(".service")
                && !unit.starts_with("plymouth-")
                && !unit.starts_with("uke-splash-")
                && !unit.starts_with("systemd-fsck")
                && !unit.starts_with("systemd-firstboot")
        }) && fields.next() == Some("start")
            && fields.next() == Some("running")
    })
}

fn notify() -> Option<()> {
    use crate::{boot_notice, bus::DesktopNotification};
    use std::{cell::Cell, ffi::CString, rc::Rc};
    let (result, stamp) = read(format!("{RESULTS}/result"), 256)?;
    let outcome = ["success", "partial", "failure", "unknown"]
        .into_iter()
        .find(|item| summary(item) == result.trim())?;
    let receipt = boot_notice::receipt_path()?.with_file_name("plymouth-result");
    let token = format!("{stamp}\n");
    if boot_notice::already_seen(&receipt, &token) {
        return Some(());
    }
    let bus = Bus::open(true)?;
    let timeout = Duration::from_secs(2);
    bus.set_timeout(timeout).ok()?;
    boot_notice::wait_for_notification_server(&bus).ok()?;
    let action = Rc::new(Cell::new(None));
    let signal = Rc::clone(&action);
    let _watch = bus.subscribe(c"type='signal',sender='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',interface='org.freedesktop.Notifications',member='ActionInvoked'",
        move |message| {
            let id = message.unsigned();
            if message.string(b's').as_deref() == Some("open") { signal.set(id); }
        }).ok()?;
    let body = CString::new(summary(outcome)).ok()?;
    let id = bus
        .desktop_notification(
            &DesktopNotification {
                previous: 0,
                title: c"Uke Control",
                body: &body,
                actions: &[(c"open", c"Show update result")],
                icon: if outcome == "success" {
                    c"dialog-information"
                } else {
                    c"dialog-warning"
                },
                urgency: 1,
                resident: false,
                timeout_ms: 12000,
            },
            timeout,
        )
        .ok()?;
    boot_notice::remember(&receipt, &token).ok()?;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if !bus.process().ok()? {
            bus.wait(deadline.saturating_duration_since(Instant::now()))
                .ok()?;
        }
        if action.get() == Some(id) {
            let gnome = std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .split(':')
                .any(|s| s.eq_ignore_ascii_case("GNOME"));
            let (app, opt) = if gnome {
                ("/usr/bin/uke-control-gtk", "--start")
            } else {
                ("/usr/bin/uke-control-qt", "--topic")
            };
            use std::os::unix::process::CommandExt;
            let _ = Command::new(app).args([opt, "splash"]).exec();
            break;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_downloaded_or_unrelated_offline_state_can_trigger_install() {
        let state = "[offline-transaction-state]\nstatus = 'ready'\nverb = 'system-upgrade download'\n";
        assert_eq!(dnf_stage(state), Some("upgrade"));
        assert_eq!(
            dnf_stage(&state.replace("system-upgrade download", "update")),
            Some("install")
        );
        for status in [
            "download-incomplete",
            "download-complete",
            "transaction-incomplete",
        ] {
            assert_eq!(dnf_stage(&state.replace("ready", status)), None);
        }
        assert_eq!(
            dnf_stage(&state.replace("offline-transaction-state", "other")),
            None
        );
        assert_eq!(dnf_stage(&format!("{state}status='ready'")), None);
    }

    #[test]
    fn preparation_is_separate_from_scheduling_and_final_results() {
        let dl = "[offline-transaction-state]\nstatus = 'download-complete'";
        assert_eq!(preparation_status(None, "", false), None);
        assert_eq!(
            preparation_status(None, dl, false),
            Some("DNF5 packages downloaded. No restart scheduled.")
        );
        assert_eq!(
            preparation_status(Some(("pk", "upgrade")), dl, true),
            Some("PackageKit update scheduled for the next restart.")
        );
        assert_eq!(
            preparation_status(None, "", true),
            Some("PackageKit update prepared. No restart scheduled.")
        );
    }

    #[test]
    fn counts_only_verified_prepared_ids_and_inbound_rpms() {
        let tx = r#"{"version":"1.0","rpms":[{"action":"Install","nevra":"foo-1"},{"action":"Replaced","nevra":"foo-0"}]}"#;
        assert_eq!(dnf_count(tx), Some(1));
        assert_eq!(dnf_count(&tx.replace("Replaced", "Unknown")), None);
        assert_eq!(dnf_count(&tx.replace("1.0", "1.1")), None);
        let pk = "[update]\nprepared_ids=foo;1;aarch64;updates,bar;2;noarch;fedora,";
        assert_eq!(pk_count(pk), Some(2));
        assert_eq!(pk_count(&pk.replace("bar;2;noarch;fedora", "bad")), None);
        assert_eq!(
            pk_count(&pk.replace("bar;2;noarch;fedora", "foo;1;aarch64;updates")),
            None
        );
    }

    #[test]
    fn previous_missing_and_interrupted_results_are_not_terminal() {
        let pk = |text: &str| {
            Some((
                format!("[PackageKit Offline Update Results]\n{text}"),
                "new".into(),
            ))
        };
        assert_eq!(pk_result("new", pk("Success=false")), "unknown");
        assert_eq!(pk_result("old", None), "unknown");
        assert_eq!(
            pk_result(
                "old",
                pk("Success=false\nErrorDetails=The transaction did not complete")
            ),
            "unknown"
        );
        assert_eq!(pk_result("old", pk("Success=true\nSuccess=false")), "unknown");
        assert_eq!(pk_result("old", pk("Success=true")), "success");
        assert_eq!(pk_result("old", pk("Success=false")), "failure");
    }

    #[test]
    fn only_actual_start_jobs_and_provider_cgroups_are_admitted() {
        assert!(slow_job("42 example.service start running"));
        assert!(!slow_job("2 example.service start waiting\n3 example.service stop running\n4 uke-splash-wait.service start running"));
        assert!(belongs(
            "dnf",
            "0::/system.slice/dnf5-offline-transaction.service\n"
        ));
        assert!(belongs("pk", "0::/system.slice/packagekit.service"));
        assert!(!belongs("dnf", "0::/system.slice/packagekit.service"));
        assert!(!belongs("pk", "0::/system.slice/other-packagekit.service"));
    }

    #[test]
    fn finalization_is_bound_to_one_provider_and_invocation() {
        let tx = "abcd pk install before\n";
        assert_eq!(transaction_stamp(tx, "abcd", "pk"), Some("before"));
        assert_eq!(transaction_stamp(tx, "abc", "pk"), None);
        assert_eq!(transaction_stamp(tx, "abcd", "dnf"), None);
        assert_eq!(transaction_stamp("abcd pk broken before", "abcd", "pk"), None);
        assert!(summary("partial").contains("Kernel staging failed"));
    }

    #[test]
    fn special_targets_require_the_current_reboot_and_board() {
        for arg in ["recovery", "bootloader"] {
            assert_eq!(reboot_target("reboot", arg, true, true), arg);
            assert_eq!(reboot_target("reboot", arg, false, true), "reboot");
            assert_eq!(reboot_target("poweroff", arg, true, true), "poweroff");
            for other in ["kexec", "soft-reboot", "cancel"] {
                assert_eq!(reboot_target(other, arg, true, true), "cancel");
            }
        }
        assert_eq!(reboot_target("reboot", "fastbootd", true, true), "reboot");
        assert_eq!(reboot_target("reboot", "", true, true), "pending");
        assert_eq!(reboot_target("reboot", "", true, false), "reboot");
    }
}

// Exact target selected after admission. No inference from a path or command.
thread_local! { static TARGET: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) }; }

pub(crate) fn select_slot(slot: usize) {
    TARGET.set(Some(slot));
}
pub(crate) fn writing() {
    match TARGET.take() {
        Some(0) => kernel("write-a"),
        Some(1) => kernel("write-b"),
        _ => (),
    }
}
