// SPDX-License-Identifier: MIT
// The passive reader never enumerates applications, connections or addresses.
use std::collections::BTreeMap;

type Counters = BTreeMap<String, (u64, u64)>;

fn counters(text: &str) -> Option<Counters> {
    let mut lines = text.lines();
    if !lines.next()?.contains("Receive") || !lines.next()?.contains("bytes") {
        return None;
    }
    let mut out = Counters::new();
    for line in lines {
        let (name, stats) = line.split_once(':')?;
        let name = name.trim();
        if name == "lo" {
            continue;
        }
        let values: Vec<_> = stats.split_ascii_whitespace().collect();
        if name.is_empty() || values.len() != 16 || out.len() >= 128 {
            return None;
        }
        let pair = (values[0].parse().ok()?, values[8].parse().ok()?);
        if out.insert(name.to_owned(), pair).is_some() {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

#[derive(Default)]
struct Window {
    last: Counters,
    runs: BTreeMap<String, [u8; 2]>,
    quiet: u8,
}

impl Window {
    // One large direction suffices. Do not combine virtual and physical
    // counters for the same traffic. Keep a short grace across server stalls.
    fn update(&mut self, snapshot: Option<Counters>) -> bool {
        let Some(current) = snapshot else {
            *self = Self::default();
            return false;
        };
        // A short keepalive or metadata exchange should not reset the
        // desktop idle timer. Track slower transfers per link and direction.
        let mut busy = false;
        let mut runs = BTreeMap::new();
        for (name, (rx, tx)) in &current {
            let Some((a, b)) = self.last.get(name) else {
                continue;
            };
            if rx < a || tx < b {
                continue;
            }
            let mut streak = self.runs.get(name).copied().unwrap_or_default();
            for (bytes, run) in [rx - a, tx - b].into_iter().zip(&mut streak) {
                *run = if bytes >= 4096 {
                    run.saturating_add(1)
                } else {
                    0
                };
                busy |= bytes >= 32768 || *run >= 3;
            }
            if streak != [0, 0] {
                runs.insert(name.clone(), streak);
            }
        }
        self.last = current;
        self.runs = runs;
        self.quiet = if busy {
            2
        } else {
            self.quiet.saturating_sub(1)
        };
        self.quiet != 0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_background_bursts_do_not_renew_idle_block() {
        let mut w = Window::default();
        let (mut rx, mut tx) = (0, 0);
        for (r, t) in [
            (0, 0),
            (9500, 10200),
            (220, 150),
            (13800, 16000),
            (300, 210),
            (8700, 5700),
            (500, 5900),
            (242, 192),
            (120, 55),
        ] {
            rx += r;
            tx += t;
            assert!(!w.update(Some(BTreeMap::from([("wlan0".into(), (rx, tx))]))));
        }
    }

    #[test]
    fn require_continuity_in_one_direction_on_one_interface() {
        let mut w = Window::default();
        let mut feed = |key: &str, rx, tx| w.update(Some(BTreeMap::from([(key.into(), (rx, tx))])));
        for (key, rx, tx) in [
            ("wlan0", 0, 0),
            ("wlan0", 4096, 0),
            ("wlan0", 8192, 0),
            ("wlan0", 8192, 4096),
            ("wlan0", 8192, 8192),
            ("usb0", 8192, 12288),
            ("usb0", 8192, 16384),
            ("usb0", 8192, 20480),
        ] {
            assert!(!feed(key, rx, tx));
        }
        assert!(feed("usb0", 8192, 24576));
        assert!(feed("usb0", 8192, 24576));
        assert!(!feed("usb0", 8192, 24576));
    }
    use super::*;

    fn line(name: &str, rx: u64, tx: u64) -> String {
        format!("{name}: {rx} 2 0 0 0 0 0 0 {tx} 1 0 0 0 0 0 0\n")
    }

    #[test]
    fn receive_upload_then_release_without_another_application_event() {
        for key in ["wlan0", "enp2s0", "usb0"] {
            for sending in [true, false] {
                let mut w = Window::default();
                let mut feed = |v| {
                    let (a, b) = if sending { (0, v) } else { (v, 0) };
                    w.update(counters(&format!(
                        "Receive\nbytes\n{}{}",
                        line(key, a, b),
                        line("lo", v, v)
                    )))
                };
                assert!(!feed(0));
                assert!(!feed(32767));
                assert!(feed(65535));
                assert!(feed(65536));
                assert!(feed(100000));
                assert!(feed(100001));
                assert!(!feed(100002));
                assert!(!feed(0));
                assert!(feed(u64::MAX));
            }
        }
    }

    #[test]
    fn no_stale_data_after_handoff_reset_or_invalid_sample() {
        let mut w = Window::default();
        let net = |n, v| counters(&format!("Receive\nbytes\n{}", line(n, v, 0)));
        assert!(!w.update(net("wlan0", 40)));
        assert!(!w.update(net("usb0", 5000000)));
        assert!(!w.update(net("usb0", 3)));
        assert!(w.update(net("usb0", 70000)));
        assert!(!w.update(None));
        assert!(!w.update(net("usb0", 50000)));
        let one = line("wlan0", 500, 100);
        for bad in [
            "".into(),
            "Receive\nbytes\nwlan0: 1 2\n".into(),
            format!("Receive\nbytes\n{one}{one}"),
            format!("Receive\nbytes\n{}", line("lo", 99999, 4)),
        ] {
            assert!(counters(&bad).is_none());
        }
    }
}

use super::{cover, property, read_bounded, Bus, Environment, Handle, Path, Session, Source};
use std::cell::RefCell;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Guard {
    timer: RefCell<Option<Source>>,
    window: RefCell<Window>,
    lease: RefCell<Option<Bus>>,
}

// Use a dedicated connection for one lease. PowerDevil tracks its unique
// name. Dropping it removes even a pending inhibition after an RPC timeout.
// Request InterruptSession alone so display blanking and locking still work.
fn acquire() -> Option<Bus> {
    let bus = Bus::open(true)?;
    let mut call = bus.request(
        c"org.kde.Solid.PowerManagement",
        c"/org/kde/Solid/PowerManagement/PolicyAgent",
        c"org.kde.Solid.PowerManagement.PolicyAgent",
        c"AddInhibition",
    )?;
    call.forbid_activation()?;
    call.append_u32(1)?;
    call.append_string(c"Uke Control")?;
    call.append_string(c"Network transfer in progress")?;
    let mut reply = bus.send(&call, Duration::from_millis(500))?;
    (reply.signature_is(c"u") && reply.unsigned()? > 0).then_some(bus)
}

unsafe extern "C" fn tick(_: Handle, _: u64, data: Handle) -> std::ffi::c_int {
    // The event loop stops and the source is removed before Session drops.
    let s = unsafe { &*data.cast::<Session>() };
    s.transfer.sample(s);
    0
}

impl Guard {
    pub(super) fn stop(&self) {
        self.timer.borrow_mut().take();
        self.lease.borrow_mut().take();
        *self.window.borrow_mut() = Window::default();
    }

    pub(super) fn restart(&self, s: &Session, sleeping: bool) {
        self.stop();
        if s.plasma && !sleeping {
            self.arm(s, 1_500_000);
        }
    }

    fn arm(&self, s: &Session, delay: u64) {
        let ok = {
            let mut slot = self.timer.borrow_mut();
            if let Some(timer) = slot.as_ref() {
                timer.reschedule_relative(delay).is_ok()
            } else {
                *slot = unsafe { s.event.monotonic_timer(delay, 250_000, tick, s.raw()) }.ok();
                slot.is_some()
            }
        };
        if !ok {
            self.stop();
        }
    }

    fn sample(&self, s: &Session) {
        let locked = || {
            if !s.active_desktop() || s.controller.try_borrow().ok()?.sleeping {
                return None;
            }
            let path = cover::seat()?;
            property(
                &s.system,
                c"org.freedesktop.login1",
                &path,
                c"org.freedesktop.login1.Session",
                c"LockedHint",
            )
        };
        if locked() != Some(true)
            || read_bounded(
                Path::new("/sys/class/power_supply/qcom-battmgr-bat/status"),
                32,
            )
            .as_deref()
                != Some(b"Discharging\n")
        {
            self.stop();
            return;
        }
        let snapshot = read_bounded(Path::new("/proc/net/dev"), 64 * 1024)
            .and_then(|bytes| counters(std::str::from_utf8(&bytes).ok()?));
        let busy = self.window.borrow_mut().update(snapshot);
        if !busy {
            self.lease.borrow_mut().take();
        } else if self.lease.borrow().is_none() {
            let lease = acquire();
            *self.lease.borrow_mut() = lease;
        }
        self.arm(s, 15_000_000);
    }
}
