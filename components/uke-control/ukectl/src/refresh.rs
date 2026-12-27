// SPDX-License-Identifier: MIT

pub mod external;

use crate::{boot, media_signals::{self, Signals}, plasma, process, state};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::{fs::{FileTypeExt, MetadataExt, OpenOptionsExt}, net::UnixStream, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use wayland_client::{backend::WaylandError, delegate_noop, protocol::{wl_callback, wl_registry, wl_seat}, Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1 as idle_notification, ext_idle_notifier_v1 as idle_notifier};

const MAX_MESSAGE: usize = 65_536;
const POLL_ERROR: libc::c_short = libc::POLLERR | libc::POLLNVAL;
const MPV: &str = "/usr/bin/mpv";
const MAX_FOLLOWED: usize = 4;
const PLAYBACK_PROPERTIES: [&str; 6] = ["container-fps", "pause", "fullscreen", "display-names", "video-out-params", "focused"];
const REQUIRED_PROPERTIES: usize = PLAYBACK_PROPERTIES.len() - 1;
const USAGE: &str = "Usage: ukectl display content-refresh idle | restore\n       ukectl display content-refresh [--input-grace SECONDS] play FILE... | follow SOCKET [SOCKET...]";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Mode { id: String, width: u32, height: u32, hz: f64 }

fn choose<'a>(modes: &'a [Mode], normal: &Mode, video: Option<f64>, idle: bool) -> Option<&'a Mode> {
    if video.is_some_and(|fps| !fps.is_finite() || !(15.0..=144.0).contains(&fps)) { return None; }
    modes.iter().filter(|mode| mode.width == normal.width && mode.height == normal.height && mode.hz <= normal.hz + 0.01
        && [48.0, 50.0, 60.0, 90.0, 120.0, 144.0].iter().any(|&rate| (mode.hz - rate).abs() < 0.08)
        && match video {
            Some(fps) => {
                let multiple = (mode.hz / fps).round();
                multiple >= 1.0 && (mode.hz / multiple - fps).abs() <= 0.08
            }
            None => idle && (mode.hz - 60.0).abs() < 0.08,
        }).min_by(|a, b| a.hz.total_cmp(&b.hz))
}

struct Panel { connector: String, current: String, modes: Vec<Mode> }

fn token(value: &str) -> bool { !value.is_empty() && value.len() <= 32 && value.bytes().all(|byte| byte.is_ascii_digit()) }

fn screen(arguments: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = plasma::kscreen_command();
    command.args(arguments);
    unsafe { command.pre_exec(media_signals::unblock); }
    let (status, bytes) = process::capture(&mut command, Duration::from_secs(4), 1 << 20)
        .map_err(|_| "KScreen did not answer within its bounds")?;
    if !status.success() { return Err("KScreen rejected the requested operation".into()); }
    Ok(bytes)
}

impl Panel {
    fn observe() -> Result<Self, String> {
        let data = state::strict_json(&screen(&["-j"])?, 32).map_err(|_| "Invalid KScreen output")?;
        let outputs = data["outputs"].as_array().ok_or("No enabled Uke internal display")?;
        let mut found = outputs.iter().filter(|output| output["type"] == 7 && output["connected"] == true && output["enabled"] == true
            && output["name"].as_str().and_then(|name| name.strip_prefix("DSI-")).is_some_and(token));
        let output = found.next().ok_or("No enabled Uke internal display")?;
        if found.next().is_some() { return Err("More than one enabled Uke internal display".into()); }
        let connector = output["name"].as_str().ok_or("Missing internal display name")?.to_owned();
        let current = output["currentModeId"].as_str().filter(|id| token(id)).ok_or("Invalid current KScreen mode")?.to_owned();
        let modes = output["modes"].as_array().filter(|rows| rows.len() <= 4096).ok_or("Invalid KScreen mode inventory")?
            .iter().filter_map(|mode| {
                let id = mode["id"].as_str().filter(|id| token(id))?.to_owned();
                let width = u32::try_from(mode["size"]["width"].as_u64()?).ok()?;
                let height = u32::try_from(mode["size"]["height"].as_u64()?).ok()?;
                let hz = mode["refreshRate"].as_f64().filter(|hz| hz.is_finite() && *hz > 0.0)?;
                (width > 0 && height > 0).then_some(Mode { id, width, height, hz })
            }).collect();
        Ok(Self { connector, current, modes })
    }

    fn mode(&self, id: &str) -> Result<&Mode, String> {
        let mut modes = self.modes.iter().filter(|mode| mode.id == id);
        let mode = modes.next().ok_or("The previously observed KScreen mode is unavailable")?;
        if modes.next().is_some() { return Err("KScreen mode identity is ambiguous".into()); }
        Ok(mode)
    }

    fn set(&self, target: &Mode) -> Result<(), String> {
        screen(&[&format!("output.{}.mode.{}", self.connector, target.id)])?;
        let now = Self::observe()?;
        if now.connector != self.connector || now.current != target.id || now.mode(&now.current)? != target {
            return Err("KScreen did not confirm the requested mode".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct Record { connector: String, baseline: Mode, applied: Mode, prior: Mode }

struct Session { journal: PathBuf, record: Record }

fn clear(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Cannot release the previous refresh transaction".into()),
    }
}

fn recover(path: &Path) -> Result<(), String> {
    let attrs = match fs::symlink_metadata(path) {
        Ok(attrs) => attrs,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("Cannot inspect the previous refresh transaction".into()),
    };
    if !attrs.is_file() || attrs.uid() != unsafe { libc::geteuid() } || attrs.mode() & 0o022 != 0 || attrs.nlink() != 1 {
        return Err("Cannot trust the previous refresh transaction".into());
    }
    let bytes = state::read_bounded(path, 4096).map_err(|_| "Cannot read the previous refresh transaction")?;
    let previous: Record = serde_json::from_value(state::strict_json(&bytes, 16).map_err(|_| "Invalid previous refresh transaction")?)
        .map_err(|_| "Invalid previous refresh transaction")?;
    let panel = Panel::observe()?;
    if previous.connector != panel.connector { return Err("The previous refresh transaction belongs to another output".into()); }
    let observed = panel.mode(&panel.current)?;
    if observed == &previous.applied || observed == &previous.prior {
        let original = panel.mode(&previous.baseline.id)?;
        if original != &previous.baseline { return Err("The original timing changed while the refresh session was stopped".into()); }
        if original != observed { panel.set(original)?; }
    }
    clear(path)
}

impl Session {
    fn start(journal: PathBuf) -> Result<Self, String> {
        recover(&journal)?;
        let panel = Panel::observe()?;
        let baseline = panel.mode(&panel.current)?.clone();
        Ok(Self { journal, record: Record { connector: panel.connector, applied: baseline.clone(), prior: baseline.clone(), baseline } })
    }

    fn update(&mut self, fps: Option<f64>, idle: bool) -> Result<(), String> {
        let panel = Panel::observe()?;
        let seen = panel.mode(&panel.current)?;
        if panel.connector != self.record.connector || seen != &self.record.applied {
            clear(&self.journal)?;
            return Err("The display setting changed outside the refresh session".into());
        }
        if panel.mode(&self.record.baseline.id)? != &self.record.baseline { return Err("The original timing is no longer available".into()); }
        let target = choose(&panel.modes, &self.record.baseline, fps, idle).unwrap_or(&self.record.baseline);
        if target == &self.record.applied { return Ok(()); }
        let old = self.record.applied.clone();
        self.record.prior = old;
        self.record.applied = target.clone();
        let bytes = serde_json::to_vec(&self.record).map_err(|_| "Cannot encode the refresh transaction")?;
        state::atomic_write(&self.journal, &bytes)?;
        panel.set(target)?;
        if self.record.applied == self.record.baseline { clear(&self.journal)?; }
        Ok(())
    }
}

fn runtime() -> Result<(PathBuf, File), String> {
    let path = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_absolute()).ok_or("A private session runtime directory is required")?;
    let uid = unsafe { libc::geteuid() };
    let attributes = fs::symlink_metadata(&path).map_err(|_| "A private session runtime directory is required")?;
    if !attributes.is_dir() || attributes.uid() != uid || attributes.mode() & 0o077 != 0 {
        return Err("A private session runtime directory is required".into());
    }
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path.join("uke-content-refresh.rust.lock"))
        .map_err(|_| "Cannot acquire the content refresh session")?;
    let attributes = lock.metadata().map_err(|_| "Cannot inspect the content refresh session")?;
    if !attributes.is_file() || attributes.uid() != uid || attributes.nlink() != 1 || attributes.mode() & 0o7777 != 0o600
        || unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } < 0 {
        return Err("A content refresh session is already active".into());
    }
    let old = path.join("uke-content-refresh.lock");
    if let Ok(data) = state::read_bounded(&old, 4096) {
        let pid = std::str::from_utf8(&data).ok().and_then(|value| value.lines().next()).and_then(|value| value.parse::<i32>().ok())
            .filter(|&pid| pid > 0).ok_or("The previous refresh lock cannot be verified")?;
        if unsafe { libc::kill(pid, 0) } == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) {
            return Err("A previous content refresh session is still active".into());
        }
    } else if old.symlink_metadata().is_ok() {
        return Err("The previous refresh lock cannot be verified".into());
    }
    Ok((path, lock))
}

#[derive(Default)]
struct Idle {
    seat: Option<(u32, wl_seat::WlSeat)>,
    notifier: Option<(u32, idle_notifier::ExtIdleNotifierV1)>,
    ready: bool,
    ambiguous: bool,
    idle: bool,
    input_quiet: Option<bool>,
    input_resumed: bool,
    changed: bool,
}

#[derive(Clone, Copy)]
enum IdleKind { Session, Input }

impl Dispatch<wl_registry::WlRegistry, ()> for Idle {
    fn event(s: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        match event {
            wl_registry::Event::Global { name, interface, .. } if interface == "wl_seat" => {
                if s.seat.is_some() { s.ambiguous = true; }
                else { s.seat = Some((name, registry.bind(name, 1, q, ()))); }
            }
            wl_registry::Event::Global { name, interface, version } if interface == "ext_idle_notifier_v1" => {
                if s.notifier.is_some() { s.ambiguous = true; }
                else { s.notifier = Some((name, registry.bind(name, version.min(2), q, ()))); }
            }
            wl_registry::Event::GlobalRemove { name } if s.seat.as_ref().is_some_and(|(id, _)| *id == name)
                || s.notifier.as_ref().is_some_and(|(id, _)| *id == name) => s.ambiguous = true,
            _ => (),
        }
    }
}
impl Dispatch<wl_callback::WlCallback, ()> for Idle {
    fn event(s: &mut Self, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) { s.ready = true; }
}
impl Dispatch<idle_notification::ExtIdleNotificationV1, IdleKind> for Idle {
    fn event(s: &mut Self, _: &idle_notification::ExtIdleNotificationV1, event: idle_notification::Event, kind: &IdleKind, _: &Connection, _: &QueueHandle<Self>) {
        let quiet = match event {
            idle_notification::Event::Idled => true,
            idle_notification::Event::Resumed => false,
            _ => return,
        };
        s.notification(*kind, quiet);
    }
}

impl Idle {
    fn notification(&mut self, kind: IdleKind, quiet: bool) {
        match kind {
            IdleKind::Session => self.idle = quiet,
            IdleKind::Input => {
                self.input_quiet = Some(quiet);
                self.input_resumed = !quiet;
            }
        }
        self.changed = true;
    }

    fn refresh_request(&self, cadence: Cadence) -> (Option<f64>, bool) {
        if self.input_quiet == Some(false) { return (None, false); }
        match cadence {
            Cadence::Idle => (None, self.idle),
            Cadence::Video(fps) => (Some(fps), false),
            Cadence::Uncertain => (None, false),
        }
    }
}
delegate_noop!(Idle: ignore wl_seat::WlSeat);
delegate_noop!(Idle: ignore idle_notifier::ExtIdleNotifierV1);

struct OwnedPlayer { child: Child, pid: OwnedFd }

struct Player {
    owned: Option<OwnedPlayer>,
    socket: Option<UnixStream>,
    input: Vec<u8>,
    properties: [Value; PLAYBACK_PROPERTIES.len()],
    received: [bool; PLAYBACK_PROPERTIES.len()],
    timing: Option<Instant>,
}

fn verify_peer(socket: &UnixStream, executable: &Path, uid: u32) -> io::Result<libc::pid_t> {
    let mut credentials = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut length = std::mem::size_of_val(&credentials) as libc::socklen_t;
    // Linux fills the peer credentials for this connected socket.
    let result = unsafe { libc::getsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED,
        (&mut credentials as *mut libc::ucred).cast(), &mut length) };
    if result < 0 { return Err(io::Error::last_os_error()); }
    if length as usize != std::mem::size_of_val(&credentials) || credentials.pid <= 0 || credentials.uid != uid {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let expected = fs::metadata(executable)?;
    let actual = fs::metadata(format!("/proc/{}/exe", credentials.pid))?;
    if (expected.dev(), expected.ino()) != (actual.dev(), actual.ino()) {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(credentials.pid)
}

impl Player {
    fn open(files: &[OsString], connector: &str) -> Result<Self, String> {
        let (socket, child_socket) = UnixStream::pair().map_err(|_| "Cannot create the private mpv connection")?;
        let fd = child_socket.as_raw_fd();
        let mut command = Command::new(MPV);
        command.arg("--fullscreen").arg(format!("--fs-screen-name={connector}")).arg(format!("--input-ipc-client=fd://{fd}")).arg("--").args(files);
        unsafe { command.pre_exec(move || {
            media_signals::unblock()?;
            if libc::fcntl(fd, libc::F_SETFD, 0) < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
        }); }
        let mut child = command.spawn().map_err(|_| "Cannot start Fedora mpv")?;
        drop(child_socket);
        let pid = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id(), 0) };
        if pid < 0 {
            let _ = child.kill(); let _ = child.wait();
            return Err("Cannot observe the private mpv process".into());
        }
        let pid = unsafe { OwnedFd::from_raw_fd(pid as i32) };
        Self::observe(socket, Some(OwnedPlayer { child, pid }))
    }

    fn follow(path: &Path, runtime: &Path, executable: &Path) -> Result<(Self, libc::pid_t), String> {
        let refusal = "Use a private socket from Fedora mpv in the active session runtime directory";
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return Err(refusal.into()); };
        if !path.is_absolute() { return Err(refusal.into()); }
        let parent = fs::canonicalize(parent).map_err(|_| refusal)?;
        let runtime = fs::canonicalize(runtime).map_err(|_| refusal)?;
        if !parent.starts_with(runtime) { return Err(refusal.into()); }
        let path = parent.join(name);
        let uid = unsafe { libc::geteuid() };
        let attributes = fs::symlink_metadata(&path).map_err(|_| refusal)?;
        if !attributes.file_type().is_socket() || attributes.uid() != uid { return Err(refusal.into()); }
        let socket = UnixStream::connect(path).map_err(|_| "Cannot connect to the selected mpv socket")?;
        let pid = verify_peer(&socket, executable, uid).map_err(|_| refusal)?;
        Ok((Self::observe(socket, None)?, pid))
    }

    fn observe(mut socket: UnixStream, owned: Option<OwnedPlayer>) -> Result<Self, String> {
        socket.set_write_timeout(Some(Duration::from_secs(1))).map_err(|_| "Cannot bound the mpv observation request")?;
        for (id, prop) in PLAYBACK_PROPERTIES.into_iter().enumerate() {
            let command = json!({"command": ["observe_property", id + 1, prop]});
            writeln!(socket, "{command}").map_err(|_| "Cannot observe mpv playback timing")?;
        }
        socket.set_nonblocking(true).map_err(|_| "Cannot observe mpv playback timing")?;
        Ok(Self { owned, socket: Some(socket), input: Vec::new(), properties: std::array::from_fn(|_| Value::Null),
            received: [false; PLAYBACK_PROPERTIES.len()], timing: Some(Instant::now() + Duration::from_secs(5)) })
    }

    fn read(&mut self) -> Result<Option<bool>, String> {
        let mut data = [0; 8192];
        let Some(socket) = self.socket.as_mut() else { return Ok(None) };
        match socket.read(&mut data) {
            Ok(0) => return Ok(None),
            Ok(count) => self.input.extend_from_slice(&data[..count]),
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => return Ok(Some(false)),
            Err(_) => return Err("Cannot read mpv playback timing".into()),
        }
        let mut used = 0;
        let mut changed = false;
        for frame in self.input.split_inclusive(|&byte| byte == b'\n') {
            if frame.len() >= MAX_MESSAGE { return Err("mpv sent an oversized timing event".into()); }
            if frame.last() != Some(&b'\n') { break; }
            used += frame.len();
            let event = state::strict_json(frame, 16).map_err(|_| "mpv sent an invalid timing event")?;
            if event["event"] != "property-change" { continue; }
            if let Some(id) = event["id"].as_u64().filter(|id| (1..=PLAYBACK_PROPERTIES.len() as u64).contains(id)) {
                let index = id as usize - 1;
                if event["name"] == PLAYBACK_PROPERTIES[index] {
                    changed |= !self.received[index] || self.properties[index] != event["data"];
                    self.received[index] = true;
                    self.properties[index] = event["data"].clone();
                    // A video output may not support focus observation.
                    if self.received[..REQUIRED_PROPERTIES].iter().all(|received| *received) { self.timing = None; }
                }
            }
        }
        self.input.drain(..used);
        Ok(Some(changed))
    }

    fn candidate(&self, connector: &str) -> Option<(Option<f64>, bool)> {
        let [fps, pause, fullscreen, displays, output, focused] = &self.properties;
        if self.socket.is_some() && self.timing.is_none() && fullscreen == &json!(true)
            && displays.as_array().is_some_and(|list| list.len() == 1 && list[0] == connector)
            && output["w"].as_u64().is_some_and(|width| width > 0)
        {
            let cadence = if pause == &json!(false) { fps.as_f64() } else { None };
            Some((cadence, focused == &json!(true)))
        } else {
            None
        }
    }
}

fn followers(paths: &[OsString], runtime: &Path, executable: &Path) -> Result<Vec<Player>, String> {
    let mut players = Vec::with_capacity(paths.len());
    let mut peers = Vec::with_capacity(paths.len());
    for path in paths {
        let (player, pid) = Player::follow(Path::new(path), runtime, executable)?;
        if peers.contains(&pid) { return Err("Choose each mpv player only once".into()); }
        peers.push(pid);
        players.push(player);
    }
    Ok(players)
}

#[derive(Debug, PartialEq)]
enum Cadence {
    Idle,
    Uncertain,
    Video(f64),
}

fn cadence(players: &[Player], connector: &str) -> Cadence {
    if players.iter().any(|player| player.socket.is_some() && player.timing.is_some()) {
        return Cadence::Uncertain;
    }
    let mut eligible = players.iter().filter_map(|player| player.candidate(connector)).peekable();
    let Some(first) = eligible.next() else { return Cadence::Idle; };
    if eligible.peek().is_none() { return first.0.map_or(Cadence::Idle, Cadence::Video); }
    let mut candidates = std::iter::once(first).chain(eligible);
    let mut focused = candidates.clone().filter(|(_, focused)| *focused);
    if let (Some((fps, _)), None) = (focused.next(), focused.next()) {
        return fps.map_or(Cadence::Idle, Cadence::Video);
    }
    if candidates.any(|(fps, _)| fps.is_some()) { Cadence::Uncertain } else { Cadence::Idle }
}

impl Drop for OwnedPlayer {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(None)) { return; }
        let _ = unsafe { libc::syscall(libc::SYS_pidfd_send_signal, self.pid.as_raw_fd(), libc::SIGTERM, std::ptr::null::<libc::siginfo_t>(), 0) };
        let mut watch = libc::pollfd { fd: self.pid.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut watch, 1, 800) } <= 0 { let _ = self.child.kill(); }
        let _ = self.child.wait();
    }
}

fn next_events(connection: &Connection, queue: &mut EventQueue<Idle>, idle: &mut Idle, players: &mut [Player],
    signals: &Signals, until: Option<Instant>) -> Result<(bool, bool, bool), String> {
    let refusal = "Wayland idleness connection failed";
    queue.dispatch_pending(idle).map_err(|_| refusal)?;
    let Some(read) = connection.prepare_read() else { return Ok((false, false, false)); };
    let outbound = match connection.flush() {
        Ok(()) => 0,
        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => libc::POLLOUT,
        _ => return Err(refusal.into()),
    };
    let item = |fd, events| libc::pollfd { fd, events, revents: 0 };
    let mut descriptors = [item(-1, libc::POLLIN); 3 + MAX_FOLLOWED];
    descriptors[0] = item(read.connection_fd().as_raw_fd(), libc::POLLIN | outbound);
    descriptors[1].fd = signals.fd.as_raw_fd();
    let child_index = 2 + players.len();
    for (entry, player) in descriptors[2..child_index].iter_mut().zip(players.iter()) {
        entry.fd = player.socket.as_ref().map_or(-1, AsRawFd::as_raw_fd);
    }
    if let Some(owned) = players.first().and_then(|player| player.owned.as_ref()) {
        descriptors[child_index].fd = owned.pid.as_raw_fd();
    }
    let wait = if idle.changed { 0 } else { until.map_or(-1, |until| until.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32) };
    let ready = unsafe { libc::poll(descriptors.as_mut_ptr(), (child_index + 1) as libc::nfds_t, wait) };
    if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted || descriptors[0].revents & (POLL_ERROR | libc::POLLHUP) != 0 {
        return Err(refusal.into());
    }
    if descriptors[0].revents & libc::POLLIN != 0 { read.read().map_err(|_| refusal)?; }
    else { drop(read); }
    queue.dispatch_pending(idle).map_err(|_| refusal)?;
    let stopped = descriptors[1].revents & libc::POLLIN != 0 && signals.requested();
    let ended = descriptors[child_index].revents & (libc::POLLIN | libc::POLLHUP) != 0;
    let mut changed = false;
    for (entry, player) in descriptors[2..child_index].iter().zip(players.iter_mut()) {
        let event = entry.revents;
        if event & POLL_ERROR != 0 { return Err("Private mpv connection failed".into()); }
        if event & (libc::POLLIN | libc::POLLHUP) != 0 {
            match player.read()? {
                Some(updated) => changed |= updated,
                None => {
                    player.properties.fill(Value::Null);
                    player.socket = None;
                    changed = true;
                }
            }
        }
    }
    Ok((stopped, ended, changed))
}

enum Playback<'a> { Idle, Play(&'a [OsString]), Follow(&'a [OsString]) }

fn invocation(args: &[OsString]) -> Result<(Option<Playback<'_>>, Option<u32>), (String, u8)> {
    let usage = || (USAGE.into(), 64);
    let (args, grace) = match args {
        [option, seconds, rest @ ..] if option == "--input-grace" => {
            let seconds = seconds.to_str().filter(|value| token(value))
                .and_then(|value| value.parse::<u32>().ok()).filter(|seconds| (1..=120).contains(seconds))
                .ok_or_else(usage)?;
            (rest, Some(seconds * 1000))
        }
        _ => (args, None),
    };
    let playback = match args {
        [mode] if mode == "restore" && grace.is_none() => None,
        [mode] if mode == "idle" && grace.is_none() => Some(Playback::Idle),
        [mode, paths @ ..] if mode == "follow" && (1..=MAX_FOLLOWED).contains(&paths.len()) => Some(Playback::Follow(paths)),
        [mode, files @ ..] if mode == "play" && !files.is_empty() => Some(Playback::Play(files)),
        _ => return Err(usage()),
    };
    Ok((playback, grace))
}

fn session(signals: &Signals, state: &mut Session, runtime: &Path, playback: Playback<'_>, grace: Option<u32>) -> Result<u8, String> {
    let connection = Connection::connect_to_env().map_err(|_| "Wayland display unavailable")?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let _sync = connection.display().sync(&handle, ());
    let mut idle = Idle::default();
    let init = Instant::now() + Duration::from_secs(5);
    while !idle.ready && Instant::now() < init {
        if next_events(&connection, &mut queue, &mut idle, &mut [], signals, Some(init))?.0 { return Ok(0); }
    }
    let notifier = idle.notifier.as_ref().filter(|_| idle.ready && !idle.ambiguous).ok_or("The Wayland idle notification interface is unavailable")?;
    let seat = idle.seat.as_ref().ok_or("The active Wayland seat is unavailable")?;
    let _tracker = notifier.1.get_idle_notification(15_000, &seat.1, &handle, IdleKind::Session);
    let _input_tracker = if let Some(milliseconds) = grace {
        if notifier.1.version() < 2 {
            return Err("Input grace requires the Wayland idle notification interface version 2".into());
        }
        idle.input_quiet = Some(false);
        Some(notifier.1.get_input_idle_notification(milliseconds, &seat.1, &handle, IdleKind::Input))
    } else { None };
    let mut players = match playback {
        Playback::Idle => Vec::new(),
        Playback::Play(files) => vec![Player::open(files, &state.record.connector)?],
        Playback::Follow(paths) => followers(paths, runtime, Path::new(MPV))?,
    };
    let mut refresh = None;
    loop {
        let deadline = players.iter().filter(|player| player.socket.is_some()).filter_map(|player| player.timing)
            .chain(refresh).min();
        let (stopped, ended, changed) = next_events(&connection, &mut queue, &mut idle, &mut players, signals, deadline)?;
        if stopped { return Ok(0); }
        if ended {
            let owned = players.first_mut().and_then(|player| player.owned.as_mut()).expect("mpv process event requires an owned player");
            let code = owned.child.wait().map_err(|_| "Cannot wait for mpv")?;
            return Ok(code.code().and_then(|value| u8::try_from(value).ok()).unwrap_or(1));
        }
        if !players.is_empty() && players.iter().all(|player| player.owned.is_none() && player.socket.is_none()) {
            return if players.iter().any(|player| player.timing.is_none()) { Ok(0) }
                else { Err("mpv disconnected before supplying playback timing".into()) };
        }
        if idle.ambiguous { return Err("The active Wayland seat or idle interface changed".into()); }
        let now = Instant::now();
        if players.iter().any(|player| player.socket.is_some() && player.timing.is_some_and(|end| now >= end)) {
            return Err("mpv did not supply playback timing".into());
        }
        if changed { refresh = Some(now + Duration::from_millis(600)); }
        let idle_changed = std::mem::take(&mut idle.changed);
        if idle.input_resumed || refresh.map_or(idle_changed, |when| now >= when) {
            let (fps, allow_idle) = idle.refresh_request(cadence(&players, &state.record.connector));
            state.update(fps, allow_idle)?;
            idle.input_resumed = false;
            refresh = None;
        }
    }
}

// Plasma Login has its own Wayland seat and no desktop PowerDevil process.
// Let KWin apply idle inhibitors and handle wake input for every output.
const LOGIN_IDLE_MS: u32 = 180_000;

fn blank_login(idle: &Idle, sent: &mut bool) -> bool {
    let blank = idle.idle && !idle.ambiguous && !*sent;
    *sent = idle.idle;
    blank
}

fn login_display() -> Result<u8, String> {
    let uid = unsafe { libc::getuid() };
    let login = unsafe { libc::getpwnam(c"plasmalogin".as_ptr()).as_ref() }.map(|user| user.pw_uid);
    if uid == 0 || login != Some(uid) || boot::require_board().is_err() {
        return Err("Display idle mode requires the Uke Plasma Login session".into());
    }
    let connection = Connection::connect_to_env().map_err(|_| "Missing Plasma Login Wayland display")?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let mut idle = Idle::default();
    queue.roundtrip(&mut idle).map_err(|e| e.to_string())?;
    let seat = idle.seat.as_ref().ok_or("Missing login seat")?;
    let notifier = idle.notifier.as_ref().filter(|_| !idle.ambiguous).ok_or("Missing unique idle notifier")?;
    let _watch = notifier.1.get_idle_notification(LOGIN_IDLE_MS, &seat.1, &handle, IdleKind::Session);
    let mut sent = false;
    loop {
        queue.blocking_dispatch(&mut idle).map_err(|e| e.to_string())?;
        if idle.idle && !sent {
            // Consume a resume already queued behind the idle event.
            queue.roundtrip(&mut idle).map_err(|e| e.to_string())?;
        }
        if idle.ambiguous { return Err("Plasma Login seat changed".into()); }
        if blank_login(&idle, &mut sent) {
            let status = Command::new("/usr/bin/kscreen-doctor")
                .env("QT_QPA_PLATFORM", "wayland").args(["--dpms", "off"])
                .status().map_err(|e| e.to_string())?;
            if !status.success() { return Err("KScreen refused to blank the login display".into()); }
        }
    }
}

#[test]
fn login_display_blanks_once_per_idle_period() {
    let mut idle = Idle::default();
    let mut sent = false;
    assert!(!blank_login(&idle, &mut sent));
    for _ in 0..3 {
        idle.notification(IdleKind::Session, true);
        assert!(blank_login(&idle, &mut sent));
        assert!(!blank_login(&idle, &mut sent));
        idle.notification(IdleKind::Session, false);
        assert!(!blank_login(&idle, &mut sent));
    }
    idle.notification(IdleKind::Session, true);
    idle.notification(IdleKind::Session, false);
    assert!(!blank_login(&idle, &mut sent));
    idle.notification(IdleKind::Session, true);
    idle.ambiguous = true;
    assert!(!blank_login(&idle, &mut sent));
}

pub fn command(args: &[OsString]) -> Result<u8, (String, u8)> {
    if matches!(args, [mode] if mode == "--login-idle") {
        return login_display().map_err(|error| (error, 1));
    }
    let (playback, grace) = invocation(args)?;
    let result = || -> Result<u8, String> {
        if unsafe { libc::getuid() } == 0 || boot::require_board().is_err() || env::var_os("WAYLAND_DISPLAY").is_none_or(|value| value.is_empty()) {
            return Err("Run content refresh as the active POCO Pad X1 Wayland user".into());
        }
        let signals = Signals::new()?;
        let (directory, _lock) = runtime()?;
        let journal = directory.join("uke-content-refresh.json");
        let Some(playback) = playback else { recover(&journal)?; return Ok(0); };
        let mut current = Session::start(journal)?;
        let outcome = session(&signals, &mut current, &directory, playback, grace);
        recover(&current.journal)?;
        outcome
    };
    result().map_err(|error| (error, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_grace_is_opt_in_and_bounded_for_play_and_follow() {
        let follow = ["--input-grace", "3", "follow", "/run/user/test/a.sock"].map(OsString::from);
        assert!(matches!(invocation(&follow), Ok((Some(Playback::Follow(_)), Some(3000)))));
        let play = ["--input-grace", "120", "play", "movie.mkv"].map(OsString::from);
        assert!(matches!(invocation(&play), Ok((Some(Playback::Play(_)), Some(120_000)))));
        let ordinary = ["play", "movie.mkv"].map(OsString::from);
        assert!(matches!(invocation(&ordinary), Ok((Some(Playback::Play(_)), None))));
        for invalid in [
            &["--input-grace", "0", "play", "movie.mkv"][..],
            &["--input-grace", "121", "follow", "socket"],
            &["--input-grace", "+3", "follow", "socket"],
            &["--input-grace", "3", "restore"],
            &["--input-grace", "3", "idle"],
        ] {
            let args: Vec<_> = invalid.iter().map(OsString::from).collect();
            assert!(matches!(invocation(&args), Err((_, 64))));
        }
    }

    #[test]
    fn input_resume_restores_baseline_even_if_the_session_still_reports_idle() {
        let mut idle = Idle::default();
        assert_eq!(idle.refresh_request(Cadence::Video(24.0)), (Some(24.0), false));
        idle.input_quiet = Some(false);
        idle.notification(IdleKind::Session, true);
        assert_eq!(idle.refresh_request(Cadence::Video(24.0)), (None, false));
        assert_eq!(idle.refresh_request(Cadence::Idle), (None, false));
        idle.notification(IdleKind::Input, true);
        assert_eq!(idle.refresh_request(Cadence::Video(24.0)), (Some(24.0), false));
        idle.notification(IdleKind::Input, false);
        assert_eq!(idle.refresh_request(Cadence::Idle), (None, false));
        assert_eq!(idle.refresh_request(Cadence::Video(24.0)), (None, false));
    }

    #[test]
    fn playback_observer_requires_only_matching_property_events_and_never_controls_the_peer() {
        use std::io::{BufRead, BufReader};

        let (client, peer) = UnixStream::pair().expect("private test socket pair");
        let uid = unsafe { libc::geteuid() };
        assert!(verify_peer(&client, &env::current_exe().unwrap(), uid).is_ok());
        assert!(verify_peer(&client, &env::current_exe().unwrap(), uid ^ 1).is_err());
        assert!(verify_peer(&client, Path::new("/usr/bin/true"), uid).is_err());
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let mut peer = BufReader::new(peer);
        let mut player = Player::observe(client, None).unwrap();
        for (index, name) in PLAYBACK_PROPERTIES.into_iter().enumerate() {
            let mut request = String::new();
            peer.read_line(&mut request).unwrap();
            let request: Value = serde_json::from_str(&request).unwrap();
            assert_eq!(request, json!({"command": ["observe_property", index + 1, name]}));
        }
        let values = [json!(23.976), json!(false), json!(true), json!(["DSI-1"]), json!({"w": 1920})];
        let event = |id, name: &str, data: &Value| json!({"event": "property-change", "id": id, "name": name, "data": data});
        for (index, value) in values.iter().enumerate().take(values.len() - 1) {
            writeln!(peer.get_mut(), "{}", event(index + 1, PLAYBACK_PROPERTIES[index], value)).unwrap();
        }
        assert_eq!(player.read().unwrap(), Some(true));
        assert_eq!(player.candidate("DSI-1"), None);
        writeln!(peer.get_mut(), "{}", event(5, "video-params", &values[4])).unwrap();
        assert_eq!(player.read().unwrap(), Some(false));
        assert!(player.timing.is_some());
        writeln!(peer.get_mut(), "{}", event(5, PLAYBACK_PROPERTIES[4], &values[4])).unwrap();
        assert_eq!(player.read().unwrap(), Some(true));
        assert_eq!(player.candidate("DSI-1"), Some((Some(23.976), false)));
        assert_eq!(player.candidate("DP-1"), None);
        writeln!(peer.get_mut(), "{}", event(6, "focused", &json!(true))).unwrap();
        assert_eq!(player.read().unwrap(), Some(true));
        assert_eq!(player.candidate("DSI-1"), Some((Some(23.976), true)));
        writeln!(peer.get_mut(), "{}", event(2, "pause", &json!(true))).unwrap();
        assert_eq!(player.read().unwrap(), Some(true));
        assert_eq!(player.candidate("DSI-1"), Some((None, true)));
        drop(peer);
        assert_eq!(player.read().unwrap(), None);
    }

    #[test]
    fn selects_the_unique_focused_fullscreen_player_without_overriding_active_ambiguity() {
        let source = |fps, name, focus| {
            let (client, peer) = UnixStream::pair().unwrap();
            let mut player = Player::observe(client, None).unwrap();
            player.properties = [json!(fps), json!(false), json!(true), json!([name]), json!({"w":1920}), focus];
            player.timing = None;
            (player, peer)
        };
        let (first, _peer_a) = source(23.976, "DSI-1", json!(true));
        let (other, _peer_b) = source(25.0, "DSI-1", json!(false));
        let (foreign, _peer_c) = source(30.0, "DP-1", json!(true));
        let mut players = [first, other, foreign];
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Video(23.976));
        players[0].properties[1] = json!(true);
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Idle);
        players[0].properties[1] = json!(false);
        players[1].properties[5] = json!(true);
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Uncertain);
        players[0].properties[5] = json!(false);
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Video(25.0));
        players[1].properties[5] = Value::Null;
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Uncertain);
        players[0].properties[1] = json!(true);
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Uncertain);
        players[0].timing = Some(Instant::now());
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Uncertain);
        players[0].socket = None;
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Video(25.0));
        players[1].socket = None;
        assert_eq!(cadence(&players, "DSI-1"), Cadence::Idle);
    }

    #[test]
    fn preserves_content_multiples_and_restores_the_observed_baseline() {
        let modes = [48.0, 50.0, 60.0, 90.0, 120.0, 144.0].into_iter().map(|hz| Mode {
            id: hz.to_string(), width: 3200, height: 2136, hz,
        }).collect::<Vec<_>>();
        let normal = &modes[5];
        for (fps, hz) in [(23.976, 48.0), (25.0, 50.0), (30.0, 60.0), (40.0, 120.0), (72.0, 144.0)] {
            assert_eq!(choose(&modes, normal, Some(fps), false).unwrap().hz, hz);
        }
        assert_eq!(choose(&modes, normal, None, true).unwrap().hz, 60.0);
        assert!(choose(&modes, normal, None, false).is_none());
        assert!(choose(&modes, normal, Some(f64::NAN), true).is_none());
    }
}
