// SPDX-License-Identifier: MIT

use super::desktop::{Sender, SenderEvent, PORTAL_READY, STREAMING};
use super::{valid_link, CaptureMode};
use crate::task_io::Events;
use std::io;
use std::net::Ipv4Addr;
use std::process::Stdio;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::sync::oneshot;

const START_FAILED: u32 = 3;
const INVALID_STATUS: u32 = 4;
const DISCONNECTED: u32 = 5;
const ENDED: u32 = 6;
const LINK_FAILED: u32 = 7;
const TIMED_OUT: u32 = 8;
const IDENTITY_MISSING: u32 = 9;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(135);

#[derive(Clone, Copy)]
struct Link {
    ip: Ipv4Addr,
    prefix: u8,
}

enum LinkRequest {
    Available(oneshot::Sender<Link>),
    Reserved(oneshot::Sender<Link>),
    Sent,
}

pub struct Session {
    events: Arc<Events<SenderEvent>>,
    link: Mutex<LinkRequest>,
    cancel: Option<oneshot::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

// OpenAuto owns the USB protocol and the foreground window. A provider is
// optional. Never search PATH or start a background USB service.
const AUTO_APP: &str = "/usr/bin/autoapp";

#[no_mangle]
pub extern "C" fn uke_qt_android_auto_available() -> bool {
    use std::os::unix::fs::MetadataExt;
    (unsafe { libc::geteuid() } != 0) && std::fs::symlink_metadata(AUTO_APP)
        .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o6022 == 0 && m.mode() & 1 == 1)
}

#[no_mangle]
pub extern "C" fn uke_qt_android_auto_start() -> *mut Session {
    if !uke_qt_android_auto_available() { return ptr::null_mut(); }
    Session::start(Command::new(AUTO_APP), CONNECTION_TIMEOUT)
        .map_or(ptr::null_mut(), |session| Box::into_raw(Box::new(session)))
}

fn command(mode: CaptureMode) -> Command {
    let mut command = Command::new("/usr/libexec/uke-control-qt/miracast-session");
    command.arg(match mode { CaptureMode::Mirror => "mirror", CaptureMode::Extend => "extend",
        CaptureMode::Window => "window", CaptureMode::File => "file", CaptureMode::Sink => "sink" });
    command
}

fn signal(events: &Events<SenderEvent>, kind: u32) {
    events.push(SenderEvent { kind, ..SenderEvent::default() }, |_| false);
}

async fn run(
    mut command: Command, mut link: oneshot::Receiver<Link>, events: &Events<SenderEvent>, timeout: Duration,
) {
    if command.as_std().get_program() == AUTO_APP {
        let status = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .kill_on_drop(true).status().await;
        signal(events, match status.ok().and_then(|s| s.code()) {
            Some(0) => DISCONNECTED,
            Some(78) => IDENTITY_MISSING,
            _ => START_FAILED,
        });
        return;
    }
    let Ok(mut child) = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .kill_on_drop(true).spawn() else {
        signal(events, START_FAILED);
        return;
    };
    let mut stdout = child.stdout.take().expect("piped sender output");
    let mut stdin = child.stdin.take();
    let mut output = Sender::default();
    let mut source_ready = false;
    let mut awaiting_link = true;
    let mut streaming = false;
    let mut buffer = [0u8; 512];
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            chunk = stdout.read(&mut buffer) => match chunk {
                Ok(0) => break,
                Ok(size) => {
                    for record in buffer[..size].split_inclusive(|byte| *byte == b'\n') {
                        if !output.append(record) {
                            signal(events, INVALID_STATUS);
                            return;
                        }
                        loop {
                            let event = output.next();
                            if event.kind == 0 { break; }
                            source_ready |= event.kind == PORTAL_READY;
                            streaming |= event.kind == STREAMING;
                            events.push(event, |old| old.kind == STREAMING && event.kind == STREAMING);
                        }
                    }
                }
                Err(_) => {
                    signal(events, ENDED);
                    return;
                }
            },
            // Negotiation can finish before permission. Keep the address
            // in the one-shot channel until the child confirms the source.
            address = &mut link, if source_ready && awaiting_link => {
                awaiting_link = false;
                let Ok(Link { ip, prefix }) = address else { return };
                let mut input = stdin.take().expect("piped sender input");
                let line = format!("{ip}/{prefix}\n");
                if input.write_all(line.as_bytes()).await.is_err() {
                    signal(events, LINK_FAILED);
                    return;
                }
            },
            _ = &mut deadline, if !streaming => {
                signal(events, TIMED_OUT);
                return;
            },
        }
    }
    tokio::select! {
        status = child.wait() => signal(events, if status.is_ok_and(|status| status.success()) {
            DISCONNECTED
        } else {
            ENDED
        }),
        _ = &mut deadline, if !streaming => signal(events, TIMED_OUT),
    }
}

impl Session {
    fn start(command: Command, timeout: Duration) -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (link, address) = oneshot::channel();
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let worker = thread::Builder::new().name("uke-miracast-sender".into()).spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = run(command, address, &delivery, timeout) => {},
                    _ = cancelled => {},
                }
            });
        })?;
        Ok(Self { events, link: Mutex::new(LinkRequest::Available(link)), cancel: Some(cancel), worker: Some(worker) })
    }

    fn reserve_link(&self) -> bool {
        let Ok(mut link) = self.link.lock() else { return false };
        if !matches!(*link, LinkRequest::Available(_)) {
            return false;
        }
        if let LinkRequest::Available(send) = std::mem::replace(&mut *link, LinkRequest::Sent) {
            *link = LinkRequest::Reserved(send);
            return true;
        }
        false
    }

    fn provide_link(&self, ip: Ipv4Addr, prefix: u8) -> bool {
        if !valid_link(ip, prefix) {
            return false;
        }
        let Ok(mut link) = self.link.lock() else { return false };
        if !matches!(*link, LinkRequest::Reserved(_)) {
            return false;
        }
        let LinkRequest::Reserved(send) = std::mem::replace(&mut *link, LinkRequest::Sent) else { return false };
        send.send(Link { ip, prefix }).is_ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

/// # Safety
/// Mode and file each point to its stated number of readable bytes for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_sender_start(mode: *const u8, length: usize, file: *const u8, size: usize, height: u32) -> *mut Session {
    if mode.is_null() || !matches!(length, 4 | 6) || size > 4095 || !matches!(height, 1080 | 1440 | 2160) {
        return ptr::null_mut();
    }
    let bytes = unsafe { std::slice::from_raw_parts(mode, length) };
    let Some(mode) = std::str::from_utf8(bytes).ok().and_then(CaptureMode::from_argument) else {
        return ptr::null_mut();
    };
    let mut child = command(mode);
    child.env("UKE_MIRACAST_MAX_HEIGHT", height.to_string());
    if mode == CaptureMode::File {
        if file.is_null() || size == 0 { return ptr::null_mut(); }
        let Ok(path) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(file, size) }) else {
            return ptr::null_mut();
        };
        if !path.starts_with('/') || path.contains('\0') { return ptr::null_mut(); }
        child.arg(path);
    } else if size != 0 { return ptr::null_mut(); }
    Session::start(child, CONNECTION_TIMEOUT).map_or(ptr::null_mut(), |sender| Box::into_raw(Box::new(sender)))
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_sender_fd(sender: &Session) -> i32 {
    sender.events.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_sender_take(sender: &Session) -> SenderEvent {
    sender.events.take().unwrap_or_default()
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_sender_reserve_link(sender: &Session) -> bool {
    sender.reserve_link()
}

#[no_mangle]
pub extern "C" fn uke_qt_miracast_sender_link(sender: &Session, address: u32, prefix: i32) -> bool {
    u8::try_from(prefix).is_ok_and(|prefix| sender.provide_link(address.into(), prefix))
}

/// # Safety
/// Drop once, after detaching all observers of the sender's descriptor.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_miracast_sender_drop(sender: *mut Session) {
    if !sender.is_null() {
        drop(unsafe { Box::from_raw(sender) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn event(sender: &Session) -> SenderEvent {
        assert!(crate::task_io::wait_readable(sender.events.fd(), Duration::from_secs(3)).unwrap());
        sender.events.take().unwrap()
    }

    #[test]
    fn early_link_is_held_until_source_ready() {
        let mut fixture = Command::new("/usr/bin/bash");
        fixture.args(["-c", r#"
if IFS= read -t 0.15 -r early; then exit 2; fi
echo portal-ready
IFS= read -r addr && [[ $addr == 192.168.49.1/24 ]] || exit 3
"#]);
        let sender = Session::start(fixture, CONNECTION_TIMEOUT).unwrap();
        assert!(sender.reserve_link());
        assert!(sender.provide_link(Ipv4Addr::new(192, 168, 49, 1), 24));
        assert_eq!(event(&sender).kind, PORTAL_READY);
        assert_eq!(event(&sender).kind, DISCONNECTED);
    }

    #[test]
    fn passes_the_link_once_and_preserves_ordered_portal_stream_and_exit_events() {
        let mut fixture = Command::new("/usr/bin/bash");
        fixture.args(["-c", r#"
printf '%s\n' portal-ready portal-ready
IFS= read -r addr && [[ $addr == 192.168.49.1/24 ]] || exit 3
if IFS= read -r extra; then exit 4; fi
printf '%s\n' 'streaming 1920 1080 60'
"#]);
        let sender = Session::start(fixture, CONNECTION_TIMEOUT).unwrap();
        assert_eq!(event(&sender).kind, PORTAL_READY);
        let ip = u32::from(Ipv4Addr::new(192, 168, 49, 1));
        assert!(!uke_qt_miracast_sender_link(&sender, ip, 24));
        assert!(sender.reserve_link());
        assert!(!sender.reserve_link());
        assert!(!uke_qt_miracast_sender_link(&sender, ip, 0));
        assert!(uke_qt_miracast_sender_link(&sender, ip, 24));
        assert!(!uke_qt_miracast_sender_link(&sender, ip, 24));
        assert_eq!(event(&sender), SenderEvent { kind: STREAMING, width: 1920, height: 1080, fps: 60 });
        assert_eq!(event(&sender).kind, DISCONNECTED);
        assert_eq!(uke_qt_miracast_sender_take(&sender), SenderEvent::default());
    }

    #[test]
    fn identifies_spawn_failure_oversized_status_and_connection_timeout() {
        let start = command(CaptureMode::Extend);
        assert_eq!(start.as_std().get_program(), "/usr/libexec/uke-control-qt/miracast-session");
        assert!(start.as_std().get_args().eq([OsStr::new("extend")]));
        let missing = Session::start(Command::new("/no-uke-miracast-test-program"), CONNECTION_TIMEOUT).unwrap();
        assert_eq!(event(&missing).kind, START_FAILED);
        let mut oversized = Command::new("/usr/bin/bash");
        oversized.args(["-c", "printf '%1025s' x"]);
        let oversized = Session::start(oversized, CONNECTION_TIMEOUT).unwrap();
        assert_eq!(event(&oversized).kind, INVALID_STATUS);
        let mut held = Command::new("/usr/bin/sleep");
        held.arg("10");
        let waiting = Session::start(held, Duration::from_millis(40)).unwrap();
        assert_eq!(event(&waiting).kind, TIMED_OUT);
    }
}
