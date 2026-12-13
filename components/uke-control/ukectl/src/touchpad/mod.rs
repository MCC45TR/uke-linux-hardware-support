// SPDX-License-Identifier: MIT

use std::io;
use std::os::fd::AsFd;

use crate::bus::Bus;

mod contacts;
mod device;
mod peer;
mod panel;
mod session;

pub fn run() -> io::Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    let input = io::stdin();
    let socket = input.as_fd();
    let peer = peer::Peer::inspect(socket)?;
    // The initial root bus connection is closed before the credential drop.
    let active = {
        let system = Bus::open(false).ok_or_else(session::denied)?;
        session::active_session(&system, peer.uid).ok_or_else(session::denied)?
    };
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--panel")) {
        let panel = panel::Panel::open()?;
        peer.become_session_user()?;
        return session::serve(socket, &peer, &active, session::Endpoint::Panel(panel));
    }
    let device = device::TouchpadDevice::create(device::TouchpadDevice::open()?)?;
    // No input is written before the real KWin has opened the device and the
    // session user has passed the independent lock and ownership checks.
    peer.wait_for_compositor_device(&device.sysname()?)?;
    peer.become_session_user()?;
    session::serve(socket, &peer, &active, session::Endpoint::Pad(device))
}
