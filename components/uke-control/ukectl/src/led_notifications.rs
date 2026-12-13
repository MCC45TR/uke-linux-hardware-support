// SPDX-License-Identifier: MIT
use crate::{bus::{Argument, Bus}, led_pattern::Pattern, lights};
use serde::{Deserialize, Serialize};
use std::ffi::{CString, OsString};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const UNIT: &str = "uke-control-notification-light.service";
const USAGE: &str = "ukectl led notifications status|on|off|preview|set on|off steady|blink|breathe accent|#RRGGBB LEVEL(1..8) SECONDS(1..10)";
const INVALID: &str = "Invalid notification light settings";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Rule {
    enabled: bool,
    pattern: String,
    color: String,
    level: u32,
    seconds: u32,
}

impl Default for Rule {
    fn default() -> Self {
        Self { enabled: false, pattern: "blink".into(), color: "accent".into(), level: 4, seconds: 3 }
    }
}

impl Rule {
    fn validate(self) -> Result<Self, String> {
        if Pattern::parse(&self.pattern).is_none() || !(1..=8).contains(&self.level)
            || !(1..=10).contains(&self.seconds)
            || (self.color != "accent" && (!self.color.starts_with('#')
                || lights::hex(self.color.as_ref())? == [0, 0, 0]))
        {
            return Err(INVALID.into());
        }
        Ok(self)
    }

    fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice::<Self>(&bytes).map_err(|_| INVALID)?.validate(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("Cannot read notification light settings".into()),
        }
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let mut out = OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp)?;
        let result = out.write_all(&serde_json::to_vec(self)?).and_then(|_| fs::rename(&tmp, path));
        if result.is_err() { let _ = fs::remove_file(tmp); }
        result
    }

    fn show(&self) -> Result<(), String> {
        let color = if self.color == "accent" {
            accent().unwrap_or_else(|| "#3584e4".into())
        } else { self.color.clone() };
        let color = CString::new(color).map_err(|_| INVALID)?;
        let pattern = CString::new(self.pattern.as_str()).map_err(|_| INVALID)?;
        rgb(c"Notify", &[Argument::String(&color), Argument::String(&pattern),
            Argument::Unsigned(self.level), Argument::Unsigned(self.seconds)])
    }
}

fn rgb(method: &std::ffi::CStr, args: &[Argument<'_>]) -> Result<(), String> {
    let bus = Bus::open(false).ok_or("System bus unavailable")?;
    bus.call_activating(c"org.senemos.Uke.Rgb", c"/org/senemos/Uke/Rgb", c"org.senemos.Uke.Rgb1",
        method, args, "Notification light unavailable")?;
    Ok(())
}

fn accent() -> Option<String> {
    let bus = Bus::open(true)?;
    let mut request = bus.request(c"org.freedesktop.portal.Desktop", c"/org/freedesktop/portal/desktop",
        c"org.freedesktop.portal.Settings", c"ReadOne")?;
    request.append_string(c"org.freedesktop.appearance")?;
    request.append_string(c"accent-color")?;
    let mut reply = bus.send(&request, Duration::from_millis(600))?;
    reply.enter(b'v', c"(ddd)").ok()?.then_some(())?;
    reply.enter(b'r', c"ddd").ok()?.then_some(())?;
    let mut rgb = 0u32;
    for _ in 0..3 {
        let channel = reply.basic(b'd')?.as_f64()?;
        if !(0.0..=1.0).contains(&channel) { return None; }
        rgb = (rgb << 8) | (channel * 255.0).round() as u32;
    }
    (rgb != 0).then(|| format!("#{rgb:06x}"))
}

#[link(name = "systemd")]
extern "C" {
    fn sd_notify(unset: libc::c_int, state: *const libc::c_char) -> libc::c_int;
}

fn watch(rule: Rule) -> Result<(), String> {
    if !rule.enabled {
        unsafe { sd_notify(1, c"READY=1".as_ptr()); }
        return Ok(());
    }
    let bus = Bus::open(true).ok_or("Session bus unavailable")?;
    bus.monitor_notifications().ok_or("Notification monitoring unavailable")?;
    // Only report readiness after the session bus accepted both match rules.
    unsafe { sd_notify(1, c"READY=1".as_ptr()); }
    let mut next = Instant::now();
    loop {
        if bus.next_notification().map_err(|_| "Notification monitor disconnected")? && Instant::now() >= next {
            // Coalesce bursts. Never log notification content or hold a hardware fd.
            let shown = rule.show().is_ok();
            next = Instant::now() + Duration::from_secs(if shown { rule.seconds.into() } else { 1 });
        }
    }
}

fn apply(rule: &Rule) -> bool {
    Command::new("/usr/bin/systemctl").args(["--user", if rule.enabled { "restart" } else { "stop" }, UNIT])
        .status().is_ok_and(|s| s.success())
}

pub fn command(args: &[OsString]) -> Result<(), String> {
    let args = args.strip_suffix(&[OsString::from("--json")]).unwrap_or(args);
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")).filter(|p| p.is_absolute()))
        .ok_or("No configuration directory")?;
    let path = base.join("uke-control/notification-light.json");
    let old = Rule::load(&path)?;
    let args = args.iter().map(|v| v.to_str().unwrap_or("")).collect::<Vec<_>>();
    let rule = match args.as_slice() {
        ["watch"] => return watch(old),
        ["status"] | [] => old,
        ["preview"] => { old.show()?; old }
        ["--help"] | ["-h"] => { println!("{USAGE}"); return Ok(()); }
        _ => {
            let rule = match args.as_slice() {
                [state @ ("on" | "off")] => Rule { enabled: *state == "on", ..old.clone() },
                ["set", state @ ("on" | "off"), pattern, color, level, seconds] => Rule {
                    enabled: *state == "on", pattern: pattern.to_string(), color: color.to_string(),
                    level: level.parse().map_err(|_| USAGE)?, seconds: seconds.parse().map_err(|_| USAGE)?,
                }.validate()?,
                _ => return Err(USAGE.into()),
            };
            if unsafe { libc::geteuid() } == 0 { return Err("Use your desktop account".into()); }
            rule.save(&path).map_err(|_| "Cannot save notification light settings")?;
            if !apply(&rule) {
                old.save(&path).map_err(|_| "Cannot restore notification light settings")?;
                let _ = apply(&old);
                return Err("Cannot apply notification light settings".into());
            }
            if old.enabled { let _ = rgb(c"CancelNotification", &[]); }
            rule
        }
    };
    println!("{}", serde_json::to_string(&rule).map_err(|_| INVALID)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a private dbus-run-session"]
    fn notification_session() {
        let bus = Bus::open(true).unwrap();
        bus.monitor_notifications().unwrap();
        let send = |path: &str, interface: &str, member: &str, body: &[&str]| {
            assert!(Command::new("busctl").args(["--user", "--auto-start=no", "--expect-reply=no", "call",
                interface, path, interface, member]).args(body).status().unwrap().success());
        };
        send("/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify", &["s", "invalid"]);
        send("/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify",
            &["susssasa{sv}i", "Fixture", "0", "", "", "", "0", "0", "500"]);
        send("/org/gtk/Notifications", "org.gtk.Notifications", "AddNotification",
            &["ssa{sv}", "test", "fixture", "0"]);
        for _ in 0..2 { while !bus.next_notification().unwrap() {} }
    }

    #[test]
    fn defaults_off_and_rejects_bad_settings() {
        let rule = Rule::default();
        assert!(!rule.enabled);
        assert!(rule.clone().validate().is_ok());
        for color in ["#000000", "ffffff", "#ffaz00", ""] {
            assert!(Rule { color: color.into(), ..rule.clone() }.validate().is_err());
        }
        assert!(Rule { pattern: "unknown".into(), ..rule.clone() }.validate().is_err());
        assert!(Rule { level: 9, ..rule.clone() }.validate().is_err());
        assert!(Rule { seconds: 0, ..rule }.validate().is_err());
    }
}
