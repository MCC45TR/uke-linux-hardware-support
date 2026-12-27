// SPDX-License-Identifier: MIT

use crate::{bus::{Bus, Message}, drm::PlymouthPanel, process, state};
use std::ffi::{c_char, c_int, CStr, CString};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const SERVICE: &CStr = c"org.freedesktop.systemd1";
const PROPERTIES: &CStr = c"org.freedesktop.DBus.Properties";
const UNIT: &CStr = c"/org/freedesktop/systemd1/unit/plasmalogin_2eservice";
const BUS_TIMEOUT: Duration = Duration::from_millis(300);
const HANDOFF_DEADLINE: Duration = Duration::from_secs(8);

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_notify(unset_environment: c_int, state: *const c_char) -> c_int;
    fn sd_notify_barrier(unset_environment: c_int, timeout: u64) -> c_int;
}

fn systemd(bus: &Bus, path: &CStr, interface: &CStr, method: &CStr, arguments: &[&CStr]) -> Option<Message> {
    bus.call_bounded(SERVICE, path, interface, method, arguments, Instant::now() + BUS_TIMEOUT, BUS_TIMEOUT)
}

fn start_job() -> Option<bool> {
    let bus = Bus::open(false)?;
    let mut alias = systemd(&bus, c"/org/freedesktop/systemd1", c"org.freedesktop.systemd1.Manager",
        c"GetUnit", &[c"display-manager.service"])?;
    if alias.string(b'o')?.as_bytes() != UNIT.to_bytes() {
        return Some(false);
    }
    let mut job = systemd(&bus, UNIT, PROPERTIES, c"Get", &[c"org.freedesktop.systemd1.Unit", c"Job"])?;
    if !job.enter(b'v', c"(uo)").ok()? || !job.enter(b'r', c"uo").ok()? {
        return None;
    }
    if job.basic(b'u')?.as_u64()? == 0 {
        return Some(false);
    }
    let path = CString::new(job.string(b'o')?).ok()?;
    job.exit().ok()?;
    job.exit().ok()?;
    let mut kind = systemd(&bus, &path, PROPERTIES, c"Get", &[c"org.freedesktop.systemd1.Job", c"JobType"])?;
    Some(kind.variant(b's').ok()?.as_str()? == "start")
}

fn plymouth(action: &str, retain: bool) -> u8 {
    let mut command = Command::new("/usr/bin/plymouth");
    command.arg(action);
    if retain { command.arg("--retain-splash"); }
    process::report(&mut command, Duration::from_secs(2), 8192).0
}

trait Handoff {
    fn splash(&mut self) -> u32;
    fn frame(&self) -> u32;
    fn deactivate(&self) -> bool;
    fn ready(&self) -> bool;
    fn quit(&mut self, retain: bool) -> bool;
    fn now(&self) -> Instant;
    fn delay(&mut self, interval: Duration);
    fn note(&self, message: &str);
}

fn finish(boot: &mut impl Handoff) -> u8 {
    let splash = boot.splash();
    if splash == 0 {
        let stopped = boot.quit(false);
        return u8::from(!(boot.ready() && stopped));
    }
    // A timed-out client may already have deactivated the daemon.
    if !boot.deactivate() {
        let stopped = boot.quit(true);
        return u8::from(!(boot.ready() && stopped));
    }
    if !boot.ready() {
        boot.quit(true);
        return 1;
    }
    let started = boot.now();
    let deadline = started + HANDOFF_DEADLINE;
    loop {
        let now = boot.now();
        if now >= deadline { break; }
        let frame = boot.frame();
        if frame != 0 && frame != splash {
            boot.note(&format!("native panel replaced the Plymouth framebuffer after {} ms",
                now.saturating_duration_since(started).as_millis()));
            return u8::from(!boot.quit(true));
        }
        let interval = if now.saturating_duration_since(started) < Duration::from_secs(2) {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(150)
        };
        boot.delay(interval.min(deadline.saturating_duration_since(now)));
    }
    boot.note("native panel handoff reached its eight-second deadline");
    u8::from(!boot.quit(true))
}

#[derive(Default)]
struct Boot {
    panel: Option<PlymouthPanel>,
}

impl Handoff for Boot {
    fn splash(&mut self) -> u32 {
        let board = state::read_bounded(Path::new("/proc/device-tree/compatible"), 4096).unwrap_or_default();
        if board.split(|byte| *byte == 0).next() != Some(&b"xiaomi,uke"[..]) || start_job() != Some(true)
            || plymouth("--ping", false) != 0
        {
            return 0;
        }
        let Some((panel, frame)) = PlymouthPanel::open() else { return 0 };
        events::send("login");
        self.panel = Some(panel);
        frame
    }

    fn frame(&self) -> u32 { self.panel.as_ref().map_or(0, PlymouthPanel::frame) }
    fn deactivate(&self) -> bool { plymouth("deactivate", false) == 0 }

    fn ready(&self) -> bool {
        // The barrier keeps the process alive until PID 1 handles READY.
        unsafe { sd_notify(0, c"READY=1".as_ptr()) > 0 && sd_notify_barrier(0, 500_000) > 0 }
    }

    fn quit(&mut self, retain: bool) -> bool {
        self.panel = None;
        // An immediate status 1 means that the daemon has already stopped.
        plymouth("quit", retain) == 0 || plymouth("--ping", false) == 1
    }

    fn now(&self) -> Instant { Instant::now() }
    fn delay(&mut self, interval: Duration) { std::thread::sleep(interval); }
    fn note(&self, message: &str) { eprintln!("Plymouth: {message}"); }
}

pub fn handoff() -> u8 {
    if unsafe { libc::geteuid() } != 0 || std::env::var_os("NOTIFY_SOCKET").is_none() {
        return 1;
    }
    finish(&mut Boot::default())
}

pub fn recover() -> u8 {
    if unsafe { libc::geteuid() } != 0
        || std::env::var_os("SERVICE_RESULT").is_none_or(|result| result == "success")
    {
        return 0;
    }
    u8::from(!Boot::default().quit(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fixture {
        now: Instant,
        time: Duration,
        splash: u32,
        changed_after: Duration,
        deactivate: bool,
        ready: bool,
        quit: bool,
        calls: RefCell<Vec<&'static str>>,
    }

    impl Default for Fixture {
        fn default() -> Self {
            Self { now: Instant::now(), time: Duration::ZERO, splash: 11, changed_after: Duration::from_millis(200),
                deactivate: true, ready: true, quit: true, calls: RefCell::new(Vec::new()) }
        }
    }

    impl Handoff for Fixture {
        fn splash(&mut self) -> u32 { self.calls.get_mut().push("splash"); self.splash }
        fn frame(&self) -> u32 { if self.time >= self.changed_after { 12 } else { 11 } }
        fn deactivate(&self) -> bool { self.calls.borrow_mut().push("deactivate"); self.deactivate }
        fn ready(&self) -> bool { self.calls.borrow_mut().push("ready"); self.ready }
        fn quit(&mut self, retain: bool) -> bool {
            self.calls.get_mut().push(if retain { "quit retain" } else { "quit" });
            self.quit
        }
        fn now(&self) -> Instant { self.now + self.time }
        fn delay(&mut self, interval: Duration) { self.time += interval; }
        fn note(&self, message: &str) {
            self.calls.borrow_mut().push(if message.contains("deadline") { "deadline" } else { "replacement" });
        }
    }

    #[test]
    fn respects_readiness_replacement_and_the_existing_timeout_order() {
        let mut success = Fixture::default();
        assert_eq!(finish(&mut success), 0);
        assert_eq!(success.calls.into_inner(), ["splash", "deactivate", "ready", "replacement", "quit retain"]);
        assert_eq!(success.time, Duration::from_millis(200));

        let mut timeout = Fixture { changed_after: Duration::from_secs(9), ..Fixture::default() };
        assert_eq!(finish(&mut timeout), 0);
        assert_eq!(timeout.calls.into_inner(), ["splash", "deactivate", "ready", "deadline", "quit retain"]);
        assert_eq!(timeout.time, Duration::from_secs(8));

        let mut absent = Fixture { splash: 0, ..Fixture::default() };
        assert_eq!(finish(&mut absent), 0);
        assert_eq!(absent.calls.into_inner(), ["splash", "quit", "ready"]);

        let mut failed = Fixture { deactivate: false, ..Fixture::default() };
        assert_eq!(finish(&mut failed), 0);
        assert_eq!(failed.calls.into_inner(), ["splash", "deactivate", "quit retain", "ready"]);

        let mut failed = Fixture { ready: false, ..Fixture::default() };
        assert_eq!(finish(&mut failed), 1);
        assert_eq!(failed.calls.into_inner(), ["splash", "deactivate", "ready", "quit retain"]);
    }
}

pub mod events;
mod thermal;

// GDM owns deactivation and quit, including the fallback on failure. Observe
// only the physical framebuffer id in a bounded, independent startup service.
fn observe_gdm() {
    if !crate::kernel_update::device::board(Path::new("/")) || plymouth("--ping", false) != 0 {
        return;
    }
    let Some((panel, frame)) = PlymouthPanel::open() else { return };
    if frame == 0 { return; }
    let start = Instant::now();
    while start.elapsed() < HANDOFF_DEADLINE {
        std::thread::sleep(Duration::from_millis(80));
        let next = panel.frame();
        if next != 0 && next != frame {
            eprintln!("Plymouth: GDM panel framebuffer changed after {} ms", start.elapsed().as_millis());
            return;
        }
    }
    eprintln!("Plymouth: no GDM framebuffer replacement observed within eight seconds");
}
