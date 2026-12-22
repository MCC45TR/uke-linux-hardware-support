// SPDX-License-Identifier: MIT
//! Restore an already dark internal panel once after an unattended RTC wake.
//! No input synthesis, polling, change of power profile or display layout.

use super::{login, plasma, property, read_bounded, Environment, Session, DRM};
use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::path::Path;
use std::time::{Duration, Instant};

const POWER: &CStr = c"org.kde.Solid.PowerManagement";
const ROOT: &CStr = c"/org/kde/Solid/PowerManagement";
const BUTTONS: &CStr = c"/org/kde/Solid/PowerManagement/Actions/HandleButtonEvents";
const INTERFACE: &CStr = c"org.kde.Solid.PowerManagement.Actions.HandleButtonEvents";
const TURN_OFF_SCREEN: i64 = 64; // PowerDevil::PowerButtonAction
const SUCCESS: &str = "/sys/power/suspend_stats/success";

#[derive(Default)]
pub(super) struct Restore {
    before: Cell<Option<(CString, u64)>>,
    pending: Cell<Option<(CString, Instant)>>,
}

fn number(path: &str) -> Option<u64> {
    let bytes = read_bounded(Path::new(path), 32)?;
    std::str::from_utf8(&bytes).ok()?.trim().parse().ok()
}

fn alarm(irq: u64, interrupts: &str) -> bool {
    let mut lines = interrupts.lines().filter_map(|line| {
        let (id, fields) = line.split_once(':')?;
        (id.trim().parse::<u64>().ok()? == irq).then_some(fields)
    });
    irq != 0 && lines.next().and_then(|s| s.split_ascii_whitespace().last()) == Some("pm8xxx_rtc_alarm")
        && lines.next().is_none()
}

fn resumed(before: u64, after: u64) -> bool {
    before.checked_add(1) == Some(after)
}

fn rtc_resume(before: u64) -> Option<()> {
    if !resumed(before, number(SUCCESS)?) { return None; }
    let irq = number("/sys/power/pm_wakeup_irq")?;
    let bytes = read_bounded(Path::new("/proc/interrupts"), 256 * 1024)?;
    alarm(irq, std::str::from_utf8(&bytes).ok()?).then_some(())
}

// KScreen's DPMS command affects every output. Require the built-in DSI
// alone and fail closed on missing connector state or a racing hotplug.
fn panel(root: &Path) -> Option<bool> {
    let mut lit = None;
    for entry in std::fs::read_dir(root).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some((card, connector)) = name.to_str()?.split_once('-') else { continue; };
        if !card.starts_with("card") { continue; }
        card[4..].parse::<u32>().ok()?;
        let read = |leaf: &str| read_bounded(&entry.path().join(leaf), 32);
        let enabled = match read("enabled")?.as_slice() {
            b"enabled\n" => true,
            b"disabled\n" => false,
            _ => return None,
        };
        if connector == "DSI-1" {
            if lit.is_some() || read("status")? != b"connected\n" { return None; }
            lit = Some(enabled);
        } else if enabled || (!connector.starts_with("Writeback-") && read("status")? != b"disconnected\n") {
            return None;
        }
    }
    lit
}

pub(super) fn seat() -> Option<CString> {
    let (_, uid) = login::active_wayland_seat_user()?;
    if uid != unsafe { libc::getuid() } { return None; }
    login::active_graphical_seat_path()
}

fn policy(session: &Session) -> Option<()> {
    let query = |path: &CStr, interface: &CStr, method: &CStr| {
        let request = session.user.request(POWER, path, interface, method)?;
        request.forbid_activation()?;
        session.user.send(&request, Duration::from_millis(250))
    };
    let mut action = query(BUTTONS, INTERFACE, c"lidAction")?;
    if !action.signature_is(c"i") || action.basic(b'i')?.as_i64()? != TURN_OFF_SCREEN {
        return None;
    }
    for (path, interface, method) in [(BUTTONS, INTERFACE, c"triggersLidAction"), (ROOT, POWER, c"isLidClosed")] {
        let mut reply = query(path, interface, method)?;
        if !reply.signature_is(c"b") || !reply.basic(b'b')?.as_bool()? { return None; }
    }
    Some(())
}

impl Restore {
    pub(super) fn prepare(&self, sleeping: bool) {
        self.pending.set(None);
        let previous = self.before.take();
        if sleeping {
            if panel(Path::new(DRM)) == Some(false) {
                self.before.set(seat().zip(number(SUCCESS)));
            }
        } else if let Some((path, count)) = previous {
            if rtc_resume(count).is_some() {
                self.pending.set(Some((path, Instant::now())));
            }
        }
    }

    pub(super) fn finish(&self, session: &Session) {
        let Some((path, when)) = self.pending.take() else { return; };
        let fresh = || when.elapsed() < Duration::from_secs(3);
        if !fresh() || !session.active_desktop() || seat().as_ref() != Some(&path)
            || panel(Path::new(DRM)) != Some(true) || policy(session).is_none()
            || property(&session.system, c"org.freedesktop.login1", &path,
                c"org.freedesktop.login1.Session", c"LockedHint") != Some(true)
            || session.lid() != Some(true) || !fresh() || seat().as_ref() != Some(&path)
            || panel(Path::new(DRM)) != Some(true)
        {
            return;
        }
        if plasma::doctor(&session.user, &["--dpms".into(), "off".into()]).is_none() {
            eprintln!("Uke display dock: closed-cover DPMS request failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn require_a_new_completed_sleep_and_unambiguous_rtc_irq() {
        for before in [0, 1, 47, u64::MAX - 2] {
            assert!(resumed(before, before + 1));
            assert!(!resumed(before, before));
            assert!(!resumed(before, before + 2));
        }
        assert!(!resumed(u64::MAX, 0));
        let lines = "  10: 1 1 Edge key\n 201: 0 1 Edge pm8xxx_rtc_alarm\n";
        assert!(alarm(201, lines));
        assert!(!alarm(10, lines));
        assert!(!alarm(20, lines));
        assert!(!alarm(201, &lines.repeat(2)));
        assert!(!alarm(201, "201: 0 pm8xxx_rtc_alarm, key"));
        assert!(!alarm(0, "0: pm8xxx_rtc_alarm"));
    }

    #[test]
    fn only_one_known_panel_and_no_external_output() {
        let root = std::env::temp_dir().join(format!("uke-rtc-panel-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let output = |name: &str, status: &str, enabled: &str| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("status"), status).unwrap();
            fs::write(dir.join("enabled"), enabled).unwrap();
        };
        assert_eq!(panel(&root), None);
        output("card2-Writeback-1", "unknown\n", "disabled\n");
        output("card2-DP-1", "disconnected\n", "disabled\n");
        output("card2-DSI-1", "connected\n", "disabled\n");
        assert_eq!(panel(&root), Some(false));
        output("card2-DSI-1", "connected\n", "enabled\n");
        assert_eq!(panel(&root), Some(true));
        for status in ["connected\n", "unknown\n", ""] {
            output("card2-DP-1", status, "disabled\n");
            assert_eq!(panel(&root), None);
        }
        output("card2-DP-1", "disconnected\n", "enabled\n");
        assert_eq!(panel(&root), None);
        output("card2-DP-1", "disconnected\n", "disabled\n");
        fs::remove_file(root.join("card2-DP-1/status")).unwrap();
        assert_eq!(panel(&root), None);
        output("card2-DP-1", "disconnected\n", "disabled\n");
        output("card0-DSI-1", "connected\n", "enabled\n");
        assert_eq!(panel(&root), None);
        fs::remove_dir_all(root).unwrap();
    }
}
