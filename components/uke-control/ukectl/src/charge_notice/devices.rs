// SPDX-License-Identifier: MIT
//! Optional, cached kernel events. Never probe a physical bus from the desktop.
use crate::{
    battery_provider::verified_provider,
    bus::{Bus, DesktopNotification},
    signals,
};
use serde_json::{json, Value};
use std::{
    ffi::CStr,
    fs::{self, File},
    io::{Read, Seek},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const BATTERY: &str = "class/power_supply/qcom-battmgr-bat";
const LIGHT: &str = "class/backlight/uke-backlight/device/uke_thermal_state";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Limited,
    Normal,
    Away,
    Seated,
    Link,
    Realign,
}

fn number(text: &str) -> Option<u16> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn parse_pen(line: &str) -> Option<(State, Option<u8>)> {
    let mut fields = line.strip_suffix('\n')?.split(' ');
    if fields.next()? != "1" {
        return None;
    }
    let state = match fields.next()? {
        "away" => State::Away,
        "link" => State::Link,
        "seated" => State::Seated,
        "realign" => State::Realign,
        _ => return None,
    };
    let level = match number(fields.next()?)? {
        255 => None,
        n @ 0..=100 if matches!(state, State::Seated | State::Link) => Some(n as u8),
        _ => return None,
    };
    fields.next().is_none().then_some((state, level))
}

fn thermal(line: &str) -> Option<(State, u16, u16, u16)> {
    let mut fields = line.strip_suffix('\n')?.split(' ');
    let mut field = |name: &str| number(fields.next()?.strip_prefix(name)?).filter(|n| *n <= 2047);
    let limited = field("limited=")?;
    let requested = field("requested=")?;
    let cap = field("ceiling=")?;
    let applied = field("applied=")?;
    if fields.next().is_some()
        || limited > 1
        || cap == 0
        || (limited == 1 && requested <= cap)
        || (applied != 0 && (applied != requested.min(cap) || (requested > cap) != (limited == 1)))
    {
        return None;
    }
    Some((
        if limited == 1 {
            State::Limited
        } else {
            State::Normal
        },
        requested,
        cap,
        applied,
    ))
}

fn pen_path(sys: &Path) -> Option<PathBuf> {
    Some(verified_provider(&sys.join(BATTERY), sys)?.join("uke_pen_state"))
}

pub(super) fn with_pen(mut report: Value, sys: &Path) -> Value {
    let sample = pen_path(sys)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| parse_pen(&s));
    if let Some((state, level)) = sample {
        report["dock_telemetry"] = json!("qcom_battmgr");
        report["dock_present"] = if state == State::Realign {
            Value::Null
        } else {
            json!(state != State::Away)
        };
        report["dock_percentage"] = json!(level);
        report["charging_connection"] = json!(state == State::Link);
        report["placement_error"] = json!(state == State::Realign);
        // Keep the independent Bluetooth percentage and measured charging field unchanged.
    }
    report
}

// The six matched stock getters fall through to the default firmware
// handler. Do not turn the Android selector into a live GET or SET.
fn pps_profile(line: &str) -> Option<Value> {
    let mut f = line.strip_suffix('\n')?.split(' ');
    if f.next()? != "1" {
        return None;
    }
    let profile = f.next()?;
    if !matches!(f.next()?, "0" | "1") || !matches!(f.next()?, "0" | "1") || f.next().is_some() {
        return None;
    }
    let selector = match profile {
        "global-3.0.304.0" | "global-3.0.305.0" | "india-3.0.306.0" => 280,
        "eea-4.0.1.0" | "china-4.0.4.0" | "china-4.0.5.0" => 269,
        _ => return None,
    };
    Some(
        json!({"profile":profile,"android_selector":selector,"handler":"default","control_available":false}),
    )
}

pub(super) fn status(sys: &Path) -> Value {
    let panel = fs::read_to_string(sys.join(LIGHT))
        .ok()
        .and_then(|line| thermal(&line))
        .map(|(state, requested, ceiling, applied)| {
            json!({"limited":state==State::Limited,
            "requested":requested,"ceiling":ceiling,"applied":applied})
        });
    let pps = fs::read_to_string(sys.join(BATTERY).join("uke_gauge_features"))
        .ok()
        .and_then(|line| pps_profile(&line));
    json!({"schema":"org.uke.control.hardware-events.v1","thermal_brightness":panel,
           "pen":with_pen(json!({"dock_telemetry":"unavailable"}),sys),
           "pps_ptf":pps.unwrap_or_else(||json!({"handler":"unknown","control_available":false}))})
}

fn turkish() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty()))
        .is_some_and(|s| s.split(['_', '.', ':', '-', '@']).next() == Some("tr"))
}

impl State {
    fn notice(self, previous: Option<State>) -> Option<(&'static CStr, &'static CStr)> {
        if turkish() {
            return Some(match self {
                Self::Limited => (
                    c"Ekran parlaklığı azaltıldı",
                    c"Isınma nedeniyle ekran parlaklığı sınırlandı.",
                ),
                Self::Normal if previous == Some(Self::Limited) => (
                    c"Ekran parlaklığı normale döndü",
                    c"Isı sınırı artık parlaklığı etkilemiyor.",
                ),
                Self::Link => (c"Focus Pen", c"Şarj bağlantısı kuruldu."),
                Self::Seated => (
                    c"Focus Pen",
                    c"Kalem takıldı. Şarj bağlantısı henüz doğrulanmadı.",
                ),
                Self::Realign => (
                    c"Focus Pen",
                    c"Kalemin şarj kenarındaki konumunu kontrol edin.",
                ),
                Self::Away if previous.is_some() => {
                    (c"Focus Pen", c"Kalem şarj kenarından ayrıldı.")
                }
                _ => return None,
            });
        }
        Some(match self {
            Self::Limited => (
                c"Display brightness reduced",
                c"The thermal limit is below your brightness setting.",
            ),
            Self::Normal if previous == Some(Self::Limited) => (
                c"Display brightness restored",
                c"The thermal limit no longer restricts brightness.",
            ),
            Self::Link => (c"Focus Pen", c"Charging connection established."),
            Self::Seated => (c"Focus Pen", c"Pen attached. Charging is not confirmed."),
            Self::Realign => (
                c"Focus Pen",
                c"Check the pen position on the charging edge.",
            ),
            Self::Away if previous.is_some() => {
                (c"Focus Pen", c"Pen removed from the charging edge.")
            }
            _ => return None,
        })
    }
}

#[derive(Default)]
struct Watch {
    file: Option<File>,
    last: Option<State>,
    id: u32,
    pending: Option<(&'static CStr, &'static CStr)>,
}

impl Watch {
    fn update(&mut self, bus: &Bus, panel: bool) {
        let mut line = String::new();
        let Some(file) = self.file.as_mut() else {
            return;
        };
        if file.rewind().is_err()
            || file.take(160).read_to_string(&mut line).is_err()
            || line.is_empty()
        {
            *self = Self::default();
            return;
        }
        let sample = if panel {
            thermal(&line).map(|v| v.0)
        } else {
            parse_pen(&line).map(|v| v.0)
        };
        self.observe(sample);
        self.deliver(bus, panel);
    }

    fn observe(&mut self, sample: Option<State>) {
        let Some(state) = sample else {
            self.pending = None;
            self.last = None;
            return;
        };
        if self.last != Some(state) {
            self.pending = state.notice(self.last);
            self.last = Some(state);
        }
    }

    fn deliver(&mut self, bus: &Bus, panel: bool) {
        if let Some((title, body)) = self.pending {
            let message = DesktopNotification {
                previous: self.id,
                icon: if panel {
                    c"display-brightness-symbolic"
                } else {
                    c"input-tablet"
                },
                title,
                body,
                actions: &[],
                urgency: 1,
                resident: false,
                timeout_ms: 6500,
            };
            if let Ok(id) = bus.desktop_notification(&message, Duration::from_millis(350)) {
                self.id = id;
                self.pending = None;
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Devices {
    watches: [Watch; 2],
    next_open: Option<Instant>,
}

impl Devices {
    pub(super) fn wait(&mut self, bus: &Bus, until: Instant) {
        let now = Instant::now();
        if self.next_open.is_none_or(|t| now >= t) {
            self.next_open = Some(now + Duration::from_secs(60));
            for (i, w) in self.watches.iter_mut().enumerate() {
                if w.file.is_some() {
                    continue;
                }
                let sys = Path::new("/sys");
                let path = if i == 0 {
                    Some(sys.join(LIGHT))
                } else {
                    pen_path(sys)
                };
                w.file = path.and_then(|p| File::open(p).ok());
                w.update(bus, i == 0);
            }
        } else {
            for (i, w) in self.watches.iter_mut().enumerate() {
                w.deliver(bus, i == 0);
            }
        }
        // Reuse the protection deadline. Other events must not reset it or
        // cause an additional protection query on each brightness change.
        while !signals::stopped() && Instant::now() < until {
            let mut fds = self.watches.each_ref().map(|w| libc::pollfd {
                fd: w.file.as_ref().map_or(-1, AsRawFd::as_raw_fd),
                events: libc::POLLPRI,
                revents: 0,
            });
            let ms = until
                .saturating_duration_since(Instant::now())
                .as_millis()
                .max(1) as i32;
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, ms) };
            if n <= 0 {
                break;
            }
            for (i, fd) in fds.iter().enumerate() {
                if fd.revents & (libc::POLLNVAL | libc::POLLHUP) != 0 {
                    self.watches[i] = Watch::default();
                } else if fd.revents & libc::POLLPRI != 0 {
                    self.watches[i].update(bus, i == 0);
                } else if fd.revents != 0 {
                    self.watches[i] = Watch::default();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_epoch() {
        for s in [
            "limited=1 requested=1500 ceiling=1399 applied=1399\n",
            "limited=1 requested=1500 ceiling=1399 applied=0\n",
        ] {
            assert_eq!(thermal(s).unwrap().0, State::Limited);
        }
        for s in [
            "limited=1 requested=1500 ceiling=1600 applied=1500\n",
            "limited=0 requested=2160 ceiling=0 applied=0\n",
            "limited=0 requested=1800 ceiling=1599 applied=1599\n",
            "limited=1 requested=1500 ceiling=1399 applied=1299\n",
        ] {
            assert!(thermal(s).is_none());
        }
        assert!(State::Normal.notice(None).is_none());
        assert!(State::Normal.notice(Some(State::Limited)).is_some());
    }
    #[test]
    fn pen_status() {
        assert_eq!(parse_pen("1 link 32\n"), Some((State::Link, Some(32))));
        assert_eq!(parse_pen("1 seated 255\n"), Some((State::Seated, None)));
        assert!(State::Away.notice(None).is_none());
        assert!(State::Away.notice(Some(State::Link)).is_some());
        for s in [
            "1 away 3\n",
            "1 link 101\n",
            "2 link 80\n",
            "1 unknown 255\n",
            "1 realign 255 1\n",
        ] {
            assert!(parse_pen(s).is_none());
        }
    }
    #[test]
    fn changes_only() {
        let mut w = Watch::default();
        w.observe(Some(State::Link));
        assert!(w.pending.take().is_some());
        w.observe(Some(State::Link));
        assert!(w.pending.is_none());
        w.observe(Some(State::Seated));
        assert!(w.pending.is_some());
        w.observe(None);
        assert!(w.pending.is_none());
        w.observe(Some(State::Away));
        assert!(w.pending.is_none());
    }
    #[test]
    fn provider_identity() {
        let root = std::env::temp_dir().join(format!("uke-device-fixture-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let bat = root.join(BATTERY);
        let dev = bat.join("device");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        fs::create_dir_all(&dev).unwrap();
        fs::create_dir_all(&driver).unwrap();
        fs::write(dev.join("uke_pen_state"), "1 link 68\n").unwrap();
        assert!(pen_path(&root).is_none());
        std::os::unix::fs::symlink(&driver, dev.join("driver")).unwrap();
        let v = with_pen(json!({"charging":null,"percentage":60}), &root);
        assert_eq!(v["dock_percentage"], 68);
        assert_eq!(v["percentage"], 60);
        assert!(v["charging"].is_null());
        assert_eq!(v["charging_connection"], true);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn region() {
        for p in [
            "global-3.0.304.0",
            "india-3.0.306.0",
            "global-3.0.305.0",
            "eea-4.0.1.0",
            "china-4.0.4.0",
            "china-4.0.5.0",
        ] {
            let r = pps_profile(&format!("1 {p} 0 0\n")).unwrap();
            assert_eq!(
                r["android_selector"],
                if p.contains("-4.") { 269 } else { 280 }
            );
            assert_eq!(r["control_available"], false);
        }
        for p in [
            "1 mixed 0 0\n",
            "1 china-3.0.306.0 0 0\n",
            "2 global-3.0.304.0 0 0\n",
        ] {
            assert!(pps_profile(p).is_none());
        }
    }
}
