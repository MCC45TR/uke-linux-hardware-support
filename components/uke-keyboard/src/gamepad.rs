use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dbus::blocking::Connection;
use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
use dbus::channel::{BusType, Channel};
use dbus::message::MatchRule;
use rustix::fs::{Mode, OFlags, open};
use rustix::ioctl::{self, Getter, IntegerSetter, Opcode};
use udev::Enumerator;

const EVIOCGRAB: Opcode = ioctl::opcode::write::<i32>(b'E', 0x90);
const EVIOCGABS_X: Opcode = ioctl::opcode::read::<[i32; 6]>(b'E', 0x40);
const EVIOCGABS_Y: Opcode = ioctl::opcode::read::<[i32; 6]>(b'E', 0x41);
const EVIOCGABS_Z: Opcode = ioctl::opcode::read::<[i32; 6]>(b'E', 0x42);
const EVIOCGABS_RZ: Opcode = ioctl::opcode::read::<[i32; 6]>(b'E', 0x45);
const EVENT_SIZE: usize = 2 * size_of::<isize>() + 8;
const LOGIND: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";
const TIMEOUT: Duration = Duration::from_millis(400);

pub(crate) struct ActiveSession {
    bus: Connection,
    path: dbus::Path<'static>,
    suspended: bool,
    valid: bool,
}

impl ActiveSession {
    pub(crate) fn connect(seat: &str) -> Option<Self> {
        let mut channel = Channel::get_private(BusType::System).ok()?;
        channel.set_watch_enabled(true);
        let bus = Connection::from(channel);
        let manager_path = "/org/freedesktop/login1";
        let manager = bus.with_proxy(LOGIND, manager_path, TIMEOUT);
        // A systemd-managed Plasma session runs KWin outside its logind session scope.
        let (path,): (dbus::Path<'static>,) = manager
            .method_call(MANAGER, "GetSessionByPID", (std::process::id(),))
            .or_else(|error| {
                if let Ok(id) = std::env::var("XDG_SESSION_ID") {
                    manager.method_call(MANAGER, "GetSession", (id,))
                } else {
                    Err(error)
                }
            })
            .ok()?;
        let session = bus.with_proxy(LOGIND, path.clone(), TIMEOUT);
        let (session_seat, _): (String, dbus::Path<'static>) = session.get(SESSION, "Seat").ok()?;
        let (uid, _): (u32, dbus::Path<'static>) = session.get(SESSION, "User").ok()?;
        let session_type: String = session.get(SESSION, "Type").ok()?;
        if session_seat != seat
            || uid != rustix::process::getuid().as_raw()
            || session_type != "wayland"
            || !matches!(session.get(SESSION, "Remote"), Ok(false))
        {
            return None;
        }
        let properties =
            MatchRule::new_signal("org.freedesktop.DBus.Properties", "PropertiesChanged")
                .with_sender(LOGIND)
                .with_path(path.clone());
        let suspend = MatchRule::new_signal(MANAGER, "PrepareForSleep")
            .with_sender(LOGIND)
            .with_path(manager_path);
        for rule in [properties, suspend] {
            bus.add_match_no_cb(&rule.match_str()).ok()?;
        }
        bus.add_match_no_cb("type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.login1'").ok()?;
        Some(Self {
            bus,
            path,
            suspended: false,
            valid: true,
        })
    }

    pub(crate) fn active(&self) -> bool {
        self.valid
            && !self.suspended
            && matches!(
                self.bus
                    .with_proxy(LOGIND, self.path.clone(), TIMEOUT)
                    .get(SESSION, "Active"),
                Ok(true)
            )
    }

    pub(crate) fn receive(&mut self) {
        if self.bus.channel().read_write(Some(Duration::ZERO)).is_err() {
            self.valid = false;
            return;
        }
        while let Some(message) = self.bus.channel().pop_message() {
            if message.msg_type() != dbus::MessageType::Signal {
                continue;
            }
            if message
                .member()
                .is_some_and(|member| member == "PrepareForSleep")
                && let Ok(suspended) = message.read1::<bool>()
            {
                self.suspended = suspended;
            }
            if message
                .member()
                .is_some_and(|member| member == "NameOwnerChanged")
                && message.read1::<String>().is_ok_and(|name| name == LOGIND)
            {
                self.valid = false;
            }
        }
    }

    pub(crate) fn valid(&self) -> bool {
        self.valid
    }
}

impl AsFd for ActiveSession {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // The channel owns its watch descriptor for the lifetime of this borrow.
        unsafe { BorrowedFd::borrow_raw(self.bus.channel().watch().fd) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Button {
    Left,
    Right,
    Up,
    Down,
    Accept,
    Back,
    Backspace,
    Space,
    Symbols,
    Language,
    Shift,
    Enter,
    Extra,
    Dismiss,
}

impl Button {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
            Self::Accept => "accept",
            Self::Back => "back",
            Self::Backspace => "backspace",
            Self::Space => "space",
            Self::Symbols => "symbols",
            Self::Language => "language",
            Self::Shift => "shift",
            Self::Enter => "enter",
            Self::Extra => "extra",
            Self::Dismiss => "dismiss",
        }
    }
}

const BUTTONS: usize = Button::Dismiss as usize + 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GamepadEvent {
    Button { button: Button, pressed: bool },
    Reset,
}

fn candidate(seat: &str) -> Option<PathBuf> {
    let mut devices = Enumerator::new().ok()?;
    devices.match_subsystem("input").ok()?;
    devices.match_property("ID_INPUT_JOYSTICK", "1").ok()?;
    devices
        .scan_devices()
        .ok()?
        .filter(|device| {
            device.sysname().as_encoded_bytes().starts_with(b"event")
                && device.property_value("ID_INPUT_KEYBOARD") != Some(OsStr::new("1"))
                && device
                    .property_value("ID_SEAT")
                    .unwrap_or(OsStr::new("seat0"))
                    == seat
        })
        .filter_map(|device| device.devnode().map(Path::to_owned))
        .min()
}

#[derive(Default)]
pub(crate) struct Gamepads {
    path: Option<PathBuf>,
    session: Option<ActiveSession>,
    device: Option<Gamepad>,
}

impl Gamepads {
    pub(crate) fn scan(&mut self, seat: &str) -> bool {
        let path = candidate(seat);
        let changed = self.path != path;
        if changed {
            self.device = None;
            self.path = path;
        }
        if self.path.is_none() {
            self.session = None;
        }
        changed
    }

    pub(crate) fn available(&self) -> bool {
        self.path.is_some()
    }

    pub(crate) fn claimed(&self) -> bool {
        self.device.is_some()
    }

    pub(crate) fn device(&self) -> Option<&Gamepad> {
        self.device.as_ref()
    }

    pub(crate) fn session(&self) -> Option<&ActiveSession> {
        self.session.as_ref()
    }

    pub(crate) fn session_changed(&mut self) {
        if let Some(session) = &mut self.session {
            session.receive();
            if !session.valid() {
                self.session = None;
                self.device = None;
            }
        }
    }

    pub(crate) fn apply(&mut self, seat: &str, eligible: bool) {
        let Some(path) = self.path.as_ref().filter(|_| eligible) else {
            self.release();
            return;
        };
        if self.session.is_none() {
            self.session = ActiveSession::connect(seat);
        }
        if self.session.as_ref().is_some_and(ActiveSession::active) {
            if self.device.is_none() {
                self.device = Gamepad::open(path).ok();
            }
        } else {
            self.release();
        }
    }

    pub(crate) fn events(&mut self) -> io::Result<Vec<GamepadEvent>> {
        self.device
            .as_mut()
            .map_or_else(|| Ok(Vec::new()), Gamepad::read)
    }

    pub(crate) fn release(&mut self) {
        self.device = None;
    }
}

pub(crate) struct Gamepad {
    fd: File,
    state: Buttons,
}

impl Gamepad {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let fd = File::from(open(
            path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )?);
        // EVIOCGRAB takes a scalar. Closing this file releases its exclusive grab.
        unsafe { ioctl::ioctl(&fd, IntegerSetter::<EVIOCGRAB>::new_usize(1)) }?;
        let mut state = Buttons::default();
        state.stick = [axis::<EVIOCGABS_X>(&fd), axis::<EVIOCGABS_Y>(&fd)];
        state.triggers = [axis::<EVIOCGABS_Z>(&fd), axis::<EVIOCGABS_RZ>(&fd)];
        Ok(Self { fd, state })
    }

    pub(crate) fn read(&mut self) -> io::Result<Vec<GamepadEvent>> {
        let mut buffer = [0; EVENT_SIZE * 32];
        let len = match self.fd.read(&mut buffer) {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(Vec::new());
            }
            result => result?,
        };
        if len == 0 || len % EVENT_SIZE != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut events = Vec::new();
        for event in buffer[..len].chunks_exact(EVENT_SIZE) {
            let event = &event[EVENT_SIZE - 8..];
            let kind = u16::from_ne_bytes([event[0], event[1]]);
            let code = u16::from_ne_bytes([event[2], event[3]]);
            let value = i32::from_ne_bytes([event[4], event[5], event[6], event[7]]);
            self.state.update(kind, code, value, &mut events);
        }
        Ok(events)
    }
}

impl AsFd for Gamepad {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[derive(Clone, Copy)]
struct Axis {
    minimum: f64,
    span: f64,
}

impl Axis {
    fn level(self, value: i32) -> f64 {
        (f64::from(value) - self.minimum) / self.span
    }
}

fn axis<const OP: Opcode>(fd: &File) -> Option<Axis> {
    // EVIOCGABS fills input_absinfo, which contains six signed 32-bit fields.
    let data = unsafe { ioctl::ioctl(fd, Getter::<OP, [i32; 6]>::new()) }.ok()?;
    let minimum = f64::from(data[1]);
    let span = f64::from(data[2]) - minimum;
    (span > 0.0).then_some(Axis { minimum, span })
}

#[derive(Default)]
struct Buttons {
    held: [u8; BUTTONS],
    stick: [Option<Axis>; 2],
    triggers: [Option<Axis>; 2],
    dropped: bool,
}

impl Buttons {
    fn update(&mut self, kind: u16, code: u16, value: i32, output: &mut Vec<GamepadEvent>) {
        match (kind, code) {
            (0, 3) => {
                self.dropped = true;
                self.held.fill(0);
                output.push(GamepadEvent::Reset);
            }
            (0, 0) => self.dropped = false,
            _ if self.dropped => (),
            (1, _) if value == 0 || value == 1 => {
                if let Some(button) = key_button(code) {
                    self.button(button, 1, value == 1, output);
                }
            }
            (3, 16..=17) => self.direction((code - 16) as usize, value.signum(), 2, output),
            (3, 0..=1) => {
                if let Some(axis) = self.stick[code as usize] {
                    let level = axis.level(value);
                    let direction = i32::from(level >= 0.76) - i32::from(level <= 0.24);
                    self.direction(code as usize, direction, 4, output);
                }
            }
            (3, 2 | 5) => {
                let right = usize::from(code == 5);
                if let Some(axis) = self.triggers[right] {
                    self.button(
                        [Button::Shift, Button::Enter][right],
                        2,
                        axis.level(value) >= 0.65,
                        output,
                    );
                }
            }
            _ => (),
        }
    }

    fn direction(&mut self, axis: usize, value: i32, source: u8, output: &mut Vec<GamepadEvent>) {
        let [negative, positive] =
            [[Button::Left, Button::Right], [Button::Up, Button::Down]][axis];
        self.button(negative, source, value < 0, output);
        self.button(positive, source, value > 0, output);
    }

    fn button(
        &mut self,
        button: Button,
        source: u8,
        pressed: bool,
        output: &mut Vec<GamepadEvent>,
    ) {
        let held = &mut self.held[button as usize];
        let previously_pressed = *held != 0;
        if pressed {
            *held |= source;
        } else {
            *held &= !source;
        }
        let pressed = *held != 0;
        if previously_pressed != pressed {
            output.push(GamepadEvent::Button { button, pressed });
        }
    }
}

fn key_button(code: u16) -> Option<Button> {
    Some(match code {
        0x130 => Button::Accept,
        0x131 => Button::Back,
        0x133 => Button::Backspace,
        0x134 => Button::Space,
        0x136 => Button::Symbols,
        0x137 => Button::Language,
        0x138 => Button::Shift,
        0x139 => Button::Enter,
        0x13a => Button::Extra,
        0x13b => Button::Dismiss,
        0x220 => Button::Up,
        0x221 => Button::Down,
        0x222 => Button::Left,
        0x223 => Button::Right,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_hat_and_button_and_resets_on_input_overflow() {
        let mut controller = Buttons::default();
        let mut events = Vec::new();
        controller.update(1, 0x222, 1, &mut events);
        controller.update(3, 16, -1, &mut events);
        controller.update(1, 0x222, 0, &mut events);
        controller.update(3, 16, 0, &mut events);
        controller.update(0, 3, 0, &mut events);
        controller.update(1, 0x130, 1, &mut events);
        controller.update(0, 0, 0, &mut events);
        controller.update(1, 0x130, 1, &mut events);
        assert_eq!(
            events,
            [
                GamepadEvent::Button {
                    button: Button::Left,
                    pressed: true
                },
                GamepadEvent::Button {
                    button: Button::Left,
                    pressed: false
                },
                GamepadEvent::Reset,
                GamepadEvent::Button {
                    button: Button::Accept,
                    pressed: true
                },
            ],
        );
    }
}
