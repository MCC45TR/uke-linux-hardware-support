// SPDX-License-Identifier: MIT

use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::bus::Bus;
use crate::service_event::LoginMonitor;

use super::contacts::{Contacts, FRAME_BYTES};
use super::device::TouchpadDevice;
use super::peer::Peer;

const LOGIN: &CStr = c"org.freedesktop.login1";
const SEAT: &CStr = c"/org/freedesktop/login1/seat/seat0";
const SESSION: &CStr = c"org.freedesktop.login1.Session";
const BUS_CALL: Duration = Duration::from_millis(250);
const READY: &[u8] = b"UPAD\x01";

pub(super) enum Endpoint {
    Pad(TouchpadDevice),
    Panel(super::panel::Panel),
}

pub(super) fn serve(
    socket: BorrowedFd<'_>,
    peer: &Peer,
    active: &CStr,
    mut endpoint: Endpoint,
) -> io::Result<()> {
    // Credential dropping happens in the single-threaded service before the
    // session bus opens. The bus sees the active desktop user's credentials.
    let address = format!("unix:path=/run/user/{}/bus", peer.uid);
    std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address);
    let system = Bus::open(false).ok_or_else(denied)?;
    let user = Bus::open(true).ok_or_else(denied)?;
    let monitor = LoginMonitor::open()?;
    let revoked = Rc::new(Cell::new(false));

    let locked = revoked.clone();
    let _lock_watch = user.subscribe(
        c"type='signal',sender='org.freedesktop.ScreenSaver',path='/ScreenSaver',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
        move |message| {
            if message.basic(b'b').and_then(|value| value.as_bool()) != Some(false) {
                locked.set(true);
            }
        },
    )?;
    let _owner_watches = [
        c"type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.KWin'",
        c"type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.ScreenSaver'",
    ].into_iter().map(|match_rule| {
        let lost = revoked.clone();
        user.subscribe(match_rule, move |_| lost.set(true))
    }).collect::<io::Result<Vec<_>>>()?;
    let sleeping = revoked.clone();
    let _sleep_watch = system.subscribe(
        c"type='signal',sender='org.freedesktop.login1',path='/org/freedesktop/login1',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'",
        move |message| {
            if message.basic(b'b').and_then(|value| value.as_bool()) != Some(false) {
                sleeping.set(true);
            }
        },
    )?;

    if active_session(&system, peer.uid).as_deref() != Some(active)
        || !unlocked(&user, peer.compositor)
    {
        return Err(denied());
    }
    while user.process()? {}
    while system.process()? {}
    if revoked.get() {
        return Ok(());
    }
    match &mut endpoint {
        Endpoint::Pad(_) => send_ready(socket)?,
        Endpoint::Panel(p) => p.begin(socket, peer.provider)?,
    }
    loop {
        while user.process()? {}
        while system.process()? {}
        if revoked.get() {
            return Ok(());
        }
        let (login_fd, login_events) = monitor.fd_and_events()?;
        let (touch, timeout) = match &endpoint {
            Endpoint::Pad(_) => (-1, -1),
            Endpoint::Panel(p) => p.watch()?,
        };
        let mut fds = [
            entry(peer.provider_fd.as_raw_fd(), libc::POLLIN),
            entry(peer.compositor_fd.as_raw_fd(), libc::POLLIN),
            entry(login_fd, login_events as libc::c_short),
            user.poll_fd()?,
            system.poll_fd()?,
            entry(socket.as_raw_fd(), libc::POLLIN),
            entry(touch, libc::POLLIN),
        ];
        // No periodic polling after admission. All revocation sources share
        // the same wait and take precedence over queued touch frames.
        let events = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if events < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if fds[..2].iter().any(|fd| fd.revents != 0)
            || fds[5].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
        {
            return Ok(());
        }
        if fds[2].revents != 0 {
            monitor.flush();
            if active_session(&system, peer.uid).as_deref() != Some(active) {
                return Ok(());
            }
        }
        if fds[3].revents != 0 || fds[4].revents != 0 {
            continue;
        }
        if let Endpoint::Panel(panel) = &mut endpoint {
            if events == 0 || fds[6].revents & !libc::POLLIN != 0 {
                return Ok(());
            }
            if fds[5].revents & libc::POLLIN != 0 && !panel.request(socket)? {
                return Ok(());
            }
            if fds[6].revents & libc::POLLIN != 0 {
                panel.forward(socket)?;
            }
            continue;
        }
        if fds[5].revents & libc::POLLIN != 0 {
            let mut bytes = [0; FRAME_BYTES];
            // Reject truncated or overlong packets rather than interpreting
            // them as an input frame. A zero-length packet closes the lease.
            let size = unsafe {
                libc::recv(
                    socket.as_raw_fd(),
                    bytes.as_mut_ptr().cast(),
                    bytes.len(),
                    libc::MSG_DONTWAIT | libc::MSG_TRUNC,
                )
            };
            if size == 0 {
                return Ok(());
            }
            if size < 0 {
                let error = io::Error::last_os_error();
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) {
                    continue;
                }
                return Err(error);
            }
            if size as usize != FRAME_BYTES {
                return Err(invalid_frame());
            }
            let Endpoint::Pad(device) = &mut endpoint else { return Err(denied()) };
            device.update(&Contacts::decode(&bytes).ok_or_else(invalid_frame)?)?;
        }
    }
}

pub(super) fn active_session(bus: &Bus, uid: u32) -> Option<CString> {
    let deadline = Instant::now() + BUS_CALL;
    let mut reply = bus.call_bounded(
        LOGIN,
        SEAT,
        c"org.freedesktop.DBus.Properties",
        c"Get",
        &[c"org.freedesktop.login1.Seat", c"ActiveSession"],
        deadline,
        BUS_CALL,
    )?;
    if !reply.enter(b'v', c"(so)").ok()? || !reply.enter(b'r', c"so").ok()? {
        return None;
    }
    if reply.string(b's')?.is_empty() {
        return None;
    }
    let path = CString::new(reply.string(b'o')?).ok()?;
    let mut reply = bus.call_bounded(
        LOGIN,
        &path,
        c"org.freedesktop.DBus.Properties",
        c"Get",
        &[SESSION, c"User"],
        deadline,
        BUS_CALL,
    )?;
    if !reply.enter(b'v', c"(uo)").ok()?
        || !reply.enter(b'r', c"uo").ok()?
        || reply.unsigned()? != uid
    {
        return None;
    }
    let active = bus
        .property(LOGIN, &path, SESSION, c"Active", b'b', BUS_CALL)?
        .as_bool()?;
    let remote = bus
        .property(LOGIN, &path, SESSION, c"Remote", b'b', BUS_CALL)?
        .as_bool()?;
    let ty = bus.property(LOGIN, &path, SESSION, c"Type", b's', BUS_CALL)?;
    (active && !remote && ty.as_str() == Some("wayland")).then_some(path)
}

fn unlocked(bus: &Bus, compositor: libc::pid_t) -> bool {
    let deadline = Instant::now() + BUS_CALL;
    let Some(owner) = bus.owner(c"org.freedesktop.ScreenSaver", deadline) else {
        return false;
    };
    for name in [c"org.kde.KWin", owner.as_c_str()] {
        if bus
            .call(
                c"org.freedesktop.DBus",
                c"/org/freedesktop/DBus",
                c"org.freedesktop.DBus",
                c"GetConnectionUnixProcessID",
                Some(name),
                deadline,
            )
            .and_then(|mut reply| reply.unsigned())
            != Some(compositor as u32)
        {
            return false;
        }
    }
    bus.call(
        &owner,
        c"/ScreenSaver",
        c"org.freedesktop.ScreenSaver",
        c"GetActive",
        None,
        deadline,
    )
    .and_then(|mut reply| reply.basic(b'b'))
    .and_then(|value| value.as_bool())
        == Some(false)
}

fn send_ready(socket: BorrowedFd<'_>) -> io::Result<()> {
    if unsafe {
        libc::send(
            socket.as_raw_fd(),
            READY.as_ptr().cast(),
            READY.len(),
            libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT,
        )
    } != READY.len() as libc::ssize_t
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn entry(fd: libc::c_int, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}

pub(super) fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the selected Plasma session is unavailable or locked",
    )
}

fn invalid_frame() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "the contact frame is invalid")
}
