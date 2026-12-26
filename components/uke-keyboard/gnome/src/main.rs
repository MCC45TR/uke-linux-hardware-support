// SPDX-License-Identifier: MIT
//! Private pipes connect the Shell extension to the same input engines as Plasma.
//! No text, clipboard, or virtual input operation is exposed over the session bus.
use posture::PostureSample;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use serde_json::{Value, json};
use static_laptop::{LaptopAdmission, LaptopPolicy, LaptopTransition, MotionLease, boot_time_us};
use std::{
    env,
    io::{self, Read},
    os::unix::process::CommandExt,
    process::Command,
    time::{Duration, Instant},
};
use touchpad::{PadAction, Touchpad};

#[path = "../../src/clipboard_share.rs"]
mod clipboard_share;
#[path = "../../src/gamepad.rs"]
mod gamepad;
#[path = "../../src/glide.rs"]
mod glide;
#[path = "../../src/input.rs"]
mod input;
#[path = "../../src/static_laptop/motion.rs"]
mod motion;
#[path = "../../src/physical_keyboard.rs"]
mod physical_keyboard;
#[path = "../../src/static_laptop/posture.rs"]
mod posture;
#[path = "../../src/spelling.rs"]
mod spelling;
#[path = "../../src/suggestions.rs"]
mod suggestions;
#[path = "../../src/touchpad.rs"]
mod touchpad;
mod static_laptop {
    pub use super::{motion::*, posture::*};
}

const TIMEOUT: Duration = Duration::from_millis(400);
fn release_free_pages() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: glibc serializes access to its arenas.
    unsafe {
        libc::malloc_trim(0);
    }
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut app = Command::new("gjs");
    app.args([
        "-m",
        "/usr/share/gnome-shell/extensions/uke-keyboard@senemos.org/app.js",
    ]);
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--engine"] => engine(),
        ["--version"] => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [] | ["--settings"] | ["--preview"] | ["--check-panel-renderer"] => {
            Err(app.args(args).exec())
        }
        [mode @ ("--float" | "--desktop" | "--dock" | "--hide")] => Err(Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.gnome.Shell",
                "--object-path",
                "/org/gnome/Shell/Extensions/UkeKeyboard",
                "--method",
                "org.gnome.Shell.Extensions.UkeKeyboard.Show",
                &mode[2..],
            ])
            .exec()),
        _ => Err(io::Error::other(
            "Expected --settings, --preview, --float, --desktop, --dock, --hide, --check-panel-renderer or --version",
        )),
    }
}

fn pad_event(action: PadAction) -> Option<Value> {
    Some(match action {
        PadAction::Idle => return None,
        PadAction::Move(x, y) => json!(["move", x, y]),
        PadAction::Scroll(x, y) => json!(["scroll", x, y]),
        PadAction::Drag(down) => json!(["drag", down]),
        PadAction::Tap(button) => json!(["tap", button]),
        PadAction::FinishDoubleTap => json!(["double"]),
    })
}
fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn flag(v: &Value) -> bool {
    v.as_bool() == Some(true)
}
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}

#[derive(Default)]
struct Seat {
    devices: Option<physical_keyboard::KeyboardMonitor>,
    session: Option<gamepad::ActiveSession>,
    pads: gamepad::Gamepads,
    game: bool,
    active: bool,
    external: bool,
    allow_pad: bool,
    motion: Option<MotionLease>,
    policy: LaptopPolicy,
    hardware: Option<physical_keyboard::Peripherals>,
    unlocked: bool,
}
impl Seat {
    fn refresh(&mut self) {
        if self.devices.is_none() {
            self.devices = physical_keyboard::KeyboardMonitor::new();
        }
        if let Some(d) = &self.devices {
            self.hardware = d.connected().ok();
            self.pads.scan(d.seat());
            if self.session.as_ref().is_none_or(|s| !s.valid()) {
                self.session = gamepad::ActiveSession::connect(d.seat());
            }
            self.unlocked = self
                .session
                .as_ref()
                .is_some_and(gamepad::ActiveSession::active);
            self.pads.apply(d.seat(), self.game && self.unlocked);
        }
        println!(
            "{}",
            json!([
                "hardware",
                self.hardware.map(|h| h.keyboard),
                self.hardware.map(|h| h.mouse),
                self.pads.available()
            ])
        );
        if !self.external || !self.unlocked {
            self.motion = None;
            self.policy.provider_lost();
        } else if self.motion.is_none() {
            self.motion = MotionLease::claim(&mut self.policy).ok();
        }
    }
    fn update(&mut self) {
        // The shell only offers an external layout once its barrier is installed.
        let gate = LaptopAdmission {
            unlocked_local_session: self.unlocked,
            external_output_present: self.external,
            typing_keyboard_attached: self.hardware.map(|h| h.keyboard),
            pointer_boundary_ready: self.external,
        };
        match self
            .policy
            .transition_with_pad(gate, self.active, boot_time_us(), self.allow_pad)
        {
            LaptopTransition::Keep => return,
            LaptopTransition::Enter => self.active = true,
            LaptopTransition::Restore => self.active = false,
        }
        println!("{}", json!(["static", self.active]));
    }
}
fn engine() -> io::Result<()> {
    let mut seat = Seat::default();
    let mut pad = Touchpad::default();
    let mut words = suggestions::Suggestions::default();
    let mut expire = None;
    let worker =
        spelling::start(|r, choices| println!("{}", json!(["words", r.generation, choices])));
    let mut focus = input::InputContext::default();
    let mut offer = None;
    let stdin = io::stdin();
    let mut bytes = Vec::new();
    loop {
        let now = boot_time_us();
        let deadline = seat
            .policy
            .fresh_until_us()
            .filter(|&t| t > now)
            .into_iter()
            .chain(expire)
            .min();
        let timeout = deadline
            .map(|t| Timespec::try_from(Duration::from_micros(t.saturating_sub(now))).unwrap());
        let mut fds = vec![PollFd::new(&stdin, PollFlags::IN)];
        let mut kinds = vec!["input"];
        macro_rules! watch {
            ($name:literal,$fd:expr) => {
                if let Some(fd) = $fd {
                    kinds.push($name);
                    fds.push(PollFd::new(fd, PollFlags::IN));
                }
            };
        }
        watch!("devices", seat.devices.as_ref().map(|d| &d.socket));
        watch!("session", seat.session.as_ref());
        watch!("motion", seat.motion.as_ref());
        watch!("game", seat.pads.device());
        watch!("owner", seat.pads.session());
        match poll(&mut fds, timeout.as_ref()) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(err) => return Err(err.into()),
            _ => {}
        }
        let events: Vec<_> = fds
            .iter()
            .zip(kinds)
            .filter_map(|(f, k)| (!f.revents().is_empty()).then_some(k))
            .collect();
        drop(fds);
        if expire.is_some_and(|t| t <= boot_time_us()) {
            words = Default::default();
            expire = None;
            release_free_pages();
        }
        if events.contains(&"motion")
            && let Some(m) = &mut seat.motion
            && !m.receive(&mut seat.policy)
        {
            seat.motion = None;
        }
        if events.contains(&"session") {
            if let Some(s) = &mut seat.session {
                s.receive();
            }
            seat.refresh();
        }
        if events.contains(&"devices") && seat.devices.as_ref().is_some_and(|d| d.devices_changed())
        {
            seat.refresh();
        }
        if events.contains(&"owner") {
            seat.pads.session_changed();
            seat.refresh();
        }
        if events.contains(&"game") {
            match seat.pads.events() {
                Ok(batch) => {
                    for event in batch {
                        if let gamepad::GamepadEvent::Button {
                            button,
                            pressed: true,
                        } = event
                        {
                            println!("{}", json!(["game", button.name()]));
                        }
                    }
                }
                Err(_) => seat.pads.release(),
            }
        }
        seat.update();
        if !events.contains(&"input") {
            continue;
        }
        let mut buffer = [0u8; 8192];
        let count = stdin.lock().read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        bytes.extend_from_slice(&buffer[..count]);
        if bytes.len() > 131072 {
            return Err(io::Error::other("Message too long"));
        }
        while let Some(end) = bytes.iter().position(|b| *b == b'\n') {
            let msg: Value = serde_json::from_slice(&bytes[..end])?;
            bytes.drain(..=end);
            let id = msg[1].as_u64().unwrap_or_default();
            let response = match text(&msg[0]) {
                "seat" => {
                    seat.external = flag(&msg[1]);
                    seat.allow_pad = flag(&msg[2]);
                    seat.game = flag(&msg[3]);
                    match text(&msg[4]) {
                        "enter" => seat.policy.request_entry(),
                        "leave" => seat.policy.normal_keyboard(),
                        _ => {}
                    }
                    seat.refresh();
                    seat.update();
                    None
                }
                "pad" => pad_event(pad.update(
                    id.min(5) as u32,
                    number(&msg[2]),
                    number(&msg[3]),
                    flag(&msg[4]),
                    Instant::now(),
                )),
                "hold" => pad.hold().then(|| json!(["drag", true])),
                "cancel" => pad_event(pad.cancel()),
                "edge" => {
                    let (x, y) = pad.edge_velocity(number(&msg[1]), number(&msg[2]), flag(&msg[3]));
                    Some(json!(["edge", x, y]))
                }
                "words" => {
                    let context = text(&msg[3]);
                    let len = context.len() as u32;
                    if let Some(s) = input::SurroundingText::new(context.into(), len, len)
                        && let Some((history, prefix)) = s.touch_context()
                        && let Some(tx) = &worker
                    {
                        let _ = tx.send(spelling::Request {
                            focus: focus.activate(),
                            locale: text(&msg[2]).into(),
                            history: history.into(),
                            prefix: prefix.into(),
                            limit: msg[4].as_u64().unwrap_or(3) as usize,
                            generation: id,
                        });
                    }
                    None
                }
                "glide" => {
                    expire = Some(boot_time_us() + 60_000_000);
                    let choices = glide::Stroke::from_rows(strings(&msg[3]), strings(&msg[4]))
                        .map(|stroke| {
                            stroke.candidates(
                                words.words(text(&msg[2])),
                                flag(&msg[5]),
                                flag(&msg[6]),
                            )
                        })
                        .unwrap_or_default();
                    Some(json!(["glide", id, choices]))
                }
                "devices" => {
                    offer = dbus::blocking::Connection::new_session()
                        .ok()
                        .and_then(|bus| clipboard_share::Offer::load(&bus, id as u32, 0));
                    Some(json!([
                        "devices",
                        id,
                        offer.as_ref().map(|o| o.labels()).unwrap_or_default()
                    ]))
                }
                "share" => {
                    let sent = offer.take().is_some_and(|o| {
                        o.token == id as u32
                            && dbus::blocking::Connection::new_session().is_ok_and(|bus| {
                                o.submit(
                                    &bus,
                                    msg[2].as_u64().unwrap_or(u64::MAX) as u32,
                                    text(&msg[3]),
                                    || {
                                        seat.session
                                            .as_ref()
                                            .is_some_and(gamepad::ActiveSession::active)
                                    },
                                )
                            })
                    });
                    Some(json!(["shared", id, sent]))
                }
                _ => None,
            };
            if let Some(value) = response {
                println!("{value}");
            }
        }
    }
}
