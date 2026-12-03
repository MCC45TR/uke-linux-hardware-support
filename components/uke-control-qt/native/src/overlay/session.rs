// SPDX-License-Identifier: MIT

use super::{owner, CALL_TIMEOUT, KWIN, PATH, SERVICE};
use crate::task_io::Events;
use futures_util::StreamExt;
use std::{
    io,
    sync::{mpsc, Arc},
    thread::{self, JoinHandle},
};
use tokio::sync::oneshot;
use zbus::{
    connection::Builder,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
    message::Type,
    object_server::ResponseDispatchNotifier,
    MatchRule, MessageStream,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionEvent {
    NoEvent,
    ScreenAwake,
    Quit,
}

struct OverlayInterface(Arc<Events<SessionEvent>>);

#[zbus::interface(name = "org.uke.ControlQt.DisplayOverlay1")]
impl OverlayInterface {
    fn quit(&self) -> ResponseDispatchNotifier<()> {
        let (response, sent) = ResponseDispatchNotifier::new(());
        let events = Arc::clone(&self.0);
        tokio::spawn(async move {
            sent.await;
            events.push(SessionEvent::Quit, |pending| *pending == SessionEvent::Quit);
        });
        response
    }
}

async fn connect(events: Arc<Events<SessionEvent>>) -> Option<(zbus::Connection, MessageStream)> {
    let bus = Builder::session()
        .serve_at(PATH, OverlayInterface(events))
        .build().await.ok()?;
    let proxy = DBusProxy::new(&bus).await.ok()?;
    owner(&proxy, KWIN).await?;
    let screensaver = "org.freedesktop.ScreenSaver";
    let rule = MatchRule::builder().msg_type(Type::Signal).sender(screensaver)
        .path("/ScreenSaver").interface(screensaver).member("ActiveChanged").build().ok()?;
    let wake = MessageStream::for_match_rule(rule, &bus, std::num::NonZeroUsize::new(4)).await.ok()?;
    let name = bus.request_name_with_flags(SERVICE, RequestNameFlags::DO_NOT_QUEUE).await.ok()?;
    matches!(name, RequestNameReply::PrimaryOwner).then_some((bus, wake))
}

pub(super) struct OverlaySession {
    events: Arc<Events<SessionEvent>>,
    cancel: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl OverlaySession {
    pub(super) fn open() -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (cancel, mut cancelled) = oneshot::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let thread = thread::Builder::new().name("uke-overlay-session".into()).spawn(move || {
            runtime.block_on(async move {
                let connection = tokio::select! {
                    result = tokio::time::timeout(CALL_TIMEOUT, connect(Arc::clone(&delivery))) => result.ok().flatten(),
                    _ = &mut cancelled => return,
                };
                let Some((_bus, mut wake)) = connection else { return; };
                if ready.send(()).is_err() { return; }
                tokio::select! {
                    _ = &mut cancelled => {}
                    _ = async {
                        while let Some(Ok(message)) = wake.next().await {
                            if message.body().deserialize::<bool>().ok() == Some(false) {
                                delivery.push(SessionEvent::ScreenAwake, |pending| *pending == SessionEvent::ScreenAwake);
                            }
                        }
                    } => {
                        delivery.push(SessionEvent::Quit, |pending| *pending == SessionEvent::Quit);
                        let _ = cancelled.await;
                    }
                }
            });
        })?;
        let session = Self { events, cancel: Some(cancel), thread: Some(thread) };
        started.recv_timeout(CALL_TIMEOUT).map_err(|_| io::Error::other("overlay session unavailable"))?;
        Ok(session)
    }

    pub(super) fn fd(&self) -> i32 { self.events.fd() }

    pub(super) fn take(&self) -> SessionEvent { self.events.take().unwrap_or(SessionEvent::NoEvent) }
}

impl Drop for OverlaySession {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task_io::wait_readable;

    #[tokio::test]
    #[ignore = "requires an isolated D-Bus session"]
    async fn overlay_service_keeps_one_owner_delivers_unlock_and_acknowledges_quit() {
        let bus = zbus::Connection::session().await.unwrap();
        let screensaver = "org.freedesktop.ScreenSaver";
        for name in [KWIN, screensaver] {
            assert_eq!(
                bus.request_name_with_flags(name, RequestNameFlags::DO_NOT_QUEUE).await.unwrap(),
                RequestNameReply::PrimaryOwner,
            );
        }
        let session = OverlaySession::open().unwrap();
        assert!(OverlaySession::open().is_err());
        for locked in [true, false] {
            bus.emit_signal(None::<&str>, "/ScreenSaver", screensaver, "ActiveChanged", &locked).await.unwrap();
        }
        wait_readable(session.events.fd(), CALL_TIMEOUT).unwrap();
        assert!(session.events.take() == Some(SessionEvent::ScreenAwake));
        assert!(session.events.take().is_none());
        tokio::time::timeout(CALL_TIMEOUT, bus.call_method(
            Some(SERVICE), PATH, Some(super::super::INTERFACE), "Quit", &(),
        )).await.unwrap().unwrap().body().deserialize::<()>().unwrap();
        wait_readable(session.events.fd(), CALL_TIMEOUT).unwrap();
        assert!(session.events.take() == Some(SessionEvent::Quit));
    }
}
