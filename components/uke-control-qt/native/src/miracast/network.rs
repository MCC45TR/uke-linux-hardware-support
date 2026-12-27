// SPDX-License-Identifier: MIT

use super::{desktop::Discovery, valid_link, CaptureMode};
use crate::{client::text, task_io::Events};
use ashpd::zbus::{
    fdo::DBusProxy, message::Type, names::OwnedUniqueName,
    OwnedObjectPath, OwnedVariant, Variant, Connection, MatchRule, Message, MessageStream,
};
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, CStr};
use std::io;
use std::net::Ipv4Addr;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tokio::sync::oneshot;

const NM: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const WIFI_P2P: &str = "org.freedesktop.NetworkManager.Device.WifiP2P";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const PEER: &str = "org.freedesktop.NetworkManager.WifiP2PPeer";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const DEVICES: &str = "/org/freedesktop/NetworkManager/Devices/";
const PEERS: &str = "/org/freedesktop/NetworkManager/WifiP2PPeer/";
const ACTIVE: &str = "/org/freedesktop/NetworkManager/ActiveConnection/";
const TIMEOUT: Duration = Duration::from_secs(3);
const FIND_SECONDS: i32 = 15;
const MAX_DEVICES: usize = 64;
const MAX_PEERS: usize = 128;

// A cancelled StartFind may still complete remotely. Serialize scan sessions
// until the previous device's StopFind has been sent and bounded.
static FIND_GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(super) fn numbered_path(path: &str, prefix: &str) -> bool {
    path.strip_prefix(prefix).is_some_and(|id| {
        (1..=10).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
    })
}

struct Bus {
    connection: Connection,
    owner: OwnedUniqueName,
}

impl Bus {
    async fn open() -> Option<Self> {
        let connection = tokio::time::timeout(TIMEOUT, Connection::system()).await.ok()?.ok()?;
        let proxy = DBusProxy::new(&connection).await.ok()?;
        let owner = tokio::time::timeout(TIMEOUT, proxy.get_name_owner(NM.try_into().ok()?))
            .await.ok()?.ok()?;
        Some(Self { connection, owner })
    }

    async fn call(
        &self, path: &str, interface: &str, method: &str,
        arguments: &(impl serde::Serialize + ashpd::zbus::DynamicType),
    ) -> Option<Message> {
        tokio::time::timeout(TIMEOUT, self.connection.call_method(
            Some(self.owner.as_str()), path, Some(interface), method, arguments,
        )).await.ok()?.ok()
    }

    async fn get_all(&self, path: &str, interface: &str) -> Option<HashMap<String, OwnedVariant>> {
        self.call(path, PROPERTIES, "GetAll", &(interface,)).await?.body().deserialize().ok()
    }

    async fn find_device(&self) -> Result<OwnedObjectPath, Notice> {
        let devices: Vec<OwnedObjectPath> = self.call(ROOT, NM, "GetDevices", &()).await
            .and_then(|reply| reply.body().deserialize().ok()).ok_or(Notice::NoNetwork)?;
        if devices.is_empty() {
            return Err(Notice::NoNetwork);
        }
        let mut replies = devices.into_iter().filter(|path| numbered_path(path.as_str(), DEVICES))
            .take(MAX_DEVICES).map(|path| async move {
                let properties = self.get_all(path.as_str(), WIFI_P2P).await?;
                properties.get("Peers")?;
                Some(path)
            }).collect::<FuturesUnordered<_>>();
        while let Some(reply) = replies.next().await {
            if let Some(device) = reply { return Ok(device); }
        }
        Err(Notice::NoP2p)
    }

    async fn read_peers(&self, device: &OwnedObjectPath) -> Vec<OwnedObjectPath> {
        self.call(device.as_str(), PROPERTIES, "Get", &(WIFI_P2P, "Peers")).await
            .and_then(|reply| reply.body().deserialize::<OwnedVariant>().ok())
            .and_then(|value| Vec::try_from(value).ok()).unwrap_or_default()
    }

    async fn receiver(&self, path: &OwnedObjectPath) -> Option<(String, Vec<u8>)> {
        let mut properties = self.get_all(path.as_str(), PEER).await?;
        // NetworkManager keeps peers across scans. An old object can
        // still advertise "available" after the display has gone away.
        if let Some(value) = properties.remove("LastSeen") {
            let last = i32::try_from(value).ok()?;
            if !fresh(last, boot_seconds()?) { return None; }
        }
        let name = String::try_from(properties.remove("Name")?).ok()?;
        let elements = Vec::<u8>::try_from(properties.remove("WfdIEs")?).ok()?;
        Some((peer_name(&name), elements))
    }

    async fn peer(&self, path: OwnedObjectPath, token: u64) -> (OwnedObjectPath, u64, Option<(String, Vec<u8>)>) {
        let data = self.receiver(&path).await;
        (path, token, data)
    }
}

fn boot_seconds() -> Option<i64> {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: now points to a writable timespec for this call.
    (unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) } == 0)
        .then_some(now.tv_sec)
}

fn fresh(last: i32, now: i64) -> bool {
    last >= 0 && (0..=i64::from(FIND_SECONDS) + 1).contains(&(now - i64::from(last)))
}

fn peer_name(name: &str) -> String {
    if name.len() > 4096 { return String::new(); }
    let mut remaining = 160;
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take_while(|character| {
        if character.len_utf16() > remaining { return false; }
        remaining -= character.len_utf16();
        true
    }).collect()
}

fn find_options() -> HashMap<&'static str, OwnedVariant> {
    HashMap::from([("timeout", OwnedVariant::from(FIND_SECONDS))])
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Pending,
    Receivers,
    Finished,
    NoNetwork,
    NoP2p,
    StartFailed,
    VisibilityFailed,
}

#[derive(Default)]
struct Results {
    device: Option<OwnedObjectPath>,
    owner: Option<OwnedUniqueName>,
    peers: Discovery,
}

// Visibility remains opt-in. Ordinary scans do not change advertisements.
const VISIBLE_SERVICE: &str = "/usr/lib/systemd/system/uke-miracast-visible.service";

#[no_mangle]
pub extern "C" fn uke_qt_miracast_visibility_available() -> bool {
    use std::os::unix::fs::MetadataExt;
    (unsafe { libc::geteuid() } != 0) &&
        std::fs::symlink_metadata(VISIBLE_SERVICE).is_ok_and(|m|
            m.is_file() && m.uid() == 0 && m.mode() & 0o022 == 0)
}

async fn advertise() -> bool {
    if !uke_qt_miracast_visibility_available() { return false; }
    use std::process::Stdio;
    // The system bus checks local authorization. No peer input, file
    // paths or radio settings are passed across the privilege boundary.
    let mut request = tokio::process::Command::new("/usr/bin/systemctl");
    request.args(["--system", "--no-pager", "start", "uke-miracast-visible.service"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    matches!(tokio::time::timeout(Duration::from_secs(60), request.status()).await,
        Ok(Ok(status)) if status.success())
}

struct Shared {
    notices: Events<Notice>,
    results: Mutex<Results>,
}

impl Shared {
    fn notify(&self, notice: Notice) {
        self.notices.push(notice, |queued| *queued == Notice::Receivers);
    }
}

async fn scan(shared: &Shared, visible: bool, mut cancelled: oneshot::Receiver<()>) -> Notice {
    let _guard = tokio::select! {
        biased;
        _ = &mut cancelled => return Notice::Finished,
        guard = FIND_GATE.lock() => guard,
    };
    let setup = async {
        let bus = Bus::open().await.ok_or(Notice::NoNetwork)?;
        let device = bus.find_device().await?;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(bus.owner.as_str())
            .path(device.as_str()).interface(WIFI_P2P).build().map_err(|_| Notice::StartFailed)?;
        let signals = MessageStream::for_match_rule(rule, &bus.connection, None).await
            .map_err(|_| Notice::StartFailed)?;
        // Some sinks publish their WFD information after PeerAdded.
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(bus.owner.as_str())
            .path_namespace(PEERS.trim_end_matches('/')).interface(PROPERTIES)
            .member("PropertiesChanged").arg(0, PEER).build().map_err(|_| Notice::StartFailed)?;
        let changes = MessageStream::for_match_rule(rule, &bus.connection, None).await
            .map_err(|_| Notice::StartFailed)?;
        Ok::<_, Notice>((bus, device, signals, changes))
    };
    let (bus, device, signals, changes) = tokio::select! {
        biased;
        _ = &mut cancelled => return Notice::Finished,
        result = setup => match result {
            Ok(setup) => setup,
            Err(notice) => return notice,
        },
    };
    if !matches!(cancelled.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return Notice::Finished;
    }
    if visible {
        tokio::select! {
            biased;
            _ = &mut cancelled => return Notice::Finished,
            ok = advertise() => if !ok { return Notice::VisibilityFailed; },
        }
    }
    // Once sent, let StartFind complete or reach its call deadline before
    // cleaning up. Cancellation then cannot overtake a successful start.
    let started = tokio::time::timeout(TIMEOUT, bus.connection.call_method(
        Some(bus.owner.as_str()), device.as_str(), Some(WIFI_P2P), "StartFind", &(find_options(),),
    )).await;
    let stop_required = matches!(&started, Ok(Ok(_)) | Err(_));
    let generation = started.ok().and_then(Result::ok).and_then(|_| {
        shared.results.lock().ok().map(|mut result| {
            result.device = Some(device.clone());
            result.owner = Some(bus.owner.clone());
            result.peers.start()
        })
    });
    let notice = if let Some(generation) = generation {
        observe(shared, &bus, &device, generation, signals, changes, &mut cancelled).await
    } else {
        Notice::StartFailed
    };
    if stop_required {
        let _ = bus.call(device.as_str(), WIFI_P2P, "StopFind", &()).await;
    }
    if let Ok(mut result) = shared.results.lock() {
        result.peers.finish();
    }
    notice
}

async fn observe(
    shared: &Shared, bus: &Bus, device: &OwnedObjectPath, generation: u64,
    mut signals: MessageStream, mut changes: MessageStream, cancelled: &mut oneshot::Receiver<()>,
) -> Notice {
    let deadline = tokio::time::sleep(Duration::from_secs(FIND_SECONDS as u64));
    tokio::pin!(deadline);
    let mut replies = FuturesUnordered::new();
    let queue = |path: OwnedObjectPath, replies: &FuturesUnordered<_>| {
        if !numbered_path(path.as_str(), PEERS) || replies.len() >= MAX_PEERS { return; }
        if let Ok(mut result) = shared.results.lock() {
            let token = result.peers.begin_peer(generation, path.as_str());
            if token != 0 { replies.push(bus.peer(path, token)); }
        }
    };
    let peers = tokio::select! {
        biased;
        _ = &mut *cancelled => return Notice::Finished,
        peers = bus.read_peers(device) => peers,
    };
    let mut known = HashSet::new();
    for peer in peers.into_iter().take(MAX_PEERS) {
        if numbered_path(peer.as_str(), PEERS) && known.insert(peer.clone()) { queue(peer, &replies); }
    }
    loop {
        tokio::select! {
            biased;
            _ = &mut *cancelled => return Notice::Finished,
            _ = &mut deadline => return Notice::Finished,
            signal = signals.next() => {
                let Some(Ok(signal)) = signal else { return Notice::StartFailed };
                let header = signal.header();
                let Some(member) = header.member() else { continue };
                let Ok(path) = signal.body().deserialize::<OwnedObjectPath>() else { continue };
                match member.as_str() {
                    "PeerAdded" if numbered_path(path.as_str(), PEERS) && known.len() < MAX_PEERS => {
                        known.insert(path.clone());
                        queue(path, &replies);
                    }
                    "PeerRemoved" => {
                        known.remove(&path);
                        if shared.results.lock().is_ok_and(|mut result| result.peers.remove(path.as_str())) {
                            shared.notify(Notice::Receivers);
                        }
                    }
                    _ => {}
                }
            }
            change = changes.next() => {
                let Some(Ok(change)) = change else { return Notice::StartFailed };
                let header = change.header();
                let Some(path) = header.path() else { continue };
                // Ignore other adapters, removed peers and frequent signal-strength updates.
                let Some(peer) = known.iter().find(|peer| peer.as_str() == path.as_str()) else { continue };
                let Ok((_, fields, invalid)) = change.body()
                    .deserialize::<(String, HashMap<String, OwnedVariant>, Vec<String>)>() else { continue };
                if fields.keys().chain(&invalid).any(|key| matches!(key.as_str(), "Name" | "WfdIEs" | "LastSeen")) {
                    queue(peer.clone(), &replies);
                }
            }
            Some((path, token, data)) = replies.next(), if !replies.is_empty() => {
                let (name, elements) = data.unwrap_or_default();
                if shared.results.lock().is_ok_and(|mut result| {
                    result.peers.observe(path.as_str(), token, &name, &elements)
                }) {
                    shared.notify(Notice::Receivers);
                }
            }
        }
    }
}

pub struct Scan {
    shared: Arc<Shared>,
    cancel: Option<oneshot::Sender<()>>,
}

impl Scan {
    fn start(receiving: bool, visible: bool) -> io::Result<Self> {
        let shared = Arc::new(Shared { notices: Events::open()?, results: Mutex::new(Results::default()) });
        shared.results.lock().expect("new discovery").peers.receiving = receiving;
        let delivery = Arc::clone(&shared);
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        thread::Builder::new().name("uke-miracast-find".into()).spawn(move || {
            let notice = runtime.block_on(scan(&delivery, visible, cancelled));
            delivery.notify(notice);
        })?;
        Ok(Self { shared, cancel: Some(cancel) })
    }

    fn stop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
    }
}

impl Drop for Scan { fn drop(&mut self) { self.stop(); } }

#[no_mangle]
pub extern "C" fn uke_qt_miracast_sources_start(visible: bool) -> *mut Scan {
    Scan::start(true, visible).map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_scan_start() -> *mut Scan {
    Scan::start(false, false).map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_scan_fd(scan: &Scan) -> i32 { scan.shared.notices.fd() }

#[no_mangle]
pub extern "C" fn uke_qt_miracast_scan_take(scan: &Scan) -> Notice {
    scan.shared.notices.take().unwrap_or(Notice::Pending)
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_scan_stop(scan: &mut Scan) { scan.stop(); }

#[no_mangle]
pub extern "C" fn uke_qt_miracast_scan_peers(scan: &Scan) -> *mut c_char {
    scan.shared.results.lock().ok().map_or(ptr::null_mut(), |result| text(result.peers.document().to_string()))
}

/// # Safety
/// Both arguments must point to readable NUL-terminated strings.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_scan_can_connect(
    scan: &Scan, peer: *const c_char, capture: *const c_char,
) -> bool {
    if peer.is_null() || capture.is_null() { return false; }
    let (Ok(peer), Ok(capture)) = (unsafe { CStr::from_ptr(peer) }.to_str(), unsafe { CStr::from_ptr(capture) }.to_str()) else {
        return false;
    };
    let Some(mode) = CaptureMode::from_argument(capture) else { return false; };
    scan.shared.results.lock()
        .is_ok_and(|result| result.device.is_some() && result.peers.receiving == (mode == CaptureMode::Sink) && result.peers.contains(peer))
}

/// # Safety
/// Drop once after detaching the readiness notification.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_scan_drop(scan: *mut Scan) {
    if !scan.is_null() { drop(unsafe { Box::from_raw(scan) }); }
}

type Profile = HashMap<&'static str, HashMap<&'static str, Variant<'static>>>;

fn profile(receiving: bool, extended: bool) -> Profile {
    let (role, zone) = if receiving { (0x11, "uke-miracast-receive") } else { (0x90, "uke-miracast") };
    let mut elements = vec![0u8, 0, 6, 0, role, 0x1c, 0x44, 0, 0xc8];
    // Keep the normal R1 source and sink profiles unchanged. A display
    // can use the R2 source information during group negotiation before M3.
    if extended && !receiving { elements.extend_from_slice(&[11, 0, 2, 0, 0]); }
    HashMap::from([
        ("connection", HashMap::from([("id", Variant::from("Uke Miracast")),
            ("zone", Variant::from(zone)), ("autoconnect", Variant::from(false))])),
        ("wifi-p2p", HashMap::from([("wfd-ies", Variant::new(elements))])),
        ("ipv4", HashMap::from([("method", Variant::from("auto")), ("never-default", Variant::from(true))])),
        ("ipv6", HashMap::from([("method", Variant::from("disabled"))])),
    ])
}

fn activation_options() -> HashMap<&'static str, Variant<'static>> {
    HashMap::from([("persist", Variant::from("volatile")), ("bind-activation", Variant::from("dbus-client"))])
}

fn prefix_length(mask: u32) -> Option<u8> {
    let prefix = mask.leading_ones();
    (mask == u32::MAX.checked_shl(32 - prefix).unwrap_or(0)).then_some(prefix as u8)
}

pub fn address_for(interface: &str) -> Option<(Ipv4Addr, u8)> {
    if !interface.starts_with("p2p-") || interface.len() >= libc::IFNAMSIZ {
        return None;
    }
    struct Addresses(*mut libc::ifaddrs);
    impl Drop for Addresses {
        fn drop(&mut self) { unsafe { libc::freeifaddrs(self.0) }; }
    }
    let mut raw = ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut raw) } != 0 { return None; }
    let addresses = Addresses(raw);
    let mut next = addresses.0;
    while let Some(item) = unsafe { next.as_ref() } {
        next = item.ifa_next;
        if item.ifa_addr.is_null() || item.ifa_netmask.is_null() || item.ifa_name.is_null() {
            continue;
        }
        let Some((address, mask)) = (unsafe {
            let ipv4 = |address: *const libc::sockaddr| {
                ((*address).sa_family as i32 == libc::AF_INET)
                    .then(|| (*address.cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes())
            };
            ipv4(item.ifa_addr).zip(ipv4(item.ifa_netmask))
        }) else { continue };
        if unsafe { CStr::from_ptr(item.ifa_name) }.to_bytes() != interface.as_bytes() { continue; }
        let ip = Ipv4Addr::from(address);
        if let Some(prefix) = prefix_length(u32::from_be_bytes(mask)).filter(|prefix| valid_link(ip, *prefix)) {
            return Some((ip, prefix));
        }
    }
    None
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkStatus { Pending, Ready, ActivationFailed, NoAddress, Lost, Cancelled, NegotiationTimeout }

#[repr(C)]
pub struct LinkEvent {
    status: LinkStatus,
    address: u32,
    prefix: i32,
}

fn state_event(state: u32, previous: u32, reason: u32) -> LinkStatus {
    match state {
        100 => LinkStatus::Ready, // NM_DEVICE_STATE_ACTIVATED
        120 if previous == 50 && reason == 11 => LinkStatus::NegotiationTimeout,
        120 => LinkStatus::Lost, // NM_DEVICE_STATE_FAILED
        30 if previous > 30 => LinkStatus::Lost, // NM_DEVICE_STATE_DISCONNECTED
        _ => LinkStatus::Pending,
    }
}

struct Target {
    extended: bool,
    receiving: bool,
    owner: OwnedUniqueName,
    device: OwnedObjectPath,
    peer: OwnedObjectPath,
}

// StopFind runs before activation. If selection took longer than the
// freshness window, refresh only the selected object. Never substitute
// another device with the same display name or repeat an invitation.
async fn confirm_receiver(bus: &Bus, target: &Target, cancelled: &mut oneshot::Receiver<()>) -> bool {
    let available = |(name, elements): (String, Vec<u8>)| {
        !name.is_empty() && elements.len() <= 4096 && super::available_peer(&elements, target.receiving)
    };
    if let Some(data) = bus.receiver(&target.peer).await { return available(data); }
    let Ok(rule) = MatchRule::builder().msg_type(Type::Signal).sender(bus.owner.as_str())
        .path(target.peer.as_str()).interface(PROPERTIES).member("PropertiesChanged")
        .arg(0, PEER).build() else { return false; };
    let Ok(mut changes) = MessageStream::for_match_rule(rule, &bus.connection, None).await else {
        return false;
    };
    if !matches!(cancelled.try_recv(), Err(oneshot::error::TryRecvError::Empty)) { return false; }
    let started = tokio::time::timeout(TIMEOUT, bus.connection.call_method(
        Some(bus.owner.as_str()), target.device.as_str(), Some(WIFI_P2P), "StartFind", &(find_options(),),
    )).await;
    if matches!(started, Ok(Err(_))) { return false; }
    let confirmed = started.is_ok() && tokio::select! {
        biased;
        _ = &mut *cancelled => false,
        _ = tokio::time::sleep(Duration::from_secs(FIND_SECONDS as u64)) => false,
        ready = async {
            loop {
                if let Some(data) = bus.receiver(&target.peer).await { break available(data); }
                if !matches!(changes.next().await, Some(Ok(_))) { break false; }
            }
        } => ready,
    };
    let _ = bus.call(target.device.as_str(), WIFI_P2P, "StopFind", &()).await;
    confirmed
}

async fn link(
    events: &Events<LinkEvent>, target: Target, mut cancelled: oneshot::Receiver<()>,
) -> LinkStatus {
    let _guard = tokio::select! {
        biased;
        _ = &mut cancelled => return LinkStatus::Cancelled,
        guard = FIND_GATE.lock() => guard,
    };
    let setup = async {
        let bus = Bus::open().await?;
        if bus.owner != target.owner { return None; }
        // The scan may already have stopped when a list row is selected.
        // Recheck membership, availability and the adapter before inviting.
        let mut device = bus.get_all(target.device.as_str(), DEVICE).await?;
        if u32::try_from(device.remove("State")?).ok()? != 30
            || !bus.read_peers(&target.device).await.contains(&target.peer)
        {
            return None;
        }
        let states = MessageStream::for_match_rule(MatchRule::builder().msg_type(Type::Signal).sender(bus.owner.as_str())
            .path(target.device.as_str()).interface(DEVICE).member("StateChanged").build().ok()?,
            &bus.connection, None).await.ok()?;
        let owners = MessageStream::for_match_rule(MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.DBus")
            .path("/org/freedesktop/DBus").interface("org.freedesktop.DBus")
            .member("NameOwnerChanged").arg(0, NM).build().ok()?, &bus.connection, None).await.ok()?;
        Some((bus, states, owners))
    };
    let (bus, mut states, mut owners) = tokio::select! {
        biased;
        _ = &mut cancelled => return LinkStatus::Cancelled,
        result = setup => match result {
            Some(setup) => setup,
            None => return LinkStatus::ActivationFailed,
        },
    };
    if !confirm_receiver(&bus, &target, &mut cancelled).await {
        return LinkStatus::ActivationFailed;
    }
    let mut device = bus.get_all(target.device.as_str(), DEVICE).await.unwrap_or_default();
    if device.remove("State").and_then(|state| u32::try_from(state).ok()) != Some(30) {
        return LinkStatus::ActivationFailed;
    }
    if !matches!(cancelled.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
        return LinkStatus::Cancelled;
    }
    let result = bus.call(ROOT, NM, "AddAndActivateConnection2",
        &(profile(target.receiving, target.extended), &target.device, &target.peer, activation_options())).await;
    let Some((_, active, _)) = result.and_then(|reply| reply.body()
        .deserialize::<(OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedVariant>)>().ok()) else {
        return LinkStatus::ActivationFailed;
    };
    if !numbered_path(active.as_str(), ACTIVE) {
        // The volatile connection is bound to this bus client as well.
        return LinkStatus::ActivationFailed;
    }
    let active_state = bus.call(target.device.as_str(), PROPERTIES, "Get", &(DEVICE, "State")).await
        .and_then(|answer| answer.body().deserialize::<OwnedVariant>().ok())
        .and_then(|state| u32::try_from(state).ok()).unwrap_or_default();
    let mut event = state_event(active_state, 0, 0);
    let mut announced = false;
    let terminal = loop {
        match event {
            LinkStatus::Ready if !announced => {
                let owning_link = bus.call(target.device.as_str(), PROPERTIES, "Get", &(DEVICE, "ActiveConnection")).await
                    .and_then(|answer| answer.body().deserialize::<OwnedVariant>().ok())
                    .and_then(|value| OwnedObjectPath::try_from(value).ok());
                if owning_link.as_ref() != Some(&active) { break LinkStatus::Lost; }
                let interface = bus.call(target.device.as_str(), PROPERTIES, "Get", &(DEVICE, "IpInterface")).await
                    .and_then(|answer| answer.body().deserialize::<OwnedVariant>().ok())
                    .and_then(|value| String::try_from(value).ok());
                let Some((address, prefix)) = interface.as_deref().and_then(address_for) else { break LinkStatus::NoAddress };
                events.push(LinkEvent { status: LinkStatus::Ready, address: address.into(), prefix: prefix.into() }, |_| false);
                announced = true;
            }
            LinkStatus::Lost | LinkStatus::NegotiationTimeout => break event,
            _ => {}
        }
        event = tokio::select! {
            biased;
            _ = &mut cancelled => break LinkStatus::Cancelled,
            owner = owners.next() => match owner {
                Some(Ok(message)) if message.body().deserialize::<(String, String, String)>()
                    .is_ok_and(|(_, old, _)| old != bus.owner.as_str()) => LinkStatus::Pending,
                _ => break LinkStatus::Lost,
            },
            state = states.next() => match state {
                Some(Ok(message)) => message.body().deserialize::<(u32, u32, u32)>()
                    .map_or(LinkStatus::Pending, |(state, previous, reason)| state_event(state, previous, reason)),
                _ => break LinkStatus::Lost,
            },
        };
    };
    let _ = bus.call(ROOT, NM, "DeactivateConnection", &(active,)).await;
    terminal
}

pub struct Activation {
    events: Arc<Events<LinkEvent>>,
    cancel: Option<oneshot::Sender<()>>,
}

impl Activation {
    fn start(target: Target) -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        thread::Builder::new().name("uke-miracast-link".into()).spawn(move || {
            let status = runtime.block_on(link(&delivery, target, cancelled));
            delivery.push(LinkEvent { status, address: 0, prefix: -1 }, |_| false);
        })?;
        Ok(Self { events, cancel: Some(cancel) })
    }
}

// The CLI uses the same scan and activation as the desktop, including the
// unique NetworkManager owner and the lifetime of the volatile connection.
pub struct ProjectionLink(Activation);
impl ProjectionLink {
    pub async fn ended(&self) -> io::Result<()> {
        use std::os::fd::BorrowedFd;
        // SAFETY: &self keeps the owning event queue alive until deregistration.
        let fd = unsafe { BorrowedFd::borrow_raw(self.0.events.fd()) }.try_clone_to_owned()?;
        // SAFETY: the registration owns the duplicate until deregistration.
        let events = unsafe { tokio::io::unix::AsyncFd::register_with_interest(fd, tokio::io::Interest::READABLE) }
            .map_err(io::Error::from)?;
        let _event = events.readable().await?;
        Ok(())
    }
}

pub async fn sources() -> io::Result<serde_json::Value> {
    let mut result = Results::default();
    result.peers.receiving = true;
    let shared = Shared { notices: Events::open()?, results: Mutex::new(result) };
    let (_guard, cancelled) = oneshot::channel();
    if !matches!(scan(&shared, false, cancelled).await, Notice::Finished) {
        return Err(io::Error::other("Cannot discover Wi-Fi Direct sources"));
    }
    Ok(shared.results.into_inner().map_err(|_| io::Error::other("Scan lost"))?.peers.document())
}

pub async fn receive_from(id: &str) -> io::Result<(ProjectionLink, Ipv4Addr, u8)> {
    use std::os::fd::BorrowedFd;
    let selected = format!("{PEERS}{id}");
    if !numbered_path(&selected, PEERS) {
        return Err(io::Error::other("Expected a numeric Wi-Fi Direct source ID"));
    }
    let bus = Bus::open().await.ok_or(io::Error::other("NetworkManager unavailable"))?;
    let device = bus.find_device().await.map_err(|_| io::Error::other("No Wi-Fi Direct adapter"))?;
    let peer = bus.read_peers(&device).await.into_iter().find(|path| path.as_str() == selected)
        .ok_or(io::Error::other("Source no longer present"))?;
    let activation = Activation::start(Target { extended: false, receiving: true, owner: bus.owner, device, peer })?;
    // SAFETY: the queue owns its descriptor until after this duplication.
    let fd = unsafe { BorrowedFd::borrow_raw(activation.events.fd()) }.try_clone_to_owned()?;
    // SAFETY: the registration owns the duplicate until deregistration.
    let events = unsafe { tokio::io::unix::AsyncFd::register_with_interest(fd, tokio::io::Interest::READABLE) }
        .map_err(io::Error::from)?;
    let _event = tokio::time::timeout(Duration::from_secs(80), events.readable()).await??;
    let event = activation.events.take().filter(|e| e.status == LinkStatus::Ready)
        .ok_or(io::Error::other("Wi-Fi Direct invitation failed"))?;
    Ok((ProjectionLink(activation), Ipv4Addr::from(event.address), event.prefix as u8))
}

impl Drop for Activation {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
    }
}

/// # Safety
/// The peer must point to a readable NUL-terminated object path.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_link_start(scan: &Scan, peer: *const c_char, extended: bool) -> *mut Activation {
    if peer.is_null() { return ptr::null_mut(); }
    let Ok(peer) = unsafe { CStr::from_ptr(peer) }.to_str() else { return ptr::null_mut() };
    let target = scan.shared.results.lock().ok().and_then(|result| {
        if !result.peers.contains(peer) { return None; }
        Some(Target { extended, receiving: result.peers.receiving, owner: result.owner.clone()?, device: result.device.clone()?, peer: peer.try_into().ok()? })
    });
    target.and_then(|target| Activation::start(target).ok()).map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_link_fd(link: &Activation) -> i32 { link.events.fd() }

#[no_mangle]
pub extern "C" fn uke_qt_miracast_link_take(link: &Activation) -> LinkEvent {
    link.events.take().unwrap_or(LinkEvent { status: LinkStatus::Pending, address: 0, prefix: -1 })
}

/// # Safety
/// Drop once after detaching the readiness notification.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_link_drop(link: *mut Activation) {
    if !link.is_null() { drop(unsafe { Box::from_raw(link) }); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_cached_peers_from_before_a_scan_or_suspend() {
        assert!(boot_seconds().is_some());
        assert!(fresh(25, 25));
        assert!(fresh(25, 41));
        assert!(!fresh(25, 42));
        assert!(!fresh(25, 600));
        assert!(!fresh(-1, 2));
        assert!(!fresh(26, 25));
    }

    #[test]
    fn scan_preserves_the_networkmanager_timeout_type_and_only_uses_child_paths() {
        assert_eq!(i32::try_from(find_options().remove("timeout").unwrap()).unwrap(), 15);
        assert!(numbered_path("/org/freedesktop/NetworkManager/Devices/5", DEVICES));
        assert!(numbered_path("/org/freedesktop/NetworkManager/WifiP2PPeer/10", PEERS));
        for denied in ["/", "/org/freedesktop/NetworkManager/WifiP2PPeer/a",
            "/org/freedesktop/NetworkManager/WifiP2PPeer/1/a"] {
            assert!(!numbered_path(denied, PEERS));
        }
        assert_eq!(peer_name("   TV   room\t2 "), "TV room 2");
        assert_eq!(peer_name(&"🎬".repeat(100)).encode_utf16().count(), 160);
    }

    #[test]
    fn activation_retains_volatile_client_bound_profile_and_validates_prefixes() {
        let settings = profile(false, false);
        assert_eq!(settings["connection"]["zone"], Variant::from("uke-miracast"));
        let sink = profile(true, false);
        assert_eq!(profile(true, true), sink);
        let mut ies = vec![0u8, 0, 6, 0, 0x90, 0x1c, 0x44, 0, 0xc8];
        assert_eq!(settings["wifi-p2p"]["wfd-ies"], Variant::new(ies.clone()));
        ies.extend_from_slice(&[11, 0, 2, 0, 0]);
        assert_eq!(profile(false, true)["wifi-p2p"]["wfd-ies"], Variant::new(ies));
        assert_eq!(sink["connection"]["zone"], Variant::from("uke-miracast-receive"));
        assert_ne!(sink["wifi-p2p"]["wfd-ies"], settings["wifi-p2p"]["wfd-ies"]);
        assert_eq!(settings["ipv4"]["never-default"], Variant::from(true));
        assert_eq!(settings["ipv6"]["method"], Variant::from("disabled"));
        let options = activation_options();
        assert_eq!(options["persist"], Variant::from("volatile"));
        assert_eq!(options["bind-activation"], Variant::from("dbus-client"));
        assert_eq!(prefix_length(0xffff_ff00), Some(24));
        assert_eq!(prefix_length(0xff00_ff00), None);
        assert!(address_for("wlan0").is_none());
    }

    #[test]
    fn only_recognizes_activated_or_lost_devices() {
        assert_eq!(state_event(100, 70, 0), LinkStatus::Ready);
        assert_eq!(state_event(120, 50, 11), LinkStatus::NegotiationTimeout);
        assert_eq!(state_event(120, 50, 0), LinkStatus::Lost);
        assert_eq!(state_event(120, 60, 0), LinkStatus::Lost);
        assert_eq!(state_event(30, 100, 0), LinkStatus::Lost);
        assert_eq!(state_event(30, 20, 0), LinkStatus::Pending);
        assert_eq!(state_event(70, 60, 0), LinkStatus::Pending);
    }
}
