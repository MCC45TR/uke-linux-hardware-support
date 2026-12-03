// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::env;
use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use wayland_client::backend::WaylandError;
use wayland_client::protocol::{wl_callback, wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum};

use crate::login::WaylandSession;
use crate::media_signals::Signals;
use crate::service_event::LoginMonitor;

use super::{alsa, desired, reference, View};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(1);
const POLL_ERRORS: libc::c_short = libc::POLLERR | libc::POLLHUP | libc::POLLNVAL;

#[derive(Default)]
struct PanelState {
    pending: View,
    committed: View,
}

impl PanelState {
    fn commit(&mut self) { self.committed.clone_from(&self.pending); }
}

struct Output {
    object: wl_output::WlOutput,
    panel: PanelState,
}

struct DisplayState {
    outputs: BTreeMap<u32, Output>,
    zero: u32,
    initialized: bool,
    desired: Option<u32>,
    dirty: bool,
}

impl DisplayState {
    fn new(zero: u32) -> Self {
        Self { outputs: BTreeMap::new(), zero, initialized: false, desired: None, dirty: true }
    }

    fn refresh(&mut self) {
        let turn = desired(self.outputs.values().map(|output| &output.panel.committed), self.zero);
        if self.desired != turn {
            self.desired = turn;
            self.dirty = true;
        }
    }
}

impl Drop for DisplayState {
    fn drop(&mut self) {
        for output in self.outputs.values() { output.object.release(); }
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for DisplayState {
    fn event(
        state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event,
        _: &(), _: &Connection, queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version, .. }
                if interface == "wl_output" && version >= 4 && state.outputs.len() < 32 =>
            {
                state.outputs.entry(name).or_insert_with(|| Output {
                    object: registry.bind(name, 4, queue, name),
                    panel: PanelState::default(),
                });
            }
            wl_registry::Event::GlobalRemove { name, .. } => {
                if let Some(output) = state.outputs.remove(&name) {
                    output.object.release();
                    state.refresh();
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, u8> for DisplayState {
    fn event(
        state: &mut Self, _: &wl_callback::WlCallback, _: wl_callback::Event,
        stage: &u8, connection: &Connection, queue: &QueueHandle<Self>,
    ) {
        if *stage == 1 {
            // All output bind requests were queued while handling the first round trip.
            connection.display().sync(queue, 2);
        } else {
            state.initialized = true;
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for DisplayState {
    fn event(
        state: &mut Self, _: &wl_output::WlOutput, event: wl_output::Event,
        name: &u32, _: &Connection, _: &QueueHandle<Self>,
    ) {
        let Some(output) = state.outputs.get_mut(name) else { return; };
        match event {
            wl_output::Event::Geometry { transform, .. } => {
                output.panel.pending.transform = match transform {
                    WEnum::Value(value) => Some(value as u32),
                    WEnum::Unknown(_) => None,
                };
            }
            wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. }
                if flags.contains(wl_output::Mode::Current) =>
            {
                output.panel.pending.width = width;
                output.panel.pending.height = height;
            }
            wl_output::Event::Name { name, .. } if name.len() < 64 => output.panel.pending.name = name,
            wl_output::Event::Done => {
                output.panel.commit();
                state.refresh();
            }
            _ => {}
        }
    }
}

struct Ready {
    stopping: bool,
    login: bool,
    alsa: libc::c_short,
}

fn wayland_error(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn poll_events(
    connection: &Connection,
    queue: &mut EventQueue<DisplayState>,
    display: &mut DisplayState,
    login: (libc::c_int, u32),
    alsa: Option<libc::pollfd>,
    signals: &Signals,
    deadline: Option<Instant>,
) -> io::Result<Ready> {
    if queue.dispatch_pending(display).map_err(wayland_error)? != 0 {
        return Ok(Ready { stopping: false, login: false, alsa: 0 });
    }
    let Some(read) = connection.prepare_read() else {
        return Ok(Ready { stopping: false, login: false, alsa: 0 });
    };
    let outbound = match connection.flush() {
        Ok(()) => 0,
        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => libc::POLLOUT,
        Err(error) => return Err(wayland_error(error)),
    };
    let pollfd = |fd, events| libc::pollfd { fd, events, revents: 0 };
    let mut descriptors = [
        pollfd(read.connection_fd().as_raw_fd(), libc::POLLIN | outbound),
        pollfd(login.0, login.1 as libc::c_short),
        alsa.unwrap_or_else(|| pollfd(-1, 0)),
        pollfd(signals.fd.as_raw_fd(), libc::POLLIN),
    ];
    let timeout = deadline.map_or(-1, |when| {
        let remaining = when.saturating_duration_since(Instant::now());
        if remaining.is_zero() { 0 } else { (remaining.as_millis() + 1).min(i32::MAX as u128) as i32 }
    });
    let polled = unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as libc::nfds_t, timeout) };
    if polled < 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted { return Err(error); }
        return Ok(Ready { stopping: false, login: false, alsa: 0 });
    }
    if descriptors[3].revents & libc::POLLIN != 0 && signals.requested() {
        return Ok(Ready { stopping: true, login: false, alsa: 0 });
    }
    if descriptors[0].revents & POLL_ERRORS != 0 || descriptors[1].revents & POLL_ERRORS != 0
        || descriptors[3].revents & POLL_ERRORS != 0
    {
        return Err(io::Error::other("The Wayland or logind session ended"));
    }
    if descriptors[0].revents & libc::POLLIN != 0 {
        read.read().map_err(wayland_error)?;
    } else {
        drop(read);
    }
    queue.dispatch_pending(display).map_err(wayland_error)?;
    Ok(Ready { stopping: false, login: descriptors[1].revents != 0, alsa: descriptors[2].revents })
}

fn zero_from_file(path: &Path) -> io::Result<u32> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(4097).read_to_end(&mut bytes)?;
    if bytes.len() > 4096 { return Err(io::Error::from(io::ErrorKind::InvalidData)); }
    reference(&bytes).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn report_failure(code: i32, previous: &mut Option<i32>) {
    if *previous != Some(code) {
        eprintln!("uke-speaker-orientation: routing unavailable: {}", alsa::error(code));
        *previous = Some(code);
    }
}

fn route(
    card: &mut Option<alsa::Card>,
    session: &WaylandSession,
    turn: u32,
) -> Result<bool, i32> {
    if card.is_none() { *card = Some(alsa::Card::open()?); }
    // Admission is checked again after card enumeration, immediately before applying.
    if !session.active() {
        *card = None;
        return Ok(false);
    }
    let selected = card.as_mut().ok_or(-libc::ENODEV)?;
    selected.descriptor()?;
    selected.synchronize(turn)?;
    Ok(true)
}

fn serve(zero: u32, session: &WaylandSession, signals: &Signals) -> io::Result<()> {
    let monitor = LoginMonitor::open()?;
    let login = monitor.fd_and_events()?;
    let connection = Connection::connect_to_env().map_err(wayland_error)?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let _sync = connection.display().sync(&handle, 1);
    let mut display = DisplayState::new(zero);
    let startup = Instant::now() + STARTUP_TIMEOUT;
    while !display.initialized {
        if Instant::now() >= startup {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "Wayland output information timed out"));
        }
        let ready = poll_events(&connection, &mut queue, &mut display, login, None, signals, Some(startup))?;
        if ready.stopping { return Ok(()); }
        if ready.login { monitor.flush(); }
    }

    let mut card = None;
    let mut retry = Instant::now();
    let mut previous_error = None;
    loop {
        queue.dispatch_pending(&mut display).map_err(wayland_error)?;
        let active = session.active();
        if !active || display.desired.is_none() { card = None; }
        if let Some(turn) = display.desired.filter(|_| active && display.dirty && Instant::now() >= retry) {
            if signals.requested() { return Ok(()); }
            match route(&mut card, session, turn) {
                Ok(true) => { display.dirty = false; previous_error = None; }
                Ok(false) => {}
                Err(code) => {
                    report_failure(code, &mut previous_error);
                    card = None;
                    retry = Instant::now() + RETRY;
                }
            }
        }
        let alsa = match card.as_ref().map(alsa::Card::descriptor) {
            Some(Ok(descriptor)) => Some(descriptor),
            Some(Err(code)) => {
                report_failure(code, &mut previous_error);
                card = None;
                display.dirty = true;
                retry = Instant::now() + RETRY;
                None
            }
            None => None,
        };
        let deadline = (active && display.desired.is_some() && display.dirty).then_some(retry);
        let ready = poll_events(&connection, &mut queue, &mut display, login, alsa, signals, deadline)?;
        if ready.stopping { return Ok(()); }
        if ready.login {
            monitor.flush();
            display.dirty = true;
        }
        if ready.alsa != 0 {
            if ready.alsa & POLL_ERRORS != 0 {
                card = None;
            } else if let Some(card) = &card {
                card.drain();
            }
            display.dirty = true;
        }
    }
}

pub(super) fn run() -> u8 {
    if env::var_os("XDG_SESSION_TYPE").as_deref() != Some(std::ffi::OsStr::new("wayland"))
        || env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return 0;
    }
    let Ok(zero) = zero_from_file(Path::new("/etc/uke-speaker-orientation-zero")) else {
        eprintln!("uke-speaker-orientation: invalid or unreadable display reference");
        return 1;
    };
    let Some(session) = WaylandSession::resolve(env::var_os("XDG_SESSION_ID").as_deref()) else {
        eprintln!("uke-speaker-orientation: no identifiable local session");
        return 1;
    };
    let Ok(signals) = Signals::new() else {
        eprintln!("uke-speaker-orientation: cannot observe termination signals");
        return 1;
    };
    match serve(zero, &session, &signals) {
        Ok(()) => 0,
        Err(error) => { eprintln!("uke-speaker-orientation: {error}"); 1 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_output_changes_are_visible_only_after_done() {
        let mut panel = PanelState::default();
        panel.pending = View { name: "DSI-1".into(), width: 3200, height: 2136, transform: Some(1) };
        assert_eq!(desired([&panel.committed], 0), None);
        panel.commit();
        assert_eq!(desired([&panel.committed], 0), Some(1));
        panel.pending.transform = Some(3);
        assert_eq!(desired([&panel.committed], 0), Some(1));
        panel.commit();
        assert_eq!(desired([&panel.committed], 0), Some(3));
    }
}
