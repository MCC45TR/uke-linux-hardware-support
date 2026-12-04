// SPDX-License-Identifier: MIT

use crate::{session_launch::open_overlay, task_io::Events};
use ashpd::zbus::{fdo::DBusProxy, message::Type, names::OwnedUniqueName, Connection, MatchRule, MessageStream};
use futures_util::StreamExt;
use std::ffi::{c_char, CStr, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::{
    sync::{oneshot, watch},
    time::Instant,
};

mod session;
mod window;

const KWIN: &str = "org.kde.KWin";
const SERVICE: &str = "org.uke.ControlQt.DisplayOverlay";
const INTERFACE: &str = "org.uke.ControlQt.DisplayOverlay1";
const PATH: &str = "/Overlay";
const CALL_TIMEOUT: Duration = Duration::from_millis(1500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const EFFECT_TIMEOUT: Duration = Duration::from_millis(1200);

struct OverlayEffect {
    runtime: tokio::runtime::Runtime,
    connection: Connection,
    compositor: OwnedUniqueName,
}

async fn effect_call(
    connection: &Connection,
    compositor: &OwnedUniqueName,
    method: &str,
) -> Option<ashpd::zbus::Message> {
    tokio::time::timeout(
        EFFECT_TIMEOUT,
        connection.call_method(
            Some(compositor.as_str()),
            "/Effects",
            Some("org.kde.kwin.Effects"),
            method,
            &"showfps",
        ),
    )
    .await
    .ok()?
    .ok()
}

impl OverlayEffect {
    fn acquire() -> Option<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
        let (connection, compositor) = runtime.block_on(async {
            let (connection, compositor) = tokio::time::timeout(EFFECT_TIMEOUT, async {
                let connection = Connection::session().await.ok()?;
                let proxy = DBusProxy::new(&connection).await.ok()?;
                let compositor = owner(&proxy, KWIN).await?;
                Some((connection, compositor))
            })
            .await
            .ok()??;
            let loaded = effect_call(&connection, &compositor, "isEffectLoaded").await?;
            if loaded.body().deserialize::<bool>().ok()? {
                return None;
            }
            let result = effect_call(&connection, &compositor, "loadEffect").await?;
            result.body().deserialize::<bool>().ok()?.then_some((connection, compositor))
        })?;
        Some(Self { runtime, connection, compositor })
    }
}

impl Drop for OverlayEffect {
    fn drop(&mut self) {
        self.runtime.block_on(async {
            let _ = effect_call(&self.connection, &self.compositor, "unloadEffect").await;
        });
    }
}

async fn owner(proxy: &DBusProxy<'_>, name: &str) -> Option<OwnedUniqueName> {
    tokio::time::timeout(CALL_TIMEOUT, proxy.get_name_owner(name.try_into().ok()?)).await.ok()?.ok()
}

async fn watch_owner(bus: &Connection, name: &str) -> ashpd::zbus::Result<MessageStream> {
    let rule = MatchRule::builder().msg_type(Type::Signal).sender("org.freedesktop.DBus")
        .path("/org/freedesktop/DBus").interface("org.freedesktop.DBus")
        .member("NameOwnerChanged").arg(0, name).build()?;
    MessageStream::for_match_rule(rule, bus, None).await
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Notice { #[default] State, LaunchFailed, ChangeFailed }

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct View {
    notice: Notice,
    ready: bool,
    available: bool,
    active: bool,
    pending: bool,
}

#[derive(Default)]
struct State {
    compositor: Option<OwnedUniqueName>,
    overlay: Option<OwnedUniqueName>,
    pending: Option<(bool, Instant)>,
}

impl State {
    fn view(&self, notice: Notice) -> View {
        let available = self.compositor.is_some();
        View { notice, ready: true, available,
            active: available && self.overlay.is_some(), pending: self.pending.is_some() }
    }

    fn can_request(&self, enabled: bool) -> bool {
        self.compositor.is_some() && self.pending.is_none() && self.overlay.is_some() != enabled
    }

    fn reconcile(&mut self) -> Notice {
        if self.pending.is_some_and(|(expected, _)| self.overlay.is_some() == expected) {
            self.pending = None;
        }
        if self.compositor.is_none() && self.pending.take().is_some() { Notice::ChangeFailed } else { Notice::State }
    }
}

fn publish(events: &Events<View>, view: View) {
    events.push(view, |queued| queued.notice == view.notice);
}

async fn next_deadline(deadline: Option<Instant>) {
    if let Some(deadline) = deadline { tokio::time::sleep_until(deadline).await; }
    else { std::future::pending::<()>().await; }
}

async fn run(events: &Events<View>, application: &Path, mut requests: watch::Receiver<Option<bool>>) -> ashpd::zbus::Result<()> {
    let bus = Connection::session().await?;
    let proxy = DBusProxy::new(&bus).await?;
    let mut compositor = watch_owner(&bus, KWIN).await?;
    let mut overlay = watch_owner(&bus, SERVICE).await?;
    let (kwin, current) = tokio::join!(owner(&proxy, KWIN), owner(&proxy, SERVICE));
    let mut state = State { compositor: kwin, overlay: current, pending: None };
    publish(events, state.view(Notice::State));

    loop {
        let notice = tokio::select! {
            biased;
            next = compositor.next() => {
                let Some(next) = next else { break };
                next?;
                state.compositor = owner(&proxy, KWIN).await;
                state.reconcile()
            }
            next = overlay.next() => {
                let Some(next) = next else { break };
                next?;
                state.overlay = owner(&proxy, SERVICE).await;
                state.reconcile()
            }
            _ = next_deadline(state.pending.map(|(_, deadline)| deadline)) => {
                state.overlay = owner(&proxy, SERVICE).await;
                let expected = state.pending.take().map(|(expected, _)| expected);
                if expected == Some(state.overlay.is_some()) { Notice::State } else { Notice::ChangeFailed }
            }
            request = requests.changed() => {
                if request.is_err() { break; }
                let Some(enabled) = *requests.borrow_and_update() else { continue };
                if !state.can_request(enabled) {
                    Notice::State
                } else if enabled && !open_overlay(application) {
                    Notice::LaunchFailed
                } else {
                    state.pending = Some((enabled, Instant::now() + REQUEST_TIMEOUT));
                    if let Some(current) = state.overlay.as_ref().filter(|_| !enabled) {
                        let _ = tokio::time::timeout(CALL_TIMEOUT, bus.call_method(
                            Some(current.as_str()), PATH, Some(INTERFACE), "Quit", &(),
                        )).await;
                    }
                    Notice::State
                }
            }
        };
        publish(events, state.view(notice));
    }
    Ok(())
}

pub struct Overlay {
    requests: watch::Sender<Option<bool>>,
    events: Arc<Events<View>>,
    cancel: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Overlay {
    fn start(application: PathBuf) -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (requests, receive) = watch::channel(None);
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let thread = thread::Builder::new().name("uke-display-overlay".into()).spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = run(&delivery, &application, receive) => publish(&delivery, State::default().view(Notice::State)),
                    _ = cancelled => {}
                }
            })
        })?;
        Ok(Self { requests, events, cancel: Some(cancel), thread: Some(thread) })
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

/// # Safety
/// The executable path must be NUL terminated.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_overlay_start(executable: *const c_char) -> *mut Overlay {
    if executable.is_null() { return ptr::null_mut(); }
    let application = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(executable) }.to_bytes()));
    if !application.is_absolute() { return ptr::null_mut(); }
    Overlay::start(application).map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_overlay_fd(task: &Overlay) -> i32 { task.events.fd() }

#[no_mangle]
pub extern "C" fn uke_qt_overlay_take(task: &Overlay) -> View { task.events.take().unwrap_or_default() }

#[no_mangle]
pub extern "C" fn uke_qt_overlay_request(task: &Overlay, enabled: bool) {
    let _ = task.requests.send(Some(enabled));
}

/// # Safety
/// Release this handle once after removing its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_overlay_drop(task: *mut Overlay) {
    if !task.is_null() { drop(unsafe { Box::from_raw(task) }); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_state_requires_the_compositor_and_confirms_the_actual_owner() {
        let mut state = State::default();
        assert!(!state.can_request(true));
        state.compositor = Some(":1.12".try_into().unwrap());
        assert!(state.can_request(true));
        assert!(!state.can_request(false));
        state.pending = Some((true, Instant::now()));
        assert!(!state.can_request(true));
        let notice = state.reconcile();
        assert!(state.view(notice).pending);
        state.overlay = Some(":1.13".try_into().unwrap());
        let notice = state.reconcile();
        let view = state.view(notice);
        assert!(view.active && !view.pending);
        assert!(state.can_request(false));
        state.pending = Some((false, Instant::now()));
        state.compositor = None;
        assert_eq!(state.reconcile(), Notice::ChangeFailed);
        assert!(!state.view(Notice::State).available);
    }
}
