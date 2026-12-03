// SPDX-License-Identifier: MIT

mod wire;

use std::ffi::OsString;
use std::io;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::{Duration, Instant};
use wire::{little, require, LIMIT};

const AF_QIPCRTR: libc::c_int = 42;
const CONTROL: u32 = 0xffff_fffe;
const PACKETS: usize = 64;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
#[repr(C)]
struct Address { family: u16, pad: u16, node: u32, port: u32 }

const _: () = assert!(size_of::<Address>() == 12);

impl Address {
    fn new(node: u32, port: u32) -> Self { Self { family: AF_QIPCRTR as u16, pad: 0, node, port } }

    fn read(socket: &OwnedFd) -> Result<Self, String> {
        let mut local = Self::default();
        let mut length = size_of::<Self>() as libc::socklen_t;
        require(unsafe { libc::getsockname(socket.as_raw_fd(), (&mut local as *mut Self).cast(), &mut length) } == 0
            && length as usize == size_of::<Self>() && local.family == AF_QIPCRTR as u16, "QRTR local address unavailable")?;
        Ok(local)
    }

    fn send(&self, socket: &OwnedFd, packet: &[u8]) -> Result<(), String> {
        require(unsafe { libc::sendto(socket.as_raw_fd(), packet.as_ptr().cast(), packet.len(), 0,
            (self as *const Self).cast(), size_of::<Self>() as libc::socklen_t) } == packet.len() as isize, "QRTR send failed")
    }

    fn same_peer(&self, other: &Self) -> bool { self.family == other.family && self.node == other.node && self.port == other.port }
}

fn receive(socket: &OwnedFd, until: Instant) -> Result<(Address, Vec<u8>), String> {
    let fd = socket.as_raw_fd();
    loop {
        let wait = until.checked_duration_since(Instant::now()).filter(|wait| !wait.is_zero()).ok_or("SSC discovery timed out")?;
        let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut poll, 1, wait.as_millis().max(1) as libc::c_int) };
        if ready < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue; }
        require(ready > 0 && poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) == 0, "SSC transport unavailable or timed out")?;
        let mut packet = vec![0; LIMIT];
        let mut peer = Address::default();
        let mut payload = libc::iovec { iov_base: packet.as_mut_ptr().cast(), iov_len: packet.len() };
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        message.msg_name = (&mut peer as *mut Address).cast();
        message.msg_namelen = size_of::<Address>() as libc::socklen_t;
        message.msg_iov = &mut payload;
        message.msg_iovlen = 1;
        let count = unsafe { libc::recvmsg(fd, &mut message, libc::MSG_DONTWAIT) };
        if count < 0 && matches!(io::Error::last_os_error().kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) { continue; }
        require(count > 0 && count as usize <= LIMIT && message.msg_flags & libc::MSG_TRUNC == 0
            && message.msg_namelen as usize == size_of::<Address>() && peer.family == AF_QIPCRTR as u16, "Invalid QRTR datagram")?;
        packet.truncate(count as usize);
        return Ok((peer, packet));
    }
}

fn endpoint(socket: &OwnedFd, until: Instant) -> Result<Address, String> {
    let local = Address::read(socket)?;
    let bind = Address::new(local.node, 0);
    require(unsafe { libc::bind(socket.as_raw_fd(), (&bind as *const Address).cast(), size_of::<Address>() as libc::socklen_t) } == 0,
        "QRTR bind failed")?;
    let local = Address::read(socket)?;
    let control = Address::new(local.node, CONTROL);
    let lookup = [10u32, 400, 1, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>();
    control.send(socket, &lookup)?;
    for _ in 0..PACKETS {
        let (peer, packet) = receive(socket, until)?;
        if !peer.same_peer(&control) { continue; }
        require(packet.len() == 20, "Invalid QRTR lookup reply")?;
        if little(&packet[..4]) != 4 || little(&packet[4..8]) != 400 || little(&packet[8..12]) != 1 { continue; }
        let server = Address::new(little(&packet[12..16]) as u32, little(&packet[16..20]) as u32);
        require(server.node != 0 && server.port != 0 && server.port != CONTROL, "SSC service not advertised")?;
        return Ok(server);
    }
    Err("SSC service lookup exceeded packet limit".into())
}

fn rpc(packet: &[u8], until: Instant, want_sample: bool, settle: bool, trace: bool) -> Result<Vec<u8>, String> {
    let fd = unsafe { libc::socket(AF_QIPCRTR, libc::SOCK_DGRAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC, 0) };
    require(fd >= 0, "QRTR socket unavailable")?;
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let deadline = until.min(Instant::now() + Duration::from_secs(5));
    let server = endpoint(&socket, deadline)?;
    if trace { eprintln!("SSC service lookup complete"); }
    server.send(&socket, packet)?;
    if trace { eprintln!("SSC request sent"); }
    let settled = Instant::now() + Duration::from_secs(3);
    let mut acknowledged = None;
    let mut traced = 0;
    for _ in 0..PACKETS {
        let (peer, data) = receive(&socket, deadline)?;
        if !peer.same_peer(&server) { continue; }
        let items = wire::tlvs(&data)?;
        match (data[0], little(&data[3..5])) {
            (2, 0x20) => {
                require(acknowledged.is_none() && little(&data[1..3]) == 1, "Wrong QMI response transaction")?;
                let result = wire::tlv(&items, 2)?;
                require(result == [0; 4], "SSC rejected discovery")?;
                let id = wire::tlv(&items, 0x10)?;
                require(id.len() == 8, "Invalid SSC client identity")?;
                require(items.iter().filter(|(kind, _)| *kind == 0x11).all(|(_, value)| *value == [0; 4]), "SSC protobuf request rejected")?;
                acknowledged = Some(little(id));
                if trace { eprintln!("SSC request acknowledged"); }
            }
            (4, 0x21) => {
                let client = acknowledged.ok_or("SSC event precedes acknowledged request")?;
                let identity = wire::tlv(&items, 1)?;
                require(identity.len() == 8 && little(identity) == client, "Foreign SSC client event")?;
                let payload = wire::tlv(&items, 2)?;
                require(payload.len() >= 2 && little(&payload[..2]) as usize == payload.len() - 2, "SSC payload length mismatch")?;
                let event = &payload[2..];
                if want_sample {
                    let mut matching = false;
                    for entry in wire::events(event, None)? {
                        if trace && traced < 8 { eprintln!("SSC received event_id={}", entry.id); traced += 1; }
                        matching |= entry.id == 1025;
                    }
                    if !matching || (settle && Instant::now() < settled) { continue; }
                }
                return Ok(event.to_vec());
            }
            _ => return Err("Unexpected SSC discovery message".into()),
        }
    }
    Err("SSC discovery exceeded packet limit".into())
}

fn discover(name: &str, full: bool) -> Result<(), String> {
    let until = Instant::now() + Duration::from_secs(30);
    let sensor = if name == "all" { "" } else { name };
    let payload = wire::lookup(sensor)?;
    let result = wire::found(&rpc(&payload, until, false, false, false)?, sensor)?;
    println!("{name}: {} SUID(s) in first discovery event; no samples requested", result.len());
    if sensor.is_empty() || full {
        for uid in result {
            let packet = wire::client(uid, 1, &[], false);
            let result = rpc(&packet, until, false, false, false)?;
            println!("{}", wire::attributes(&result, uid, full)?);
        }
    }
    Ok(())
}

fn sample(sensor: &str) -> Result<(), String> {
    let xyz = matches!(sensor, "accel" | "gyro" | "mag");
    let cct = sensor == "cct_front";
    let flicker = sensor == "flicker";
    let rear = sensor == "ambient_light_back_strm";
    require(xyz || cct || flicker || rear || matches!(sensor, "ambient_light" | "ambient_light_back"), "Unsupported sample type")?;
    if cct { eprintln!("CCT phase=metadata"); }
    else if flicker { eprintln!("Flicker: keep the optical path open for a controlled-light test; raw units are unverified"); }
    let until = Instant::now() + Duration::from_secs(30);
    let lookup = wire::lookup(sensor)?;
    let found = wire::found(&rpc(&lookup, until, false, false, cct)?, sensor)?;
    let [uid] = found.as_slice() else { return Err("Exactly one sensor required for bounded sampling".into()); };
    if cct { eprintln!("CCT phase=sample request_id=514 expected_event_id=1025"); }
    let rate = if rear { [0x0d, 0, 0, 0, 0x40] } else { [0x0d, 0, 0, 0x80, 0x3f] };
    let streaming = xyz || rear;
    let packet = wire::client(*uid, if streaming { 513 } else { 514 }, if streaming { &rate } else { &[] }, xyz);
    let event = rpc(&packet, until, true, streaming, cct)?;
    for sample in wire::samples(&event, *uid, if xyz { 3 } else { 0 })? {
        let units = if cct || flicker { " units=unverified" } else { "" };
        print!("{sensor} timestamp_ticks={} status={}{units} data=", sample.ticks, sample.status);
        for value in sample.values { print!("{value} "); }
        println!();
        if cct || flicker { break; }
    }
    Ok(())
}

pub fn command(discovery: bool, args: &[OsString], helper: bool) -> Result<(), (String, u8)> {
    let reason = if discovery { "Use test discover [all|DATATYPE]" } else { "Use test sample DATATYPE" };
    let usage = || (reason.into(), 64);
    let result = if discovery {
        match args {
            [] if !helper => discover("all", false),
            [name] => discover(name.to_str().ok_or_else(usage)?, false),
            [name, attributes] if helper && attributes == "--attributes" => discover(name.to_str().ok_or_else(usage)?, true),
            _ => return Err(usage()),
        }
    } else {
        let [name] = args else { return Err(usage()); };
        sample(name.to_str().ok_or_else(usage)?)
    };
    result.map_err(|error| (error, 1))
}
