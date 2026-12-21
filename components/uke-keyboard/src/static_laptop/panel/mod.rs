// SPDX-License-Identifier: MIT
//! Private wl_display for the lease. Never use the input method's inherited socket.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use wayland_client::protocol::{wl_output as out, wl_registry as reg};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

mod brightness;
pub(crate) mod kms;
pub(crate) mod renderer_check;
mod touch;
mod protocol {
    use wayland_client;
    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocols/drm-lease-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/drm-lease-v1.xml");
}
use protocol::{
    wp_drm_lease_connector_v1 as conn, wp_drm_lease_device_v1 as dev,
    wp_drm_lease_request_v1 as req, wp_drm_lease_v1 as lease,
};
type Device = dev::WpDrmLeaseDeviceV1;
type Connector = conn::WpDrmLeaseConnectorV1;
type Lease = lease::WpDrmLeaseV1;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// KWin owns DP-1 during a lease. Follow its power state at the existing
// watchdog tick. Never assume a missing cable means the user wants sleep.
fn external_connector() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/drm").ok()?.flatten()
        .find(|entry| entry.file_name().as_encoded_bytes().ends_with(b"-DP-1"))
        .map(|entry| entry.path())
}

fn sleeping(status: &str, power: &str) -> bool {
    status.trim() == "connected" && matches!(power.trim(), "Off" | "Suspend" | "Standby")
}

#[test]
fn power_off_requires_connected_sleeping_output() {
    for state in ["Off\n", "Suspend", "Standby"] {
        assert!(sleeping("connected\n", state));
        assert!(!sleeping("disconnected", state));
        assert!(!sleeping("", state));
    }
    assert!(!sleeping("connected", "On"));
    assert!(!sleeping("connected", ""));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelPreference {
    Off,
    Manual,
    Auto,
}

fn read_preference(contents: io::Result<Vec<u8>>) -> PanelPreference {
    match contents {
        Ok(bytes) if bytes == b"auto" => PanelPreference::Auto,
        Err(error) if error.kind() == io::ErrorKind::NotFound => PanelPreference::Manual,
        _ => PanelPreference::Off,
    }
}

pub(crate) fn preference() -> PanelPreference {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if !std::path::Path::new("/sys/class/misc/uke-keyboard-panel/role").exists()
        || !std::path::Path::new("/run/uke-keyboard-panel.sock").exists()
    {
        return PanelPreference::Off;
    }
    config.map_or(PanelPreference::Off, |dir| {
        read_preference(std::fs::read(dir.join("uke-keyboard-panel")))
    })
}

#[test]
fn absent_preference_allows_manual_entry_only() {
    assert_eq!(read_preference(Err(io::ErrorKind::NotFound.into())), PanelPreference::Manual);
    assert_eq!(read_preference(Ok(b"auto".to_vec())), PanelPreference::Auto);
    assert_eq!(read_preference(Ok(b"off".to_vec())), PanelPreference::Off);
    assert_eq!(read_preference(Err(io::ErrorKind::PermissionDenied.into())), PanelPreference::Off);
}

#[derive(Default)]
struct State {
    outputs: HashMap<u32, String>,
    devices: Vec<Device>,
    parents: HashMap<wayland_client::backend::ObjectId, Device>,
    target: Option<Connector>,
    requested: Option<Lease>,
    fd: Option<OwnedFd>,
    finished: bool,
}

impl Dispatch<reg::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        r: &reg::WlRegistry,
        e: reg::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            reg::Event::Global {
                name,
                interface,
                version,
            } if interface == Device::interface().name && version >= 1 => {
                s.devices.push(r.bind(name, 1, q, ()))
            }
            reg::Event::Global {
                name,
                interface,
                version,
            } if interface == "wl_output" && version >= 4 => {
                r.bind::<out::WlOutput, _, _>(name, 4, q, name);
            }
            reg::Event::GlobalRemove { name } => {
                s.outputs.remove(&name);
            }
            _ => (),
        }
    }
}
impl Dispatch<out::WlOutput, u32> for State {
    fn event(
        s: &mut Self,
        _: &out::WlOutput,
        e: out::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let out::Event::Name { name } = e {
            s.outputs.insert(*id, name);
        }
    }
}
impl Dispatch<Device, ()> for State {
    fn event(
        s: &mut Self,
        d: &Device,
        e: dev::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let dev::Event::Connector { id } = e {
            s.parents.insert(id.id(), d.clone());
        }
    }
    wayland_client::event_created_child!(State,Device,[dev::EVT_CONNECTOR_OPCODE => (Connector,())]);
}
impl Dispatch<Connector, ()> for State {
    fn event(
        s: &mut Self,
        c: &Connector,
        e: conn::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            conn::Event::Name { name } if name == "DSI-1" => s.target = Some(c.clone()),
            conn::Event::Done if s.target.as_ref() == Some(c) && s.requested.is_none() => {
                if let Some(d) = s.parents.get(&c.id()) {
                    let request = d.create_lease_request(q, ());
                    request.request_connector(c);
                    s.requested = Some(request.submit(q, ()));
                }
            }
            conn::Event::Withdrawn => {
                s.parents.remove(&c.id());
                c.destroy();
            }
            _ => (),
        }
    }
}
wayland_client::delegate_noop!(State: ignore req::WpDrmLeaseRequestV1);
impl Dispatch<Lease, ()> for State {
    fn event(
        s: &mut Self,
        _: &Lease,
        e: lease::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            lease::Event::LeaseFd { leased_fd } => s.fd = Some(leased_fd),
            lease::Event::Finished => s.finished = true,
        }
    }
}

// A tap on a blank panel must never type. Keep consuming the whole
// contact sequence if DPMS returns before the last finger is lifted.
#[derive(Default)]
struct WakeGate {
    sleeping: bool,
    held: bool,
    suppress: bool,
}

impl WakeGate {
    fn power(&mut self, sleeping: bool) {
        self.sleeping = sleeping;
        self.suppress |= sleeping && self.held;
    }

    fn route(&mut self, frame: &[u8]) -> (bool, bool) {
        let mut down = false;
        self.held = false;
        for contact in frame.chunks_exact(9) {
            self.held |= contact[8] != 3;
            down |= contact[8] == 1;
        }
        let deliver = !self.sleeping && !self.suppress;
        self.suppress = !deliver && self.held;
        (down, deliver)
    }
}

#[test]
fn sleeping_touch_is_wake_only_through_last_release() {
    let frame = |phase| [0, 0, 0, 0, 0, 0, 0, 0, phase];
    let mut gate = WakeGate::default();
    gate.power(true);
    assert_eq!(gate.route(&frame(1)), (true, false));
    gate.power(false);
    assert_eq!(gate.route(&frame(2)), (false, false));
    assert_eq!(gate.route(&[frame(3), frame(1)].concat()), (true, false));
    assert_eq!(gate.route(&frame(3)), (false, false));
    assert_eq!(gate.route(&frame(1)), (true, true));
    gate.power(true);
    gate.power(false);
    assert_eq!(gate.route(&frame(3)), (false, false));
    assert_eq!(gate.route(&frame(1)), (true, true));
}

pub(crate) enum Event {
    Sleeping(bool),
    Activity,
    Brightness(i32),
    Start(OwnedFd),
    Contacts(Vec<u8>),
    Check,
    Stopped,
}

pub(crate) fn start(
    mut publish: impl FnMut(Event) -> bool + Send + 'static,
) -> io::Result<UnixStream> {
    let (ui, worker) = UnixStream::pair()?;
    std::thread::Builder::new()
        .name("uke-panel".into())
        .spawn(move || {
            if let Err(e) = run(worker, &mut publish) {
                eprintln!("Uke dedicated display: {e}");
            }
            publish(Event::Stopped);
        })?;
    Ok(ui)
}

fn run(mut ui: UnixStream, publish: &mut impl FnMut(Event) -> bool) -> Result<()> {
    let name = std::env::var_os("WAYLAND_DISPLAY").ok_or("missing session display")?;
    let socket = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("no runtime directory")?)
        .join(name);
    let display = Connection::from_socket(UnixStream::connect(socket)?)?;
    let mut queue = display.new_event_queue::<State>();
    let mut state = State::default();
    let _registry = display.display().get_registry(&queue.handle(), ());
    queue.roundtrip(&mut state)?;
    queue.roundtrip(&mut state)?;
    let present = |s: &State, n: &str| s.outputs.values().any(|v| v == n);
    if state.devices.is_empty()
        || !present(&state, "DP-1")
        || !present(&state, "DSI-1")
        || state.target.is_some()
    {
        return Err("no eligible desktop pair or lease device".into());
    }
    let original = brightness::Snapshot::capture();
    let broker = net::socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    net::connect(
        &broker,
        &SocketAddrUnix::new("/run/uke-keyboard-panel.sock")?,
    )?;
    if !net::sockopt::socket_peercred(&broker)?.uid.is_root() {
        return Err("invalid panel broker".into());
    }
    let mut broker = std::fs::File::from(broker);
    let mut touch = touch::Reader::default();
    let mut brightness: Option<brightness::Control> = None;
    let mut withdrawn = false;
    let mut offered = false;
    let mut visible = false;
    let mut gate = WakeGate::default();
    let mut notify_after = Instant::now();
    // The UI can disappear before this worker wakes up. Keep the lease alive
    // until KWin observes the disconnected panel and revokes it itself.
    let mut retained = None;
    let output = external_connector();
    let asleep = || output.as_ref().is_some_and(|path| {
        let read = |name| std::fs::read_to_string(path.join(name)).unwrap_or_default();
        let power = read("dpms");
        power.trim() != "On" && sleeping(&read("status"), &power)
    });
    let mut heartbeat = Instant::now();
    let mut packet = [0; 2048];
    'session: loop {
        queue.dispatch_pending(&mut state)?;
        if !present(&state, "DP-1") || state.finished || (offered && present(&state, "DSI-1")) {
            break;
        }
        if withdrawn && !present(&state, "DSI-1") {
            broker.write_all(b"L")?;
            withdrawn = false;
        }
        if let Some(fd) = state.fd.take() {
            retained = Some(fd.try_clone()?);
            if asleep() {
                break;
            }
            if !publish(Event::Start(fd)) {
                break;
            }
        }
        if visible && Instant::now() >= heartbeat {
            let blank = asleep();
            if blank != gate.sleeping {
                gate.power(blank);
                if !publish(Event::Sleeping(blank)) {
                    break;
                }
                if brightness.is_none() {
                    brightness = original.and_then(brightness::Control::start);
                }
                if let Some(control) = brightness.as_mut() {
                    control.socket.write_all(&[if blank { brightness::BLANK } else { brightness::RESTORE }])?;
                }
            }
            if preference() == PanelPreference::Off {
                break;
            }
            if !publish(Event::Check) {
                break;
            }
            heartbeat = Instant::now() + Duration::from_secs(1);
        }
        display.flush()?;
        let Some(read) = queue.prepare_read() else {
            continue;
        };
        let mut fds = [
            ui.as_raw_fd(),
            display.as_fd().as_raw_fd(),
            broker.as_raw_fd(),
            brightness.as_ref().map_or(-1, |c| c.socket.as_raw_fd()),
        ]
        .map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        let timeout = if visible {
            heartbeat
                .saturating_duration_since(Instant::now())
                .as_millis() as i32
                + 1
        } else {
            -1
        };
        // The polled file descriptors remain live until this poll returns.
        let count = unsafe { libc::poll(fds.as_mut_ptr(), 4, timeout) };
        if count < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        if fds[..3].iter().any(|p| p.revents & !libc::POLLIN != 0) {
            break;
        }
        if fds[1].revents != 0 {
            read.read()?;
        } else {
            drop(read);
        }
        if fds[3].revents != 0 {
            let mut data = [0; 32];
            let n = brightness.as_mut().and_then(|c| c.socket.read(&mut data).ok()).unwrap_or(0);
            let percent = if n == 0 { 0 } else { data[n-1] };
            if percent == 0 {
                brightness = None;
            }
            if visible && !publish(Event::Brightness(i32::from(percent))) {
                break;
            }
        }
        if fds[0].revents != 0 {
            let mut byte = [0];
            if ui.read(&mut byte)? != 1 { break; }
            // The high bit distinguishes a local light request from a
            // broker message. Zero percent requests the sensor, never blanking.
            if (128..=228).contains(&byte[0]) {
                if visible {
                    if brightness.is_none() {
                        brightness = original.and_then(brightness::Control::start);
                    }
                    if !brightness.as_mut().is_some_and(|c| c.socket.write_all(&[byte[0]-128]).is_ok()) {
                        brightness = None;
                        publish(Event::Brightness(0));
                    }
                }
                continue;
            }
            if !matches!(byte[0], b'K' | b'H') {
                break;
            }
            if byte[0] == b'H' && !visible {
                continue;
            }
            broker.write_all(&byte)?;
        }
        if fds[2].revents != 0 {
            let len = broker.read(&mut packet)?;
            match &packet[..len] {
                b"W" => withdrawn = true,
                b"B" => {
                    std::thread::sleep(Duration::from_millis(20));
                    withdrawn = true;
                }
                b"L" => offered = true,
                [b'K', ranges @ ..] => {
                    touch.configure(ranges)?;
                    visible = true;
                    if let Some(snapshot) = original {
                        publish(Event::Brightness(-i32::from(snapshot.percent())));
                    }
                }
                [b'T', ..] if !visible => continue,
                [b'T', data @ ..] if visible => {
                    for frame in touch.read(data)? {
                        let (down, deliver) = gate.route(&frame);
                        let now = Instant::now();
                        if (down || (deliver && gate.held)) && (now >= notify_after || gate.sleeping && down) {
                            if !publish(Event::Activity) {
                                break 'session;
                            }
                            notify_after = now + Duration::from_secs(1);
                        }
                        if deliver && !publish(Event::Contacts(frame)) {
                            break 'session;
                        }
                    }
                }
                _ => break,
            }
        }
    }
    drop(brightness);
    // KWin only reclassifies a connector after removing the old DrmOutput.
    // Destroying the lease first loses the compositor's removal notification.
    // Send R with the lease intact, then wait for wp_drm_lease_v1.finished.
    // The broker independently times out a returning session after one second.
    if offered && broker.write_all(b"R").is_ok() {
        let until = Instant::now() + Duration::from_millis(950);
        let granted = retained.is_some() && !state.finished;
        while Instant::now() < until {
            queue.dispatch_pending(&mut state)?;
            if granted && state.finished {
                eprintln!("Uke DSI return acknowledged by KWin");
                break;
            }
            display.flush()?;
            let Some(read) = queue.prepare_read() else { continue };
            let mut fd = libc::pollfd {
                fd: display.as_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let timeout = until.saturating_duration_since(Instant::now()).as_millis() as i32 + 1;
            // The private display connection outlives both the poll and the read.
            let result = unsafe { libc::poll(&mut fd, 1, timeout) };
            if result < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            if result <= 0 || fd.revents != libc::POLLIN {
                break;
            }
            read.read()?;
        }
        if granted && !state.finished {
            eprintln!("Uke DSI return timed out waiting for KWin");
        }
    }
    if let Some(lease) = state.requested.take() {
        lease.destroy();
        let _ = display.flush();
    }
    drop(retained);
    drop(broker);
    Ok(())
}
