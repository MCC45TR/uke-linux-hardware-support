// SPDX-License-Identifier: MIT

use super::{relevant_event, snapshot};
use crate::{client::text, task_io::Events};
use serde_json::Value;
use std::ffi::c_char;
use std::future;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::{io::unix::AsyncFd, sync::oneshot};

fn socket() -> io::Result<AsyncFd<OwnedFd>> {
    let raw = unsafe { libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
        libc::NETLINK_KOBJECT_UEVENT) };
    if raw < 0 { return Err(io::Error::last_os_error()); }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups = 1;
    if unsafe { libc::bind(fd.as_raw_fd(), (&address as *const libc::sockaddr_nl).cast(),
        std::mem::size_of_val(&address) as libc::socklen_t) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the registration owns this socket. No other code can close
    // or replace its file descriptor before Tokio deregisters it.
    unsafe { AsyncFd::register_with_interest(fd, tokio::io::Interest::READABLE) }
        .map_err(io::Error::from)
}

fn drain(socket: &OwnedFd) -> io::Result<bool> {
    let mut bytes = [0u8; 4096];
    let mut important = false;
    for _ in 0..32 {
        let mut sender: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        let mut length = std::mem::size_of_val(&sender) as libc::socklen_t;
        let received = unsafe { libc::recvfrom(socket.as_raw_fd(), bytes.as_mut_ptr().cast(), bytes.len(),
            libc::MSG_DONTWAIT | libc::MSG_TRUNC, (&mut sender as *mut libc::sockaddr_nl).cast(), &mut length) };
        if received < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted { continue; }
            if error.raw_os_error() == Some(libc::ENOBUFS) { return Ok(true); }
            if error.kind() == io::ErrorKind::WouldBlock && important { return Ok(true); }
            return Err(error);
        }
        if received > 0 && received as usize <= bytes.len() && sender.nl_pid == 0
            && sender.nl_family as i32 == libc::AF_NETLINK
            && length as usize >= std::mem::size_of_val(&sender)
        {
            important |= relevant_event(&bytes[..received as usize]);
        }
    }
    Ok(important)
}

async fn next_event(socket: Option<&AsyncFd<OwnedFd>>) -> io::Result<()> {
    let Some(socket) = socket else { return future::pending().await };
    loop {
        let mut ready = socket.readable().await?;
        match ready.try_io(|fd| drain(fd.get_ref())) {
            Ok(result) if result.as_ref().is_ok_and(|important| !important) => tokio::task::yield_now().await,
            Ok(result) => return result.map(|_| ()),
            Err(_) => {}
        }
    }
}

fn sample_delay(report: &Value, events_available: bool) -> Option<Duration> {
    if report["connected"] == true || report["retry"] == true {
        Some(Duration::from_secs(1))
    } else if !events_available {
        Some(Duration::from_secs(3))
    } else {
        None
    }
}

async fn wait_sample(delay: Option<Duration>) {
    match delay {
        Some(delay) => tokio::time::sleep(delay).await,
        None => future::pending().await,
    }
}

async fn monitor(events: &Events<Value>, mut connected: bool) {
    let mut socket = socket().ok();
    let mut previous = Value::Null;
    loop {
        let Ok(sample) = tokio::task::spawn_blocking(move || snapshot(Path::new("/sys"), connected)).await else { break };
        connected = sample["connected"] == true;
        let delay = sample_delay(&sample, socket.is_some());
        if sample != previous {
            events.push(sample.clone(), |_| true);
            previous = sample;
        }
        tokio::select! {
            result = next_event(socket.as_ref()) => {
                if result.is_err() { socket = None; }
            }
            _ = wait_sample(delay) => {}
        }
    }
}

pub struct Telemetry {
    events: Arc<Events<Value>>,
    cancel: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Telemetry {
    fn start(connected: bool) -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let delivery = Arc::clone(&events);
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let thread = thread::Builder::new().name("uke-charge-telemetry".into()).spawn(move || {
            runtime.block_on(async {
                tokio::select! {
                    _ = monitor(&delivery, connected) => {}
                    _ = cancelled => {}
                }
            });
            // A blocked sysfs read cannot keep Qt waiting during page close.
            runtime.shutdown_background();
        })?;
        Ok(Self { events, cancel: Some(cancel), thread: Some(thread) })
    }
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() { let _ = cancel.send(()); }
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_charge_telemetry_start(connected: bool) -> *mut Telemetry {
    Telemetry::start(connected).map_or(ptr::null_mut(), |task| Box::into_raw(Box::new(task)))
}

#[no_mangle]
pub extern "C" fn uke_qt_charge_telemetry_fd(task: &Telemetry) -> i32 { task.events.fd() }

#[no_mangle]
pub extern "C" fn uke_qt_charge_telemetry_take(task: &Telemetry) -> *mut c_char {
    task.events.take().map_or(ptr::null_mut(), |sample| text(sample.to_string()))
}

/// # Safety
/// Drop once after detaching the notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_charge_telemetry_drop(task: *mut Telemetry) {
    if !task.is_null() { drop(unsafe { Box::from_raw(task) }); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disconnected_telemetry_waits_for_kernel_events_and_falls_back_only_without_them() {
        assert_eq!(sample_delay(&json!({"connected": false}), true), None);
        assert_eq!(sample_delay(&json!({"connected": false}), false), Some(Duration::from_secs(3)));
        assert_eq!(sample_delay(&json!({"connected": true}), true), Some(Duration::from_secs(1)));
        assert_eq!(sample_delay(&json!({"retry": true}), true), Some(Duration::from_secs(1)));
    }
}
