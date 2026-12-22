// SPDX-License-Identifier: MIT

mod profile;
mod live;
use crate::task_io::Events;
use ashpd::zbus::{
    fdo::DBusProxy, message::Type, names::OwnedUniqueName, zvariant::OwnedValue,
    Connection, MatchRule, Message, MessageStream,
};
use futures_util::{future::join_all, StreamExt};
use std::collections::HashMap;
use std::io;
use std::ptr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::sync::{oneshot, watch};

const SERVICE: &str = "org.kde.ScreenBrightness";
const PATH: &str = "/org/kde/ScreenBrightness";
const DISPLAY: &str = "org.kde.ScreenBrightness.Display";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_DISPLAYS: usize = 16;
const MAX_BRIGHTNESS: i32 = 1_000_000;

fn valid_name(name: &str) -> bool {
    name.strip_prefix("display").is_some_and(|suffix| {
        (1..=8).contains(&suffix.len()) && suffix.bytes().all(|digit| digit.is_ascii_digit())
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Panel {
    name: String,
    value: i32,
    maximum: i32,
}

impl Panel {
    fn from_properties(name: String, properties: &HashMap<String, OwnedValue>) -> Option<Self> {
        if properties.get("IsInternal").and_then(|v| bool::try_from(v).ok()) != Some(true) {
            return None;
        }
        let value = i32::try_from(properties.get("Brightness")?).ok()?;
        let maximum = i32::try_from(properties.get("MaxBrightness")?).ok()?;
        valid_range(value, maximum).then_some(Self { name, value, maximum })
    }

    fn percent(&self) -> i32 {
        (self.value * 100 + self.maximum / 2) / self.maximum
    }

    fn requested_value(&self, percent: i32) -> i32 {
        ((percent * self.maximum + 50) / 100).max(1)
    }
}

fn valid_range(value: i32, maximum: i32) -> bool {
    (1..=MAX_BRIGHTNESS).contains(&maximum) && (0..=maximum).contains(&value)
}

async fn bus_call(
    bus: &Connection, owner: &OwnedUniqueName, path: &str, interface: &str, method: &str,
    args: &(impl serde::Serialize + ashpd::zbus::zvariant::DynamicType),
) -> Option<Message> {
    tokio::time::timeout(TIMEOUT, bus.call_method(Some(owner.as_str()), path, Some(interface), method, args))
        .await.ok()?.ok()
}

async fn owner(proxy: &DBusProxy<'_>) -> Option<OwnedUniqueName> {
    tokio::time::timeout(TIMEOUT, proxy.get_name_owner(SERVICE.try_into().ok()?)).await.ok()?.ok()
}

async fn discover(bus: &Connection, owner: &OwnedUniqueName) -> Option<Panel> {
    let reply = bus_call(bus, owner, PATH, PROPERTIES, "Get", &(SERVICE, "DisplaysDBusNames")).await?;
    let names = Vec::<String>::try_from(reply.body().deserialize::<OwnedValue>().ok()?).ok()?;
    let mut names: Vec<_> = names.into_iter().filter(|name| valid_name(name)).collect();
    if names.is_empty() || names.len() > MAX_DISPLAYS {
        return None;
    }
    names.sort_unstable();
    names.dedup();
    let replies = join_all(names.into_iter().map(|name| async move {
        let path = format!("{PATH}/{name}");
        let reply = bus_call(bus, owner, &path, PROPERTIES, "GetAll", &(DISPLAY,)).await?;
        Some((name, reply.body().deserialize::<HashMap<String, OwnedValue>>().ok()?))
    })).await;
    let mut selected = None;
    for reply in replies {
        let (name, properties) = reply?;
        if !bool::try_from(properties.get("IsInternal")?).ok()? {
            continue;
        }
        if selected.is_some() {
            return None;
        }
        selected = Some(Panel::from_properties(name, &properties)?);
    }
    selected
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum EventKind {
    Pending,
    State,
    Failed,
}

#[repr(C)]
pub struct Event {
    revision: u64,
    percent: i32,
    kind: EventKind,
}

fn publish(events: &Events<Event>, kind: EventKind, panel: Option<&Panel>, revision: u64) {
    events.push(Event { revision, kind, percent: panel.map_or(-1, Panel::percent) }, |queued| queued.kind == kind);
}

#[derive(Clone, Copy)]
struct Request {
    revision: u64,
    percent: i32,
}

enum Signal {
    Topology,
    Value(String, i32),
    Range(String, i32, i32),
}

fn decode_signal(message: &Message) -> Option<Signal> {
    match message.header().member()?.as_str() {
        "DisplayAdded" | "DisplayRemoved" => Some(Signal::Topology),
        "BrightnessChanged" => {
            let (name, value, _, _) = message.body().deserialize::<(String, i32, String, String)>().ok()?;
            Some(Signal::Value(name, value))
        }
        "BrightnessRangeChanged" => {
            let (name, maximum, value) = message.body().deserialize::<(String, i32, i32)>().ok()?;
            Some(Signal::Range(name, value, maximum))
        }
        _ => None,
    }
}

async fn session(events: &Events<Event>, mut requests: watch::Receiver<Option<Request>>) -> ashpd::zbus::Result<()> {
    let bus = Connection::session().await?;
    let proxy = DBusProxy::new(&bus).await?;
    let mut providers = MessageStream::for_match_rule(MatchRule::builder()
        .msg_type(Type::Signal).sender("org.freedesktop.DBus")
        .path("/org/freedesktop/DBus").interface("org.freedesktop.DBus")
        .member("NameOwnerChanged").arg(0, SERVICE).build()?, &bus, None).await?;
    let mut signals = MessageStream::for_match_rule(MatchRule::builder()
        .msg_type(Type::Signal).sender(SERVICE).path(PATH).interface(SERVICE).build()?, &bus, None).await?;
    let mut provider = owner(&proxy).await;
    let mut panel = match &provider {
        Some(owner) => discover(&bus, owner).await,
        None => None,
    };
    let mut revision = 1;
    publish(events, EventKind::State, panel.as_ref(), revision);

    loop {
        tokio::select! {
            biased;
            message = providers.next() => {
                let Some(message) = message else { break };
                message?;
                revision += 1;
                publish(events, EventKind::State, None, revision);
                provider = owner(&proxy).await;
                panel = match &provider {
                    Some(owner) => discover(&bus, owner).await,
                    None => None,
                };
            }
            message = signals.next() => {
                let Some(message) = message else { break };
                let message = message?;
                let Some(owner) = &provider else { continue };
                if !message.header().sender().is_some_and(|sender| sender.as_str() == owner.as_str()) {
                    continue;
                }
                match decode_signal(&message) {
                    Some(Signal::Topology) => {
                        revision += 1;
                        publish(events, EventKind::State, None, revision);
                        panel = discover(&bus, owner).await;
                    }
                    Some(Signal::Value(name, value)) => {
                        let Some(selected) = &mut panel else { continue };
                        if selected.name != name || !valid_range(value, selected.maximum) { continue; }
                        selected.value = value;
                    }
                    Some(Signal::Range(name, value, maximum)) => {
                        let Some(selected) = &mut panel else { continue };
                        if selected.name != name || !valid_range(value, maximum) { continue; }
                        selected.value = value;
                        selected.maximum = maximum;
                        revision += 1;
                    }
                    None => continue,
                }
            }
            result = requests.changed() => {
                if result.is_err() { break; }
                let request = *requests.borrow_and_update();
                let (Some(request), Some(selected), Some(provider)) = (request, &panel, &provider) else { continue };
                if request.revision != revision
                    || owner(&proxy).await.as_ref() != Some(provider)
                {
                    continue;
                }
                let path = format!("{PATH}/{}", selected.name);
                if bus_call(&bus, provider, &path, DISPLAY, "SetBrightness",
                    &(selected.requested_value(request.percent), 0u32)).await.is_none()
                {
                    publish(events, EventKind::Failed, panel.as_ref(), revision);
                }
                continue;
            }
        }
        publish(events, EventKind::State, panel.as_ref(), revision);
    }
    Ok(())
}

pub struct Brightness {
    requests: watch::Sender<Option<Request>>,
    events: Arc<Events<Event>>,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Brightness {
    fn start() -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (requests, receive) = watch::channel(None);
        let (stop, close) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let thread = thread::Builder::new().name("uke-kde-brightness".into()).spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = session(&delivery, receive) => publish(&delivery, EventKind::State, None, 0),
                    _ = close => {}
                }
            })
        })?;
        Ok(Self { requests, events, stop: Some(stop), thread: Some(thread) })
    }
}

impl Drop for Brightness {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() { let _ = stop.send(()); }
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_brightness_start() -> *mut Brightness {
    Brightness::start().map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_brightness_fd(task: &Brightness) -> i32 {
    task.events.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_brightness_take(task: &Brightness) -> Event {
    task.events.take().unwrap_or(Event { revision: 0, percent: -1, kind: EventKind::Pending })
}

#[no_mangle]
pub extern "C" fn uke_qt_brightness_set(task: &Brightness, revision: u64, percent: i32) {
    if revision != 0 && (1..=100).contains(&percent) {
        let _ = task.requests.send(Some(Request { revision, percent }));
    }
}

/// # Safety
/// Drop this handle once after detaching its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_brightness_drop(task: *mut Brightness) {
    if !task.is_null() {
        drop(unsafe { Box::from_raw(task) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn brightness_preserves_powerdevil_maximum_before_current_on_the_wire() {
        let message = Message::signal(PATH, SERVICE, "BrightnessRangeChanged")
            .build(&("display1", 1732i32, 609i32)).unwrap();
        assert!(matches!(decode_signal(&message), Some(Signal::Range(id, 609, 1732)) if id == "display1"));
        let message = Message::signal(PATH, SERVICE, "BrightnessChanged")
            .build(&("display1", 609i32, ":1.2", "")).unwrap();
        assert!(matches!(decode_signal(&message), Some(Signal::Value(id, 609)) if id == "display1"));
    }

    #[test]
    fn brightness_rejects_external_or_invalid_ranges_and_keeps_rounding() {
        assert!(valid_name("display5"));
        for name in ["display", "display000000001", "display1/name", "Screen1"] {
            assert!(!valid_name(name));
        }
        let mut properties = HashMap::from([
            ("IsInternal".into(), OwnedValue::from(true)),
            ("Brightness".into(), OwnedValue::from(510i32)),
            ("MaxBrightness".into(), OwnedValue::from(1020i32)),
        ]);
        let panel = Panel::from_properties("display1".into(), &properties).unwrap();
        assert_eq!(panel.percent(), 50);
        assert_eq!(panel.requested_value(1), 10);
        assert_eq!(panel.requested_value(100), 1020);
        properties.insert("MaxBrightness".into(), OwnedValue::from(509i32));
        assert!(Panel::from_properties("display1".into(), &properties).is_none());
        properties.insert("IsInternal".into(), OwnedValue::from(false));
        assert!(Panel::from_properties("display1".into(), &properties).is_none());
    }
}
