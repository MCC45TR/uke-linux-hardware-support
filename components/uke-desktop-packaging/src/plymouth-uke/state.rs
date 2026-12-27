// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{eta::Eta, settings::Config};
use std::time::Instant;

use std::{
    ffi::{c_char, c_void, CStr, CString},
    fs,
    path::Path,
};
unsafe extern "C" {
    fn uke_open_locale(name: *const c_char) -> *mut c_void;
    fn uke_close_locale(locale: *mut c_void);
    fn uke_translate(locale: *mut c_void, key: *const c_char) -> *const c_char;
}
#[derive(Default)]
pub struct Messages(*mut c_void);
impl Drop for Messages {
    fn drop(&mut self) {
        unsafe { uke_close_locale(self.0) }
    }
}
fn message_locale(config: &str) -> Option<CString> {
    let setting = |key| {
        config.lines().rev().find_map(|line| {
            let (name, value) = line.trim().split_once('=')?;
            let value = value.trim().trim_matches(['"', '\'']);
            (name.trim() == key
                && !value.is_empty()
                && value.len() <= 96
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-@".contains(&b)))
            .then_some(value)
        })
    };
    CString::new(setting("LC_MESSAGES").or_else(|| setting("LANG"))?).ok()
}
impl Messages {
    fn load() -> Self {
        let config = crate::settings::read("/etc/locale.conf", 4096).unwrap_or_default();
        message_locale(&config)
            .map(|name| Self(unsafe { uke_open_locale(name.as_ptr()) }))
            .unwrap_or_default()
    }
    fn tr(&self, s: &str) -> String {
        if s.is_empty() {
            return String::new();
        }
        let Ok(key) = CString::new(s) else {
            return String::new();
        };
        // The untranslated fallback borrows key. Copy it before dropping key.
        unsafe { CStr::from_ptr(uke_translate(self.0, key.as_ptr())) }
            .to_string_lossy()
            .into_owned()
    }
    fn percent(&self, v: u8) -> String {
        self.tr("{n}%").replace("{n}", &v.to_string())
    }
}
#[test]
fn system_messages() {
    let cfg = "LANG=en_US.UTF-8\nLC_MESSAGES=\"tr_TR.UTF-8\"\n";
    assert_eq!(message_locale(cfg).unwrap().as_bytes(), b"tr_TR.UTF-8");
    assert_eq!(
        message_locale("LANG=sr_RS.UTF-8@latin").unwrap().as_bytes(),
        b"sr_RS.UTF-8@latin"
    );
    assert!(message_locale("LANG=../../tmp").is_none());
    assert!(message_locale("# LANG=fr\nLANG=$USER").is_none());
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Boot,
    Shutdown,
    Reboot,
    Update,
    Upgrade,
    Firmware,
    Reset,
}
impl Mode {
    pub fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Shutdown,
            2 => Self::Reboot,
            3 => Self::Update,
            4 => Self::Upgrade,
            5 => Self::Firmware,
            6 => Self::Reset,
            _ => Self::Boot,
        }
    }
    pub fn updating(self) -> bool {
        matches!(
            self,
            Self::Update | Self::Upgrade | Self::Firmware | Self::Reset
        )
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Setup,
    Check,
    Waiting,
    Maintenance,
    Login,
    Pending,
    Install,
    Upgrade,
    Firmware,
    Stage,
    Write(char),
    Verify,
    Trial(char),
    Rollback(char),
    Success,
    Failed,
    Partial,
    Unknown,
    Recovery,
    Bootloader,
    Fastbootd,
    Thermal,
}
use Phase::*;
impl Phase {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "setup" => Setup,
            "fsck" => Check,
            "waiting" => Waiting,
            "maintenance" => Maintenance,
            "login" => Login,
            "pending" => Pending,
            "install" => Install,
            "upgrade" => Upgrade,
            "firmware" => Firmware,
            "stage" => Stage,
            "write-a" => Write('A'),
            "write-b" => Write('B'),
            "verify" => Verify,
            "trial-a" => Trial('A'),
            "trial-b" => Trial('B'),
            "rollback-a" => Rollback('A'),
            "rollback-b" => Rollback('B'),
            "success" => Success,
            "failure" => Failed,
            "partial" => Partial,
            "unknown" => Unknown,
            "recovery" => Recovery,
            "bootloader" => Bootloader,
            "fastbootd" => Fastbootd,
            "thermal" => Thermal,
            "cancel" | "poweroff" | "reboot" => Idle,
            _ => return None,
        })
    }
    fn final_result(self) -> bool {
        matches!(self, Success | Failed | Partial | Unknown)
    }
    fn allowed(self, m: Mode) -> bool {
        match self {
            Idle => true,
            Thermal => m == Mode::Shutdown,
            Setup | Check | Waiting | Maintenance | Login | Trial(_) | Rollback(_) => {
                m == Mode::Boot
            }
            Recovery | Bootloader | Fastbootd | Pending => m == Mode::Reboot,
            Install | Upgrade | Firmware | Stage | Write(_) | Verify => m.updating(),
            Success | Failed | Partial | Unknown => {
                m.updating() || matches!(m, Mode::Shutdown | Mode::Reboot)
            }
        }
    }
    fn title(self, m: Mode) -> &'static str {
        match self {
            Idle => match m {
                Mode::Boot => "",
                Mode::Shutdown => "Shutting down",
                Mode::Reboot => "Restarting",
                Mode::Upgrade => "Upgrading Fedora",
                Mode::Firmware => "Updating firmware",
                Mode::Reset => "Resetting the system",
                Mode::Update => "Installing updates",
            },
            Setup => "Preparing first start",
            Check => "Checking the file system",
            Waiting => "Waiting for a service",
            Maintenance => "Entering maintenance mode",
            Login => "Preparing the login screen",
            Pending => "Restarting to install updates",
            Install => "Installing updates",
            Upgrade => "Upgrading Fedora",
            Firmware => "Updating firmware",
            Stage => "Preparing the new kernel",
            Write(_) => "Writing the new boot image",
            Verify => "Verifying the boot image",
            Trial(_) => "Starting the new kernel",
            Rollback(_) => "Starting the previous version",
            Success => "Update complete",
            Failed => "Update failed",
            Partial => "Packages updated. Kernel preparation failed.",
            Unknown => "Update result unavailable",
            Recovery => "Restarting into recovery",
            Bootloader => "Restarting into Fastboot",
            Fastbootd => "Restarting into fastbootd",
            Thermal => "Shutting down to prevent overheating",
        }
    }
}
#[derive(Default)]
pub struct State {
    pub cfg: Config,
    pub messages: Messages,
    pub mode: Mode,
    pub phase: Phase,
    pub progress: f64,
    pub boot_known: bool,
    pub from: f64,
    pub tween: u32,
    pub percent: Option<u8>,
    pub eta: Eta,
    pub origin: Option<Instant>,
    pub message: String,
    pub prompt: Option<String>,
    pub secret: bool,
    pub failed: String,
    pub step: u32,
    pub last_power: Option<std::time::Instant>,
    pub battery: String,
    pub kernel: String,
    pub slot: Option<char>,
}
fn value(p: &Path) -> Option<String> {
    Some(
        crate::settings::bounded(fs::File::open(p).ok()?, 256)
            .ok()?
            .trim()
            .into(),
    )
}
fn battery_state(status: &str, level: &str, charge: &str, updating: bool) -> &'static str {
    match (status, level, charge) {
        ("Charging", _, "Fast") => "Fast charging",
        ("Charging", _, _) => "Charging",
        ("Full", _, _) => "Fully charged",
        (_, "Low" | "Critical", _) => "Low battery",
        ("Discharging", _, _) if updating => "Running on battery",
        _ => "Battery",
    }
}
fn battery(updating: bool, messages: &Messages) -> Option<String> {
    let mut found = None;
    for d in fs::read_dir("/sys/class/power_supply")
        .ok()?
        .flatten()
        .take(64)
    {
        let p = d.path();
        if value(&p.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        if value(&p.join("scope")).as_deref() == Some("Device")
            || value(&p.join("present")).as_deref() == Some("0")
        {
            continue;
        }
        let Some(percent) = value(&p.join("capacity"))
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|v| *v <= 100)
        else {
            continue;
        };
        if found.is_some() {
            return None;
        }
        let attr = |name: &str| value(&p.join(name)).unwrap_or_default();
        let status = attr("status");
        let charge = if status == "Charging" {
            attr("charge_type")
        } else {
            String::new()
        };
        let state = battery_state(&status, &attr("capacity_level"), &charge, updating);
        found = Some(format!(
            "{} {}",
            messages.tr(state),
            messages.percent(percent)
        ));
    }
    found
}
impl State {
    pub fn refresh(&mut self) {
        self.cfg = Config::load();
        self.messages = Messages::load();
        self.last_power = None;
        self.refresh_power();
        self.kernel = if self.cfg.on("kernel") || self.technical() {
            value(Path::new("/proc/sys/kernel/osrelease")).unwrap_or_default()
        } else {
            String::new()
        };
        self.slot = if self.cfg.on("slot") || self.technical() {
            let cmd = crate::settings::read("/proc/cmdline", 16384);
            let boot = crate::settings::read("/proc/bootconfig", 65536).or_else(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    Ok(String::new())
                } else {
                    Err(err)
                }
            });
            cmd.ok()
                .zip(boot.ok())
                .and_then(|(cmd, boot)| observed_slot(&cmd, &boot))
        } else {
            None
        };
    }
    pub fn refresh_power(&mut self) {
        if !self.cfg.on("battery") {
            self.battery.clear();
            return;
        }
        if self.last_power.is_some_and(|t| t.elapsed().as_secs() < 5) {
            return;
        }
        self.last_power = Some(std::time::Instant::now());
        self.battery = battery(self.mode.updating(), &self.messages).unwrap_or_default();
    }
    pub fn start(&mut self, m: Mode) {
        *self = Self {
            mode: m,
            ..Self::default()
        };
        self.refresh();
        self.resume_event()
    }
    pub fn resume_event(&mut self) {
        if let Ok(s) = crate::settings::read(crate::settings::EVENT, 96) {
            self.event(s.trim())
        }
    }
    pub fn event(&mut self, name: &str) {
        let Some(p) = Phase::parse(name) else { return };
        if !p.allowed(self.mode) || p == self.phase || self.phase == Thermal {
            return;
        }
        if self.phase.final_result() && self.mode.updating() && name != "cancel" {
            return;
        }
        if matches!(self.phase, Trial(_) | Rollback(_))
            && matches!(p, Setup | Check | Waiting | Idle)
        {
            return;
        }
        self.phase = p;
        self.message.clear();
        self.failed.clear();
        if self.mode != Mode::Boot {
            self.step = 0;
        }
        self.percent = None;
        self.eta = Eta::default();
        if self.mode != Mode::Boot {
            self.progress = 0.;
            self.tween = 0;
        }
    }
    pub fn status(&mut self, s: &str, is_message: bool) {
        if let Some(name) = s.strip_prefix("uke-event:") {
            self.event(name);
            return;
        }
        if let Some(u) = s.strip_prefix("uke-boot-failure:") {
            if self.mode == Mode::Boot
                && self.cfg.on("errors")
                && (9..=255).contains(&u.len())
                && u.ends_with(".service")
                && u.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b":_.@\\-".contains(&c))
            {
                self.failed = u.into()
            }
            return;
        }
        if is_message || self.mode.updating() {
            self.message = s.chars().filter(|c| !c.is_control()).take(160).collect()
        }
    }
    pub fn update(&mut self, p: i32) {
        if self.mode.updating()
            && !self.phase.final_result()
            && !matches!(self.phase, Stage | Write(_) | Verify)
        {
            self.refresh_power();
            self.percent = (0..=100).contains(&p).then_some(p as u8);
            self.target(self.percent.unwrap_or(0) as f64 / 100.);
            let elapsed = self.origin.get_or_insert_with(Instant::now).elapsed();
            if let Some(value) = self.percent {
                self.eta.observe(value.into(), elapsed.as_millis() as u64);
            } else {
                self.eta = Eta::default();
            }
        }
    }
    pub fn remaining(&self) -> Option<u32> {
        if !self.mode.updating()
            || !self.cfg.on("stages")
            || self.cfg.get("profile") == "simple"
            || self.prompt.is_some()
            || self.percent? >= 100
        {
            return None;
        }
        self.eta.seconds(self.origin?.elapsed().as_millis() as u64)
    }
    pub fn boot(&mut self, p: f64) {
        if self.mode == Mode::Boot {
            self.boot_known = p.is_finite() && p >= 0.;
            self.target(if self.boot_known { p.min(1.) } else { 0. });
        }
    }
    pub fn password(&mut self, p: &str, n: usize) {
        self.secret = true;
        self.prompt = Some(format!(
            "{}  {}",
            if p.is_empty() {
                self.messages.tr("Unlock disk")
            } else {
                p.into()
            },
            "•".repeat(n.min(256))
        ))
    }
    fn technical(&self) -> bool {
        self.cfg.get("profile") == "technical"
    }
    pub fn text(&self, private: bool) -> String {
        if let Some(p) = &self.prompt {
            return if private {
                p.clone()
            } else {
                self.messages.tr("Use the built-in screen")
            };
        }
        let mut lines = Vec::new();
        let details = self.cfg.get("profile") != "simple" && self.cfg.on("stages");
        let p = self.phase;
        let mut title = self.messages.tr(p.title(self.mode));

        if !self.failed.is_empty() {
            title = self.messages.tr("A service failed to start");
            if self.technical() && private {
                lines.push(self.failed.clone())
            }
        } else if self.mode.updating() && !p.final_result() {
            if self.percent == Some(100) {
                title = self.messages.tr("Waiting for the update result")
            } else if let Some(percent) = self.percent.filter(|_| self.cfg.on("percent")) {
                title.push_str(&format!(" {}", self.messages.percent(percent)))
            }
            if let Some(sec) = self.remaining() {
                lines.push(if sec < 60 {
                    self.messages.tr("Less than a minute remaining")
                } else {
                    self.messages
                        .tr("About {n} min remaining")
                        .replace("{n}", &sec.div_ceil(60).to_string())
                });
            }
            if details {
                lines.push(
                    self.messages
                        .tr(if p == Firmware || self.mode == Mode::Firmware {
                            "Keep power connected"
                        } else {
                            "Do not switch off your device"
                        }),
                )
            }
        } else if self.mode == Mode::Boot {
            if !details && matches!(p, Setup | Login) {
                title.clear()
            }
            if private && p == Idle && !self.message.is_empty() {
                title = self.message.clone()
            }
        } else if p.final_result() && matches!(self.mode, Mode::Reboot | Mode::Shutdown) {
            lines.push(self.messages.tr(Idle.title(self.mode)))
        }
        if !title.is_empty() {
            lines.insert(0, title)
        }
        if private
            && self.technical()
            && self.mode.updating()
            && !self.message.is_empty()
            && !p.final_result()
            && self.percent != Some(100)
        {
            lines.push(self.message.clone())
        }
        let mut detail = Vec::new();
        if private {
            if !self.kernel.is_empty() && self.mode == Mode::Boot {
                detail.push(self.kernel.clone())
            }
            if self.cfg.on("slot") || self.technical() {
                let slot = match p {
                    Write(c) | Trial(c) | Rollback(c) => Some(c),
                    _ => self.slot,
                };
                if let Some(c) = slot {
                    detail.push(format!(
                        "{} {c}",
                        self.messages.tr(if matches!(p, Write(_)) {
                            "Target slot"
                        } else {
                            "Slot"
                        })
                    ))
                }
            }
        }
        if !self.battery.is_empty() {
            detail.push(self.battery.clone())
        }
        if !detail.is_empty() {
            lines.push(detail.join(" · "))
        }
        lines.join("\n")
    }
    // Interpolate forward changes for at most five frames. Regressions,
    // completion, prompts and disabled motion always snap to the provider.
    fn target(&mut self, value: f64) {
        if value == self.progress {
            return;
        }
        self.from = self.displayed();
        self.tween = if self.progress > 0.
            && value > self.progress
            && value < 1.
            && self.cfg.on("motion")
            && self.prompt.is_none()
        {
            5
        } else {
            0
        };
        self.progress = value;
    }
    fn displayed(&self) -> f64 {
        if self.tween == 0 || !self.cfg.on("motion") {
            return self.progress;
        }
        let t = self.tween as f64 / 5.;
        self.progress - (self.progress - self.from) * t * t
    }
    pub fn advance(&mut self) {
        self.step = self.step.wrapping_add(1);
        self.tween = self.tween.saturating_sub(1);
    }
    pub fn moving(&self) -> bool {
        self.prompt.is_none()
            && !self.phase.final_result()
            && self.failed.is_empty()
            && (self.mode == Mode::Boot && !self.boot_known
                || self.mode == Mode::Reboot
                || self.mode.updating() && self.percent.is_none())
    }
    pub fn animate(&self) -> bool {
        self.cfg.on("motion")
            && self.prompt.is_none()
            && !self.phase.final_result()
            && self.failed.is_empty()
            && (self.moving()
                || self.tween > 0
                || self.mode == Mode::Shutdown && self.phase != Thermal && self.step < 8)
    }
    pub fn fade(&self) -> bool {
        self.phase != Thermal
            && self.cfg.on("fade")
            && self.cfg.on("motion")
            && self.prompt.is_none()
            && !self.phase.final_result()
    }
    pub fn opacity(&self) -> f32 {
        if !self.fade() {
            return 1.;
        }
        let x = (self.step as f32 / 8.).min(1.);
        let soft = x * x * (3. - 2. * x);
        match self.mode {
            Mode::Boot => 0.35 + 0.65 * soft,
            Mode::Shutdown => 1. - 0.9 * soft,
            _ => 1.,
        }
    }
    pub fn color(&self) -> u32 {
        if self.prompt.is_some() || self.cfg.on("contrast") {
            return 0xffffff;
        }
        if !self.failed.is_empty() {
            return 0xffbf66;
        }
        match self.phase {
            Failed | Partial | Maintenance | Thermal => 0xff525f,
            Success => 0x76dcaf,
            Recovery | Bootloader | Fastbootd | Rollback(_) | Verify | Write(_) | Unknown
            | Waiting | Firmware => 0xffbf66,
            _ if self.mode == Mode::Firmware => 0xffbf66,
            _ if self.mode == Mode::Shutdown => 0xd3dae5,
            _ => match self.cfg.get("accent") {
                "teal" => 0x45dfce,
                "violet" => 0xba9bff,
                _ => 0x76bbff,
            },
        }
    }
    pub fn span(&self, w: i32) -> (i32, i32) {
        if self.prompt.is_some() || w <= 0 {
            return (0, 0);
        }
        if self.phase.final_result() || !self.failed.is_empty() {
            return (0, w);
        }
        if self.moving() {
            // One second each way. Widen through the middle, with zero
            // velocity at each end and a centred static alternative.
            let t = if self.cfg.on("motion") {
                let x = 1. - (self.step % 64).abs_diff(32) as f64 / 32.;
                x * x * (3. - 2. * x)
            } else {
                0.5
            };
            let len = ((w as f64 * (0.18 + 0.8 * t * (1. - t))).round() as i32).clamp(1, w);
            return (((w - len) as f64 * t).round() as i32, len);
        }
        if self.mode == Mode::Shutdown && self.phase != Thermal && self.cfg.on("motion") {
            let t = self.step.min(8) as f64 / 8.;
            let n = (w as f64 * (1. - 0.75 * t * t * (3. - 2. * t))).round() as i32;
            return ((w - n) / 2, n);
        }
        if self.mode == Mode::Shutdown {
            return (0, w);
        }
        (0, (w as f64 * self.displayed()).round() as i32)
    }
}

#[test]
fn battery_labels() {
    assert_eq!(
        battery_state("Charging", "Normal", "Fast", false),
        "Fast charging"
    );
    assert_eq!(battery_state("Charging", "Normal", "", false), "Charging");
    assert_eq!(
        battery_state("Discharging", "Normal", "Fast", true),
        "Running on battery"
    );
    assert_eq!(
        battery_state("Discharging", "Low", "", false),
        "Low battery"
    );
    assert_eq!(battery_state("", "Unknown", "", false), "Battery");
}

// Match Control's bootloader observations. Active and running slots may differ.
fn observed_slot(cmd: &str, boot: &str) -> Option<char> {
    let mut args = cmd
        .split_ascii_whitespace()
        .filter_map(|t| t.strip_prefix("androidboot.slot_suffix="));
    let mut fields = boot.lines().filter_map(|line| {
        let (key, raw) = line.split_once('=')?;
        if key.trim() != "androidboot.slot_suffix" {
            return None;
        }
        let v = raw.trim();
        Some(
            v.strip_prefix('"')
                .and_then(|t| t.strip_suffix('"'))
                .unwrap_or(v),
        )
    });
    let (a, b) = (args.next(), fields.next());
    if args.next().is_some() || fields.next().is_some() || a.zip(b).is_some_and(|(l, r)| l != r) {
        return None;
    }
    match a.or(b)? {
        "_a" => Some('A'),
        "_b" => Some('B'),
        _ => None,
    }
}
#[test]
fn refuses_conflicting_slots() {
    let c = "quiet androidboot.slot_suffix=_a";
    assert_eq!(
        observed_slot(c, r#"androidboot.slot_suffix = "_a""#),
        Some('A')
    );
    assert_eq!(observed_slot(c, "androidboot.slot_suffix=_b"), None);
    assert_eq!(observed_slot(&format!("{c} {c}"), ""), None);
    assert_eq!(observed_slot("", "androidboot.slot_suffix=_b"), Some('B'));
    assert_eq!(observed_slot("", "androidboot.slot_suffix=_c"), None);
}
