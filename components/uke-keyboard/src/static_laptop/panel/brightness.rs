// SPDX-License-Identifier: MIT
//! The desktop owns its own brightness. Use logind only during DSI scanout,
//! never change PowerDevil, KWin's output configuration or an external display.
// Shared with Uke Control's public normal-range brightness curve.
mod points;

use dbus::blocking::{Connection, stdintf::org_freedesktop_dbus::Properties};
use dbus::channel::{BusType, Channel};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

// Private worker commands, outside the 0 (sensor) to 100 (manual) range.
pub(super) const BLANK: u8 = 101;
pub(super) const RESTORE: u8 = 102;
const PANEL: &str = "uke-backlight";
const SENSOR: &str = "net.hadess.SensorProxy";
const SENSOR_PATH: &str = "/net/hadess/SensorProxy";
const WAIT: Duration = Duration::from_millis(250);

fn read(field: &str) -> Option<u32> {
    fs::read_to_string(format!("/sys/class/backlight/{PANEL}/{field}"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

fn leased() -> bool {
    fs::read_to_string("/sys/class/misc/uke-keyboard-panel/role")
        .is_ok_and(|s| s.trim() == "scanout")
}

fn curve(json: &Value) -> Option<Vec<(f64, f64)>> {
    let mut outputs = json.as_array()?.iter().filter(|v| v["name"] == "outputs");
    let mut panels = outputs.next()?["data"]
        .as_array()?
        .iter()
        .filter(|v| v["connectorName"] == "DSI-1");
    let points = panels.next()?["autoBrightnessCurve"].as_array()?;
    if outputs.next().is_some() || panels.next().is_some() || !(2..=4096).contains(&points.len()) {
        return None;
    }
    let mut previous = -1.0;
    let mut result = Vec::with_capacity(points.len());
    for point in points {
        let pair = point.as_array()?;
        let (x, y) = (pair.first()?.as_f64()?, pair.get(1)?.as_f64()?);
        if pair.len() != 2
            || x <= previous
            || !(0.0..=100_000.0).contains(&x)
            || !(0.0..=1.0).contains(&y)
        {
            return None;
        }
        previous = x;
        result.push((x, y));
    }
    Some(result)
}

fn configured_curve() -> Option<Vec<(f64, f64)>> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let file = fs::File::open(config.join("kwinoutputconfig.json")).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 1024 * 1024 {
        return None;
    }
    curve(&serde_json::from_reader(file.take(1024 * 1024)).ok()?)
}

fn level(points: &[(f64, f64)], lux: f64) -> Option<f64> {
    if !lux.is_finite() || lux < 0.0 {
        return None;
    }
    let i = points.partition_point(|p| p.0 < lux);
    if i == 0 {
        return Some(points.first()?.1);
    }
    let (x, a) = points[i - 1];
    let Some(&(y, b)) = points.get(i) else {
        return Some(a);
    };
    Some(a + (b - a) * (lux - x) / (y - x))
}

#[derive(Clone, Copy)]
pub(super) struct Snapshot {
    saved: u32,
    max: u32,
}

impl Snapshot {
    pub(super) fn capture() -> Option<Self> {
        let saved = read("brightness")?;
        let max = read("max_brightness")?;
        (max <= 1_000_000 && (1..=max).contains(&saved)).then_some(Self { saved, max })
    }
    pub(super) fn percent(self) -> u8 {
        ((self.saved * 100 + self.max / 2) / self.max).clamp(1, 100) as u8
    }
}

pub(super) struct Control {
    pub(super) socket: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl Control {
    pub(super) fn start(snapshot: Snapshot) -> Option<Self> {
        let (socket, mut peer) = UnixStream::pair().ok()?;
        let worker = std::thread::Builder::new()
            .name("uke-panel-light".into())
            .spawn(move || {
                if run(&mut peer, snapshot).is_none() {
                    let _ = peer.write_all(&[0]);
                }
            })
            .ok()?;
        Some(Self {
            socket,
            worker: Some(worker),
        })
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Light {
    bus: Connection,
    snapshot: Snapshot,
    last: Option<u32>,
}

impl Light {
    fn set(&mut self, value: u32) -> Option<()> {
        if value == 0 {
            return None;
        }
        self.write_level(value)
    }

    fn write_level(&mut self, value: u32) -> Option<()> {
        if !leased() || value > self.snapshot.max {
            return None;
        }
        let login = self.bus.with_proxy(
            "org.freedesktop.login1",
            "/org/freedesktop/login1/session/auto",
            WAIT,
        );
        let _: () = login
            .method_call(
                "org.freedesktop.login1.Session",
                "SetBrightness",
                ("backlight", PANEL, value),
            )
            .ok()?;
        self.last = Some(value);
        Some(())
    }
}

impl Drop for Light {
    fn drop(&mut self) {
        // Preserve a later change made by the user or another brightness owner.
        if self.last.is_some() && read("brightness") == self.last {
            let _ = self.set(self.snapshot.saved);
        }
    }
}

fn run(peer: &mut UnixStream, snapshot: Snapshot) -> Option<()> {
    let mut channel = Channel::get_private(BusType::System).ok()?;
    channel.set_watch_enabled(true);
    let mut light = Light {
        bus: Connection::from(channel),
        snapshot,
        last: None,
    };
    let mut points: Option<Vec<(f64, f64)>> = None;
    let mut subscribed = false;
    let mut restore = None;
    loop {
        let mut fds = [
            peer.as_raw_fd(),
            if points.is_some() {
                light.bus.channel().watch().fd
            } else {
                -1
            },
        ]
        .map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // Both descriptors are owned by this worker. No periodic sensor reads.
        if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if fds[0].revents & !libc::POLLIN != 0 {
            return Some(());
        }
        let sensor = light.bus.with_proxy(SENSOR, SENSOR_PATH, WAIT);
        let lux = if fds[0].revents != 0 {
            let mut command = [0u8; 1];
            let len = peer.read(&mut command).ok()?;
            if len == 0 {
                return Some(());
            }
            let percent = command[len - 1];
            // A full DSI modeset-off disables single-touch reporting. Keep
            // the lease and blank only its backlight until DP-1 wakes.
            if percent == BLANK {
                if restore.is_none() && let Some(level) = Snapshot::capture() {
                    restore = Some(level.saved);
                    if light.write_level(0).is_none() {
                        // Some providers refuse zero. Use the lowest nonzero
                        // level with the opaque shade in that case.
                        light.set(1)?;
                    }
                }
                continue;
            }
            if percent == RESTORE {
                if let Some(value) = restore.take()
                    && read("brightness") == light.last
                {
                    light.set(value)?;
                }
                continue;
            }
            if restore.is_some() {
                continue;
            }
            if percent != 0 {
                if points.take().is_some() {
                    let _: Result<(), _> = sensor.method_call(SENSOR, "ReleaseLight", ());
                }
                let value = (u32::from(percent.min(100)) * snapshot.max + 50) / 100;
                light.set(value.max(1))?;
                continue;
            }
            // A one-point learned curve cannot interpolate between light
            // levels. Use Control's normal-range curve without changing KWin.
            let config = configured_curve().or_else(|| points::curve().ok())?;
            if !subscribed {
                light.bus.add_match_no_cb("type='signal',sender='net.hadess.SensorProxy',path='/net/hadess/SensorProxy',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='net.hadess.SensorProxy'").ok()?;
                subscribed = true;
            }
            if !sensor.get::<bool>(SENSOR, "HasAmbientLight").ok()?
                || sensor.get::<String>(SENSOR, "LightLevelUnit").ok()? != "lux"
            {
                return None;
            }
            if points.is_none() {
                let _: () = sensor.method_call(SENSOR, "ClaimLight", ()).ok()?;
            }
            points = Some(config);
            sensor.get::<f64>(SENSOR, "LightLevel").ok()?
        } else {
            light.bus.channel().read_write(Some(Duration::ZERO)).ok()?;
            let mut latest = None;
            while let Some(msg) = light.bus.channel().pop_message() {
                if let Ok((iface, changes)) = msg.read2::<String, dbus::arg::PropMap>()
                    && iface == SENSOR
                    && let Some(lux) = dbus::arg::prop_cast::<f64>(&changes, "LightLevel")
                {
                    latest = Some(*lux);
                }
            }
            let Some(lux) = latest else { continue };
            lux
        };
        if restore.is_some() {
            continue;
        }
        let Some(scale) = level(points.as_deref()?, lux) else {
            continue;
        };
        let value = (scale * f64::from(snapshot.max)).round().max(1.0) as u32;
        if light
            .last
            .is_none_or(|last| last.abs_diff(value) > snapshot.max / 100)
        {
            light.set(value)?;
            peer.write_all(&[Snapshot {
                saved: value,
                ..snapshot
            }
            .percent()])
                .ok()?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_learned_point_needs_the_normal_range_curve() {
        let data = serde_json::json!([{"name":"outputs","data":[
            {"connectorName":"DSI-1","autoBrightnessCurve":[[0,0.25]]}
        ]}]);
        assert!(curve(&data).is_none());
        let fallback = points::curve().unwrap();
        let dark = level(&fallback, 0.0).unwrap();
        let bright = level(&fallback, 10000.0).unwrap();
        assert!(dark > 0.0 && dark < bright && bright <= 1.0);
    }

    #[test]
    fn only_the_internal_curve_and_valid_light_samples_are_used() {
        let mut config = serde_json::json!([{"name":"outputs","data":[
            {"connectorName":"DP-1","autoBrightnessCurve":[[0,0.8],[100,1]]},
            {"connectorName":"DSI-1","autoBrightnessCurve":[[0,0.1],[100,0.5]]}
        ]}]);
        let c = curve(&config).unwrap();
        assert!((level(&c, 50.0).unwrap() - 0.3).abs() < 1e-6);
        assert_eq!(level(&c, 900.0), Some(0.5));
        assert_eq!(level(&c, -1.0), None);
        assert_eq!(level(&c, f64::NAN), None);
        config[0]["data"][0]["connectorName"] = "DSI-1".into();
        assert!(curve(&config).is_none());
    }
}
