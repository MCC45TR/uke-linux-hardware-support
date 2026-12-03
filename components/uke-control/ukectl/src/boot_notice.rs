// SPDX-License-Identifier: MIT

use crate::bus::{Bus, DesktopNotification, Message, NotificationError, Subscription, NOTIFICATION_SERVICE};
use crate::install_profile::stored::{bounded_read, Directory};
use crate::state;
use std::cell::Cell;
use std::ffi::{CStr, CString, OsStr};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

const DIRECTORY: &CStr = c"/var/lib/senemos/kernel-notifications";
const CURRENT: &str = "/var/lib/senemos/kernel-notifications/current";
const MAX_RECORD: usize = 256;
const BUS_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Accepted,
    ApprovedManually,
    Rejected,
    RollbackPending,
    Critical,
}

impl Outcome {
    fn name(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::ApprovedManually => "approved-manually",
            Self::Rejected => "rejected",
            Self::RollbackPending => "rollback-pending",
            Self::Critical => "critical",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "accepted" => Some(Self::Accepted),
            "approved-manually" => Some(Self::ApprovedManually),
            "rejected" => Some(Self::Rejected),
            "rollback-pending" => Some(Self::RollbackPending),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }

    pub(crate) fn approved(self) -> bool {
        matches!(self, Self::Accepted | Self::ApprovedManually)
    }
}

pub(crate) fn current_outcome(boot: &str, kernel: &str) -> Option<Outcome> {
    let record = read_notice(Path::new(CURRENT))?;
    let notice = Notice::parse(&record)?;
    (notice.boot_id == boot && notice.kernel == kernel).then_some(notice.outcome)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Reboot,
    Dismiss,
    Accept,
}

impl Action {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "reboot" => Some(Self::Reboot),
            "dismiss" => Some(Self::Dismiss),
            "accept" => Some(Self::Accept),
            _ => None,
        }
    }

    fn label(self) -> (&'static CStr, &'static CStr) {
        match self {
            Self::Reboot => (c"reboot", c"Reboot now"),
            Self::Dismiss => (c"dismiss", c"Dismiss"),
            Self::Accept => (c"accept", c"Set as successful"),
        }
    }
}

struct Notice<'a> {
    boot_id: &'a str,
    kernel: &'a str,
    slot: &'a str,
    outcome: Outcome,
}

pub(crate) fn valid_boot_id(value: &str) -> bool {
    value.len() == 36 && value.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
        }
    })
}

impl<'a> Notice<'a> {
    fn parse(record: &'a str) -> Option<Self> {
        if record.len() > MAX_RECORD { return None; }
        let mut words = record.strip_suffix('\n')?.split(' ');
        let version = words.next()?;
        let boot_id = words.next()?;
        let kernel = words.next()?;
        let slot = words.next()?;
        let outcome = Outcome::parse(words.next()?)?;
        if version != "1" || words.next().is_some() || !valid_boot_id(boot_id)
            || kernel.is_empty() || kernel.len() > 127
            || !kernel.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.+".contains(&byte))
            || !matches!(slot, "a" | "b")
        {
            return None;
        }
        Some(Self { boot_id, kernel, slot, outcome })
    }

    fn permits(&self, current_boot: &str, action: Action) -> bool {
        if self.outcome.approved() { return false; }
        match action {
            Action::Dismiss => true,
            Action::Reboot => self.boot_id == current_boot,
            Action::Accept => self.boot_id == current_boot
                && matches!(self.outcome, Outcome::Rejected | Outcome::RollbackPending),
        }
    }

    fn body(&self, current_boot: &str) -> String {
        let result = match self.outcome {
            Outcome::ApprovedManually => " was marked successful.",
            Outcome::Accepted => " passed its first-boot checks.",
            _ => " failed its first-boot checks.",
        };
        let follow_up = if !self.outcome.approved() && self.boot_id != current_boot {
            " The device has already restarted."
        } else if self.outcome == Outcome::RollbackPending {
            " Automatic fallback is pending."
        } else {
            ""
        };
        format!("Kernel {} in slot {}{result}{follow_up}", self.kernel, self.slot)
    }
}

fn read_notice(path: &Path) -> Option<String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).ok()?;
    let stat = file.metadata().ok()?;
    if !stat.is_file() || stat.uid() != 0 || stat.mode() & 0o022 != 0
        || !(1..=MAX_RECORD as u64).contains(&stat.len())
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RECORD as u64 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 != stat.len() { return None; }
    String::from_utf8(bytes).ok()
}

fn stored_record(directory: &Directory) -> io::Result<Option<Vec<u8>>> {
    directory.optional_file(c"current", libc::O_RDONLY)?
        .map(|file| bounded_read(&file, MAX_RECORD as u64)).transpose()
}

// The updater's state lock covers publication and any corresponding approval.
fn publish_in(directory: &Directory, boot: &str, kernel: &str, slot: char, outcome: Outcome) -> io::Result<()> {
    let record = format!("1 {boot} {kernel} {slot} {}\n", outcome.name());
    Notice::parse(&record).ok_or_else(|| io::Error::other("Invalid boot notification identity"))?;
    let previous = stored_record(directory)?;
    if previous.as_deref() == Some(record.as_bytes()) {
        return Ok(());
    }
    let pending = directory.temporary(".current-")?;
    pending.file().set_permissions(fs::Permissions::from_mode(0o644))?;
    pending.file().write_all(record.as_bytes())?;
    pending.commit(c"current", || {
        if stored_record(directory)? != previous {
            return Err(io::Error::other("Boot notification changed during publication"));
        }
        Ok(())
    })?;
    if stored_record(directory)?.as_deref() != Some(record.as_bytes()) {
        return Err(io::Error::other("Published boot notification readback differs"));
    }
    Ok(())
}

pub(crate) fn publish(boot: &str, kernel: &str, slot: char, outcome: Outcome) {
    let result = Directory::open(Path::new(OsStr::from_bytes(DIRECTORY.to_bytes())), false)
        .and_then(|directory| publish_in(&directory, boot, kernel, slot, outcome));
    if let Err(error) = result {
        eprintln!("Cannot publish kernel boot notification: {error}");
    }
}

pub(crate) fn manual_approval_allowed(requested: &str, boot: &str, kernel: &str, slot: &str) -> bool {
    if requested != boot || !valid_boot_id(boot) {
        return false;
    }
    read_notice(Path::new(CURRENT)).as_deref().and_then(Notice::parse)
        .is_some_and(|notice| notice.kernel == kernel && notice.slot == slot && notice.permits(boot, Action::Accept))
}

fn receipt_path() -> Option<PathBuf> {
    for (key, suffix) in [("XDG_STATE_HOME", "uke-control/boot-notification"),
        ("HOME", ".local/state/uke-control/boot-notification")]
    {
        if let Some(path) = std::env::var_os(key).map(PathBuf::from).filter(|path| path.is_absolute()) {
            return Some(path.join(suffix));
        }
    }
    None
}

fn already_seen(path: &Path, record: &str) -> bool {
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) { return false; }
    let mut bytes = Vec::new();
    if file.take(MAX_RECORD as u64 + 1).read_to_end(&mut bytes).is_err() { return false; }
    let first = bytes.split(|byte| *byte == b'\n').next().unwrap_or_default();
    record.as_bytes().strip_suffix(b"\n") == Some(first)
}

fn remember(path: &Path, record: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().ok_or_else(|| io::Error::other("Missing user state directory"))?)?;
    let mut template = path.as_os_str().as_bytes().to_vec();
    template.extend_from_slice(b".tmp.XXXXXX");
    let mut template = CString::new(template)?.into_bytes_with_nul();
    // mkostemp creates a unique 0600 file and fills the last six characters.
    let fd = unsafe { libc::mkostemp(template.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    let mut file = unsafe { File::from_raw_fd(fd) };
    let temporary = Path::new(OsStr::from_bytes(&template[..template.len() - 1]));
    let result = file.write_all(record.as_bytes()).and_then(|()| fs::rename(temporary, path));
    if result.is_err() { let _ = fs::remove_file(temporary); }
    result
}

fn pending<'a>(record: &'a str, receipt: &Path, current_boot: &str) -> Option<Notice<'a>> {
    let notice = Notice::parse(record)?;
    if (notice.outcome.approved() && notice.boot_id != current_boot) || already_seen(receipt, record) {
        return None;
    }
    Some(notice)
}

fn notify(bus: &Bus, notice: &Notice<'_>, current_boot: &str) -> Result<u32, &'static str> {
    let approved = notice.outcome.approved();
    let body = CString::new(notice.body(current_boot)).map_err(|_| "Cannot create the notification text")?;
    let actions: Vec<_> = [Action::Reboot, Action::Dismiss, Action::Accept].into_iter()
        .filter(|&action| notice.permits(current_boot, action)).map(Action::label).collect();
    let notification = DesktopNotification {
        previous: 0, body: &body, actions: &actions,
        title: if approved { c"Kernel approved" } else { c"Kernel boot checks failed" },
        icon: if approved { c"dialog-information" } else { c"dialog-warning" },
        urgency: if approved { 1 } else { 2 }, resident: !approved,
        timeout_ms: if approved { 8000 } else { 0 },
    };
    let send = || bus.desktop_notification(&notification, BUS_TIMEOUT);
    let mut result = send();
    if result == Err(NotificationError::Throttled) {
        // Plasma rate-limits identical notifications for one second.
        std::thread::sleep(Duration::from_secs(1));
        result = send();
    }
    result.map_err(|error| match error {
        NotificationError::Throttled => "The desktop still limits duplicate boot notifications",
        NotificationError::Request => "Cannot create the desktop notification",
        NotificationError::Delivery => "Desktop notification failed",
        NotificationError::InvalidId => "The desktop returned an invalid notification ID",
    })
}

fn wait_for_notification_server(bus: &Bus) -> Result<(), &'static str> {
    let appeared = Rc::new(Cell::new(false));
    let event = Rc::clone(&appeared);
    let _subscription = bus.subscribe(
        c"type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.Notifications'",
        move |message| {
            if message.string(b's').is_some() && message.string(b's').is_some() {
                if let Some(owner) = message.string(b's') { event.set(!owner.is_empty()); }
            }
        },
    ).map_err(|_| "Cannot watch desktop notification startup")?;
    let deadline = Instant::now() + Duration::from_secs(12);
    if bus.owner(NOTIFICATION_SERVICE, deadline).is_some() { return Ok(()); }
    while !appeared.get() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return Err("The desktop notification server did not start"); }
        if !bus.process().map_err(|_| "Desktop session bus disconnected during startup")? {
            bus.wait(remaining).map_err(|_| "Cannot wait for desktop notifications")?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Interaction {
    id: u32,
    action: Option<Action>,
    closed: bool,
}

impl Interaction {
    fn subscribe<'a>(bus: &'a Bus, event: &Rc<Cell<Self>>) -> Result<(
        Subscription<'a, impl Fn(&mut Message)>, Subscription<'a, impl Fn(&mut Message)>,
    ), &'static str> {
        let action_event = Rc::clone(event);
        let close_event = Rc::clone(event);
        let action = bus.subscribe(
            c"type='signal',sender='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',interface='org.freedesktop.Notifications',member='ActionInvoked'",
            move |message| {
                let mut state = action_event.get();
                state.invoked(message);
                action_event.set(state);
            },
        ).map_err(|_| "Cannot receive desktop actions")?;
        let closed = bus.subscribe(
            c"type='signal',sender='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',interface='org.freedesktop.Notifications',member='NotificationClosed'",
            move |message| {
                let mut state = close_event.get();
                state.closed(message);
                close_event.set(state);
            },
        ).map_err(|_| "Cannot receive notification dismissal")?;
        Ok((action, closed))
    }

    fn invoked(&mut self, message: &mut Message) {
        if message.unsigned() == Some(self.id) {
            if let Some(action) = message.string(b's').and_then(|key| Action::parse(&key)) {
                self.action = Some(action);
            }
        }
    }

    fn closed(&mut self, message: &mut Message) {
        if message.unsigned() == Some(self.id) && message.unsigned().is_some() { self.closed = true; }
    }
}

fn watch(directory: &CStr) -> Result<File, &'static str> {
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if fd < 0 { return Err("Cannot watch boot notification receipts"); }
    let watcher = unsafe { File::from_raw_fd(fd) };
    if unsafe { libc::inotify_add_watch(fd, directory.as_ptr(), libc::IN_MOVED_TO | libc::IN_DELETE | libc::IN_CLOSE_WRITE) } < 0 {
        return Err("Cannot watch the boot notification directory");
    }
    Ok(watcher)
}

fn wait_for_action(bus: &Bus, mut watcher: &File, event: &Cell<Interaction>, current: &Path, record: &str)
    -> Result<bool, &'static str>
{
    loop {
        loop {
            let processed = bus.process().map_err(|_| "Desktop notification bus disconnected")?;
            let state = event.get();
            if state.action.is_some() || state.closed { return Ok(true); }
            if !processed { break; }
        }
        let mut fds = [bus.poll_fd().map_err(|_| "Cannot watch the desktop notification bus")?,
            libc::pollfd { fd: watcher.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue; }
            return Err("Cannot wait for a boot notification action");
        }
        if fds[1].revents & libc::POLLIN != 0 {
            let mut buffer = [0; 4096];
            while watcher.read(&mut buffer).is_ok_and(|count| count > 0) {}
            if read_notice(current).as_deref() != Some(record) { return Ok(false); }
        }
        if fds[1].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err("The boot notification directory watcher disconnected");
        }
    }
}

fn run_updater(command: &str, boot_id: &str) -> bool {
    Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", "/usr/bin/uke-kernel-update", command, boot_id])
        .status().is_ok_and(|status| status.success())
}

fn perform_action(notice: &Notice<'_>, action: Action) -> bool {
    match action {
        Action::Reboot if notice.outcome == Outcome::RollbackPending => run_updater("fallback-notified", notice.boot_id),
        Action::Reboot => Bus::open(false).and_then(|bus| bus.request_reboot()).is_some(),
        Action::Accept => run_updater("accept-notified", notice.boot_id),
        Action::Dismiss => true,
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    if unsafe { libc::geteuid() } == 0 {
        return Err("Boot notifications must run in the desktop user session".into());
    }
    let receipt = receipt_path().ok_or("A user state directory is required for boot notifications")?;
    let id = state::read_bounded(Path::new("/proc/sys/kernel/random/boot_id"), 128).unwrap_or_default();
    let current_boot = std::str::from_utf8(&id).unwrap_or_default().split('\n').next().unwrap_or_default();
    if !valid_boot_id(current_boot) { return Err("The current boot identity is unavailable".into()); }

    let current = Path::new(CURRENT);
    let watcher = watch(DIRECTORY)?;
    let initial = read_notice(current).unwrap_or_default();
    if pending(&initial, &receipt, current_boot).is_none() { return Ok(()); }

    let bus = Bus::open(true).ok_or("Desktop session bus unavailable")?;
    bus.set_timeout(BUS_TIMEOUT).map_err(|_| "Cannot bound the notification bus timeout")?;
    wait_for_notification_server(&bus)?;
    let event = Rc::new(Cell::new(Interaction::default()));
    let _subscriptions = Interaction::subscribe(&bus, &event)?;

    loop {
        let record = read_notice(current).unwrap_or_default();
        let Some(notice) = pending(&record, &receipt, current_boot) else { return Ok(()) };
        event.set(Interaction::default());
        let id = notify(&bus, &notice, current_boot)?;
        event.set(Interaction { id, ..Interaction::default() });
        if notice.outcome.approved() {
            remember(&receipt, &record)?;
            return Ok(());
        }

        while wait_for_action(&bus, &watcher, &event, current, &record)?
            && read_notice(current).as_deref() == Some(record.as_str())
        {
            let mut interaction = event.get();
            let action = interaction.action.take().unwrap_or(Action::Dismiss);
            if !notice.permits(current_boot, action) {
                event.set(interaction);
                continue;
            }
            if !perform_action(&notice, action) {
                eprintln!("The boot notification action was cancelled or refused.");
                break;
            }
            remember(&receipt, &record)?;
            if action != Action::Accept {
                bus.close_notification(id);
                return Ok(());
            }
            break;
        }
        bus.close_notification(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const BOOT: &str = "2ead95cb-45c9-42a6-acff-7f65feffea36";
    const PREVIOUS: &str = "f4a394ff-d592-4980-b5e8-15341cf51758";

    fn record(outcome: &str) -> String {
        format!("1 {BOOT} 7.3.6-18-unstable a {outcome}\n")
    }

    #[test]
    fn publisher_format_and_current_boot_gate_are_preserved() {
        for (outcome, reboot, dismiss, accept) in [
            ("accepted", false, false, false),
            ("approved-manually", false, false, false),
            ("rejected", true, true, true),
            ("rollback-pending", true, true, true),
            ("critical", true, true, false),
        ] {
            let data = record(outcome);
            let notice = Notice::parse(&data).unwrap();
            assert_eq!(notice.permits(BOOT, Action::Reboot), reboot);
            assert_eq!(notice.permits(BOOT, Action::Dismiss), dismiss);
            assert_eq!(notice.permits(BOOT, Action::Accept), accept);
            assert!(!notice.permits(PREVIOUS, Action::Reboot));
            assert!(!notice.permits(PREVIOUS, Action::Accept));
            assert_eq!(notice.permits(PREVIOUS, Action::Dismiss), dismiss);
        }

        let valid = record("accepted");
        for invalid in [
            valid.trim_end().into(), format!("{valid}\n"), valid.replace("1 ", "2 "),
            valid.replace(" a ", "  a "), valid.replace(BOOT, &BOOT.to_ascii_uppercase()),
            valid.replace("7.3.6-18-unstable", "bad/<i>"), valid.replace(" a ", " c "),
            valid.replace("accepted", "other"), valid.replace("7.3.6-18-unstable", &"k".repeat(128)),
        ] {
            assert!(Notice::parse(&invalid).is_none(), "{invalid:?}");
        }
    }

    #[test]
    fn publisher_is_durable_idempotent_and_refuses_untrusted_destinations() {
        use crate::install_profile::stored::tests::Scratch;
        use std::os::unix::fs::symlink;
        let scratch = Scratch::new();
        let directory = scratch.directory();
        let current = scratch.0.join("current");
        let kernel = "7.3.6-18-unstable";
        assert!(publish_in(&directory, "invalid", kernel, 'a', Outcome::Accepted).is_err());
        assert!(!current.exists());
        publish_in(&directory, BOOT, kernel, 'a', Outcome::Rejected).unwrap();
        let first = fs::metadata(&current).unwrap();
        assert_eq!(first.permissions().mode() & 0o777, 0o644);
        assert_eq!(fs::read_to_string(&current).unwrap(), record("rejected"));
        publish_in(&directory, BOOT, kernel, 'a', Outcome::Rejected).unwrap();
        assert_eq!(fs::metadata(&current).unwrap().ino(), first.ino());
        publish_in(&directory, BOOT, kernel, 'a', Outcome::ApprovedManually).unwrap();
        assert_eq!(fs::read_to_string(&current).unwrap(), record("approved-manually"));
        fs::rename(&current, scratch.0.join("protected")).unwrap();
        symlink("protected", &current).unwrap();
        assert!(publish_in(&directory, BOOT, kernel, 'a', Outcome::Critical).is_err());
        assert_eq!(fs::read_to_string(scratch.0.join("protected")).unwrap(), record("approved-manually"));
    }

    #[test]
    fn per_user_receipt_deduplicates_only_the_same_record() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uke-notification-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("uke-control/boot-notification");
        let rejected = record("rejected");
        let accepted = record("approved-manually");
        assert!(pending(&accepted, &path, PREVIOUS).is_none());
        assert!(pending(&rejected, &path, PREVIOUS).is_some());
        remember(&path, &rejected).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(pending(&rejected, &path, BOOT).is_none());
        assert!(pending(&accepted, &path, BOOT).is_some());
        remember(&path, &accepted).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), accepted);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "requires dbus-run-session and the compiled notification fixture"]
    fn boot_notice_native_bus() {
        let bus = Bus::open(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        assert!(bus.owner(NOTIFICATION_SERVICE, deadline).is_none());
        bus.set_timeout(BUS_TIMEOUT).unwrap();
        let server = std::env::var_os("UKE_BOOT_NOTIFY_FIXTURE").unwrap();
        let mut server = Command::new(server).spawn().unwrap();
        wait_for_notification_server(&bus).unwrap();
        wait_for_notification_server(&bus).unwrap();

        let events = Rc::new(Cell::new(Interaction { id: 43, ..Interaction::default() }));
        let _subscriptions = Interaction::subscribe(&bus, &events).unwrap();

        for (input, running, expected) in [
            ("accepted", BOOT, 42), ("rollback-pending", BOOT, 43),
            ("rejected", PREVIOUS, 44), ("critical", BOOT, 45), ("approved-manually", BOOT, 46),
        ] {
            let started = Instant::now();
            let data = record(input);
            assert_eq!(notify(&bus, &Notice::parse(&data).unwrap(), running), Ok(expected));
            if input == "rollback-pending" { assert!(started.elapsed() >= Duration::from_secs(1)); }
        }
        let title = c"Charging notice";
        let body = c"Check the adapter";
        assert_eq!(bus.charging_notification(9, title, body, false), Some(47));
        assert_eq!(bus.charging_notification(47, title, body, true), Some(48));
        bus.close_notification(43);
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && (!events.get().closed || events.get().action.is_none()) {
            if !bus.process().unwrap() {
                bus.wait(deadline.saturating_duration_since(Instant::now())).unwrap();
            }
        }
        assert_eq!(events.get().action, Some(Action::Accept));
        assert!(events.get().closed);
        assert!(server.wait().unwrap().success());
        println!("Rust boot notice and charging message wire contracts passed");
    }
}
