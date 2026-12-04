// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

// asm-generic ioctl encoding used by AArch64 and x86-64.
const fn request<T>(direction: libc::c_ulong, number: libc::c_ulong) -> libc::c_ulong {
    (direction << 30) | ((size_of::<T>() as libc::c_ulong) << 16) | (b'a' as libc::c_ulong) << 8 | number
}

const CAP_TRANSMIT: u32 = 1 << 2;
const CAP_RC: u32 = 1 << 4;
const CAP_NEEDS_HPD: u32 = 1 << 6;
const FLAG_ALLOW_RC: u32 = 1 << 1;
const TX_OK: u8 = 1;
const RX_OK: u8 = 1;
const RX_TIMEOUT: u8 = 1 << 1;
const RX_FEATURE_ABORT: u8 = 1 << 2;
const RX_ABORTED: u8 = 1 << 3;
const GIVE_DEVICE_POWER_STATUS: u8 = 0x8f;
const REPORT_POWER_STATUS: u8 = 0x90;
const GIVE_OSD_NAME: u8 = 0x46;
const SET_OSD_NAME: u8 = 0x47;
const GIVE_AUDIO_STATUS: u8 = 0x71;
const REPORT_AUDIO_STATUS: u8 = 0x7a;
const BROADCAST: u8 = 0x0f;
const ACTIVE_SOURCE: u8 = 0x82;
const REQUEST_ACTIVE_SOURCE: u8 = 0x85;
const GET_CAPS: libc::c_ulong = request::<Caps>(3, 0);
const GET_PHYSICAL_ADDRESS: libc::c_ulong = request::<u16>(2, 1);
const GET_LOGICAL_ADDRESSES: libc::c_ulong = request::<LogicalAddresses>(2, 3);
const TRANSMIT: libc::c_ulong = request::<Message>(3, 5);
const RECEIVE: libc::c_ulong = request::<Message>(3, 6);

#[derive(Default)]
#[repr(C)]
struct Caps {
    driver: [u8; 32],
    name: [u8; 32],
    available_log_addrs: u32,
    capabilities: u32,
    version: u32,
}

#[derive(Default)]
#[repr(C)]
struct LogicalAddresses {
    addresses: [u8; 4],
    mask: u16,
    version: u8,
    count: u8,
    vendor: u32,
    flags: u32,
    osd_name: [u8; 15],
    primary_type: [u8; 4],
    logical_type: [u8; 4],
    all_types: [u8; 4],
    features: [[u8; 12]; 4],
}

#[derive(Default)]
#[repr(C)]
struct Message {
    tx_timestamp: u64,
    rx_timestamp: u64,
    length: u32,
    timeout_ms: u32,
    sequence: u32,
    flags: u32,
    message: [u8; 16],
    reply: u8,
    rx_status: u8,
    tx_status: u8,
    arbitration_lost: u8,
    nack: u8,
    low_drive: u8,
    errors: u8,
}

const _: () = assert!(size_of::<Caps>() == 76 && size_of::<LogicalAddresses>() == 92 && size_of::<Message>() == 56);

struct Peer {
    address: u8,
    name: &'static str,
}

const TV: Peer = Peer { address: 0, name: "TV" };
const AUDIO_SYSTEM: Peer = Peer { address: 5, name: "audio system" };

#[derive(Clone, Copy)]
pub enum Action {
    Status,
    PowerStatus,
    TvName,
    AudioStatus,
    SourceStatus,
    Wake,
    ActiveSource,
    Standby,
}

impl Action {
    pub fn parse(operation: &str) -> Option<Self> {
        match operation {
            "status" => Some(Self::Status),
            "power-status" => Some(Self::PowerStatus),
            "tv-name" => Some(Self::TvName),
            "audio-status" => Some(Self::AudioStatus),
            "source-status" => Some(Self::SourceStatus),
            "wake" => Some(Self::Wake),
            "active-source" => Some(Self::ActiveSource),
            "standby" => Some(Self::Standby),
            _ => None,
        }
    }
}

fn ioctl<T>(device: &File, operation: libc::c_ulong, value: &mut T) -> io::Result<()> {
    // Each request uses its matching C-layout payload and a live adapter descriptor.
    if unsafe { libc::ioctl(device.as_raw_fd(), operation, value as *mut T) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn device_path(path: &Path) -> bool {
    path.to_str().and_then(|name| name.strip_prefix("/dev/cec")).is_some_and(|id| id.parse::<u32>().is_ok()
        && id.as_bytes().iter().all(u8::is_ascii_digit))
}

fn physical_address(address: u16) -> Option<[u8; 4]> {
    if address == 0xffff {
        return None;
    }
    let [a, b] = address.to_be_bytes();
    let parts = [a >> 4, a & 15, b >> 4, b & 15];
    if parts.iter().position(|part| *part == 0)
        .is_some_and(|zero| parts[zero..].iter().any(|part| *part != 0)) {
        return None;
    }
    Some(parts)
}

fn playback_address(mask: u16) -> Option<u8> {
    [4, 8, 11].into_iter().find(|address| mask & (1 << address) != 0)
}

fn format_route([a, b, c, d]: [u8; 4]) -> String {
    format!("{a:x}.{b:x}.{c:x}.{d:x}")
}

fn message(action: Action, initiator: u8, address: u16) -> Message {
    let mut packet = Message { length: 2, ..Message::default() };
    packet.message[0] = initiator << 4;
    packet.message[1] = match action {
        Action::Wake => 0x04, // Image View On, addressed to the TV.
        Action::Standby => 0x36, // Standby, addressed to the TV.
        Action::PowerStatus => {
            packet.reply = REPORT_POWER_STATUS;
            packet.timeout_ms = 1000;
            GIVE_DEVICE_POWER_STATUS
        }
        Action::TvName => {
            packet.reply = SET_OSD_NAME;
            packet.timeout_ms = 1000;
            GIVE_OSD_NAME
        }
        Action::AudioStatus => {
            packet.message[0] |= AUDIO_SYSTEM.address;
            packet.reply = REPORT_AUDIO_STATUS;
            packet.timeout_ms = 1000;
            GIVE_AUDIO_STATUS
        }
        Action::SourceStatus => {
            packet.message[0] |= BROADCAST;
            packet.reply = ACTIVE_SOURCE;
            packet.timeout_ms = 1000;
            REQUEST_ACTIVE_SOURCE
        }
        Action::ActiveSource => {
            packet.message[0] |= BROADCAST;
            packet.message[2..4].copy_from_slice(&address.to_be_bytes());
            packet.length = 4;
            ACTIVE_SOURCE
        }
        Action::Status => unreachable!("Status sends no messages"),
    };
    packet
}

fn receive_result(device: &File, sequence: u32, deadline: Instant) -> Result<Message, String> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("CEC transmission timed out".into());
        }
        let mut fd = libc::pollfd { fd: device.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let timeout = remaining.as_nanos().div_ceil(1_000_000) as i32;
        match unsafe { libc::poll(&mut fd, 1, timeout) } {
            0 => return Err("CEC transmission timed out".into()),
            -1 if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted => continue,
            -1 => return Err(format!("Cannot wait for CEC transmission: {}", io::Error::last_os_error())),
            _ if fd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 => {
                return Err("CEC adapter was disconnected".into());
            }
            _ => {}
        }
        let mut result = Message::default();
        match ioctl(device, RECEIVE, &mut result) {
            Ok(()) if result.sequence != 0 && result.sequence == sequence => return Ok(result),
            Ok(()) => {}
            Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
            Err(err) => return Err(format!("Cannot read CEC transmission result: {err}")),
        }
    }
}

fn acknowledged(status: u8) -> Result<bool, String> {
    match status {
        0 => Ok(false),
        status if status & TX_OK != 0 => Ok(true),
        status => Err(format!("CEC transmission failed (kernel status 0x{status:02x})")),
    }
}

fn transmit(device: &File, mut packet: Message) -> Result<Option<Message>, String> {
    let expects_reply = packet.reply != 0;
    ioctl(device, TRANSMIT, &mut packet).map_err(|err| format!("Cannot submit CEC message: {err}"))?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let sequence = packet.sequence;
    let mut result = packet;
    loop {
        let sent = acknowledged(result.tx_status)?;
        // A matched CEC reply result can include the transmit status or arrive separately.
        if expects_reply && result.rx_status != 0 {
            return Ok(Some(result));
        }
        if sent && !expects_reply {
            return Ok(None);
        }
        result = receive_result(device, sequence, deadline)?;
    }
}

fn directed_reply_payload<'a>(
    reply: &'a Message,
    peer: Peer,
    initiator: u8,
    opcode: u8,
    description: &str,
) -> Result<&'a [u8], String> {
    let name = peer.name;
    if reply.rx_status & RX_TIMEOUT != 0 {
        return Err(format!("The {name} did not reply to the CEC {description} request"));
    }
    if reply.rx_status & RX_ABORTED != 0 {
        return Err(format!("The CEC {description} request was interrupted by an adapter change"));
    }
    if reply.rx_status & RX_FEATURE_ABORT != 0 {
        return Err(format!("The {name} rejected the CEC {description} request"));
    }
    let invalid = || format!("The {name} did not send a valid directed CEC {description} report");
    if reply.rx_status != RX_OK || reply.message[0] != (peer.address << 4 | initiator)
        || reply.message[1] != opcode {
        return Err(invalid());
    }
    reply.message.get(2..reply.length as usize).ok_or_else(invalid)
}

fn tv_power_status(reply: &Message, initiator: u8) -> Result<&'static str, String> {
    let [code] = directed_reply_payload(reply, TV, initiator, REPORT_POWER_STATUS, "power status")? else {
        return Err("The TV did not send a valid directed CEC power status report".into());
    };
    match code {
        0 => Ok("on"),
        1 => Ok("standby"),
        2 => Ok("transition-to-on"),
        3 => Ok("transition-to-standby"),
        _ => Err("The TV sent an unknown CEC power status".into()),
    }
}

fn tv_name(reply: &Message, initiator: u8) -> Result<&str, String> {
    let name = directed_reply_payload(reply, TV, initiator, SET_OSD_NAME, "TV name")?;
    if !name.iter().all(|byte| (b' '..=b'~').contains(byte)) || !name.iter().any(|byte| *byte != b' ') {
        return Err("The TV did not send a printable CEC name".into());
    }
    std::str::from_utf8(name).map_err(|_| "The TV did not send a printable CEC name".into())
}

fn audio_status(reply: &Message, initiator: u8) -> Result<(bool, Option<u8>), String> {
    let [status] = directed_reply_payload(reply, AUDIO_SYSTEM, initiator, REPORT_AUDIO_STATUS, "audio status")? else {
        return Err("The audio system did not send a valid directed CEC audio status report".into());
    };
    let volume = match status & 0x7f {
        value @ 0..=100 => Some(value),
        0x7f => None,
        _ => return Err("The audio system sent a reserved CEC volume value".into()),
    };
    Ok((status & 0x80 != 0, volume))
}

fn source_status(reply: &Message, initiator: u8) -> Result<(Option<u8>, [u8; 4]), String> {
    if reply.rx_status & RX_TIMEOUT != 0 {
        return Err("No device reported an active CEC source".into());
    }
    if reply.rx_status & RX_ABORTED != 0 {
        return Err("The CEC source request was interrupted by an adapter change".into());
    }
    if reply.rx_status & RX_FEATURE_ABORT != 0 {
        return Err("A device rejected the CEC source request".into());
    }
    let Some([header, opcode, high, low]) = reply.message.get(..reply.length as usize) else {
        return Err("Invalid CEC active source report".into());
    };
    let sender = header >> 4;
    if reply.rx_status != RX_OK || header & 0x0f != BROADCAST || *opcode != ACTIVE_SOURCE || sender == initiator {
        return Err("Invalid CEC active source report".into());
    }
    let route = physical_address(u16::from_be_bytes([*high, *low]))
        .ok_or("Invalid CEC active source physical address")?;
    Ok(((sender != BROADCAST).then_some(sender), route))
}

pub fn run(action: Action, path: &Path) -> Result<Value, String> {
    if !device_path(path) {
        return Err("Choose a Linux CEC adapter as /dev/cecN".into());
    }
    let device = OpenOptions::new().read(true).write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
        .map_err(|err| format!("Cannot open CEC adapter: {err}"))?;
    if !device.metadata().is_ok_and(|metadata| metadata.file_type().is_char_device()) {
        return Err("The requested path is not a CEC character device".into());
    }
    let mut caps = Caps::default();
    let mut address = 0u16;
    let mut logical = LogicalAddresses::default();
    ioctl(&device, GET_CAPS, &mut caps)
        .and_then(|()| ioctl(&device, GET_PHYSICAL_ADDRESS, &mut address))
        .and_then(|()| ioctl(&device, GET_LOGICAL_ADDRESSES, &mut logical))
        .map_err(|err| format!("Cannot read CEC adapter state: {err}"))?;
    let physical = physical_address(address);
    let initiator = playback_address(logical.mask);
    let can_transmit = caps.capabilities & CAP_TRANSMIT != 0;
    if matches!(action, Action::Status) {
        let address = physical.map(format_route);
        return Ok(json!({"schema":"org.uke.control.cec.v1","adapter":path,
            "physical_address":address,"playback_address":initiator,"transmit":can_transmit,
            "needs_hotplug":caps.capabilities & CAP_NEEDS_HPD != 0,
            "remote_input_enabled":caps.capabilities & CAP_RC != 0 && logical.flags & FLAG_ALLOW_RC != 0}));
    }
    let initiator = initiator.ok_or("Configure a playback logical address in the existing CEC session")?;
    if !can_transmit || !physical.is_some_and(|parts| parts[0] != 0) {
        return Err("The CEC adapter needs a connected HDMI sink and a valid playback route".into());
    }
    let reply = transmit(&device, message(action, initiator, address))?;
    match (action, reply) {
        (Action::PowerStatus, Some(reply)) => {
            let power = tv_power_status(&reply, initiator)?;
            Ok(json!({"schema":"org.uke.control.cec.power-status.v1","adapter":path,"power_status":power}))
        }
        (Action::TvName, Some(reply)) => {
            let name = tv_name(&reply, initiator)?;
            Ok(json!({"schema":"org.uke.control.cec.tv-name.v1","adapter":path,"tv_name":name}))
        }
        (Action::AudioStatus, Some(reply)) => {
            let (muted, volume) = audio_status(&reply, initiator)?;
            Ok(json!({"schema":"org.uke.control.cec.audio-status.v1","adapter":path,
                "muted":muted,"volume_percent":volume}))
        }
        (Action::SourceStatus, Some(reply)) => {
            let (sender, route) = source_status(&reply, initiator)?;
            Ok(json!({"schema":"org.uke.control.cec.source-status.v1","adapter":path,
                "logical_address":sender,"physical_address":format_route(route)}))
        }
        (Action::Wake | Action::ActiveSource | Action::Standby, None) => {
            Ok(json!({"schema":"org.uke.control.cec.transmit.v1","adapter":path,"transmitted":true}))
        }
        _ => Err("Unexpected CEC transmission result".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_playback_routes_and_refuses_invalid_addresses() {
        assert_eq!(physical_address(0x2310), Some([2, 3, 1, 0]));
        assert_eq!(physical_address(0x2001), None);
        assert_eq!(physical_address(0xffff), None);
        assert_eq!(playback_address(1 | (1 << 8)), Some(8));
        assert_eq!(playback_address(1 | (1 << 15)), None);
        assert!(device_path(Path::new("/dev/cec0")));
        for wrong in ["/dev/cec", "/dev/cec+0", "/dev/cec0/../cec1", "/tmp/cec0"] {
            assert!(!device_path(Path::new(wrong)));
        }
    }

    #[test]
    fn encodes_the_named_consumer_actions() {
        let wake = message(Action::Wake, 4, 0x2310);
        assert_eq!((&wake.message[..2], wake.length), (&[0x40, 0x04][..], 2));
        let standby = message(Action::Standby, 8, 0x2310);
        assert_eq!((&standby.message[..2], standby.length), (&[0x80, 0x36][..], 2));
        let active = message(Action::ActiveSource, 11, 0x2310);
        assert_eq!((&active.message[..4], active.length), (&[0xbf, 0x82, 0x23, 0x10][..], 4));
        let power = message(Action::PowerStatus, 4, 0x2310);
        assert_eq!((&power.message[..2], power.length), (&[0x40, 0x8f][..], 2));
        assert_eq!((power.reply, power.timeout_ms), (0x90, 1000));
        let name = message(Action::TvName, 8, 0x2310);
        assert_eq!((&name.message[..2], name.length), (&[0x80, 0x46][..], 2));
        assert_eq!((name.reply, name.timeout_ms), (0x47, 1000));
        let audio = message(Action::parse("audio-status").unwrap(), 8, 0x2310);
        assert_eq!((&audio.message[..2], audio.length), (&[0x85, 0x71][..], 2));
        assert_eq!((audio.reply, audio.timeout_ms), (0x7a, 1000));
        let source = message(Action::parse("source-status").unwrap(), 8, 0x2310);
        assert_eq!((&source.message[..2], source.length), (&[0x8f, 0x85][..], 2));
        assert_eq!((source.reply, source.timeout_ms), (0x82, 1000));
        assert!(Action::parse("raw").is_none());
    }

    #[test]
    fn accepts_broadcast_source_reports_with_valid_routing_paths() {
        let mut reply = Message { length: 4, rx_status: RX_OK, ..Message::default() };
        for (header, encoded, logical, route) in [
            (0x8f, 0x2310u16, Some(8), [2, 3, 1, 0]),
            (0x0f, 0x0000, Some(0), [0, 0, 0, 0]),
            (0xff, 0x1000, None, [1, 0, 0, 0]),
        ] {
            let [high, low] = encoded.to_be_bytes();
            reply.message[..4].copy_from_slice(&[header, ACTIVE_SOURCE, high, low]);
            assert_eq!(source_status(&reply, 4), Ok((logical, route)));
        }
    }

    #[test]
    fn rejects_invalid_addressing_and_incomplete_source_requests() {
        let mut reply = Message { length: 4, rx_status: RX_OK, ..Message::default() };
        reply.message[..4].copy_from_slice(&[0x8f, ACTIVE_SOURCE, 0x23, 0x10]);
        for length in [0, 3, 5, 17, u32::MAX] {
            reply.length = length;
            assert!(source_status(&reply, 4).is_err());
        }
        reply.length = 4;
        for status in [0, RX_TIMEOUT, RX_ABORTED, RX_FEATURE_ABORT] {
            reply.rx_status = status;
            assert!(source_status(&reply, 4).is_err());
        }
        reply.rx_status = RX_OK;
        for header in [0x84, 0x4f] {
            reply.message[0] = header;
            assert!(source_status(&reply, 4).is_err());
        }
        reply.message[0] = 0x8f;
        reply.message[1] = REQUEST_ACTIVE_SOURCE;
        assert!(source_status(&reply, 4).is_err());
        reply.message[1] = ACTIVE_SOURCE;
        for address in [[0x20, 1], [0xff, 0xff]] {
            reply.message[2..4].copy_from_slice(&address);
            assert!(source_status(&reply, 4).is_err());
        }
    }

    #[test]
    fn reads_only_printable_directed_tv_names() {
        let mut reply = Message { length: 16, rx_status: RX_OK, ..Message::default() };
        reply.message[..2].copy_from_slice(&[0x08, 0x47]);
        reply.message[2..].copy_from_slice(b"Conference TV!");
        assert_eq!(tv_name(&reply, 8).unwrap(), "Conference TV!");
        assert!(tv_name(&reply, 4).is_err());
        for status in [RX_TIMEOUT, RX_FEATURE_ABORT, RX_ABORTED] {
            reply.rx_status = status;
            assert!(tv_name(&reply, 8).is_err());
        }
        reply.rx_status = RX_OK;
        for length in [0, 2, 17, u32::MAX] {
            reply.length = length;
            assert!(tv_name(&reply, 8).is_err());
        }
        reply.length = 3;
        for byte in [0, b' ', 0x1b, 0x7f, 0x80] {
            reply.message[2] = byte;
            assert!(tv_name(&reply, 8).is_err());
        }
    }

    #[test]
    fn reads_only_valid_power_reports_addressed_to_the_initiator() {
        let mut reply = Message { length: 3, rx_status: RX_OK, ..Message::default() };
        reply.message[..3].copy_from_slice(&[0x04, 0x90, 0]);
        for (code, state) in ["on", "standby", "transition-to-on", "transition-to-standby"].into_iter().enumerate() {
            reply.message[2] = code as u8;
            assert_eq!(tv_power_status(&reply, 4).unwrap(), state);
        }
        reply.message[2] = 4;
        assert!(tv_power_status(&reply, 4).is_err());
        reply.message[2] = 0;
        for header in [0x0f, 0x05, 0x54] {
            reply.message[0] = header;
            assert!(tv_power_status(&reply, 4).is_err());
        }
        reply.message[0] = 0x04;
        reply.length = 2;
        assert!(tv_power_status(&reply, 4).is_err());
        reply.length = 3;
        reply.message[1] = 0x91;
        assert!(tv_power_status(&reply, 4).is_err());
        reply.message[1] = 0x90;
        for status in [RX_TIMEOUT, RX_ABORTED, RX_OK | RX_FEATURE_ABORT] {
            reply.rx_status = status;
            assert!(tv_power_status(&reply, 4).is_err());
        }
    }

    #[test]
    fn decodes_only_directed_audio_reports_and_preserves_unknown_volume() {
        let mut reply = Message { length: 3, rx_status: RX_OK, ..Message::default() };
        reply.message[..3].copy_from_slice(&[0x58, REPORT_AUDIO_STATUS, 0]);
        for (byte, value) in [
            (0, (false, Some(0))),
            (0x80 | 42, (true, Some(42))),
            (100, (false, Some(100))),
            (0xff, (true, None)),
            (0x7f, (false, None)),
        ] {
            reply.message[2] = byte;
            assert_eq!(audio_status(&reply, 8).unwrap(), value);
        }
        for value in 101..=126 {
            reply.message[2] = value;
            assert!(audio_status(&reply, 8).is_err());
        }
        reply.message[2] = 42;
        for header in [0x08, 0x54, 0x5f] {
            reply.message[0] = header;
            assert!(audio_status(&reply, 8).is_err());
        }
        reply.message[0] = 0x58;
        for length in [2, 4, 17] {
            reply.length = length;
            assert!(audio_status(&reply, 8).is_err());
        }
        reply.length = 3;
        reply.message[1] = GIVE_AUDIO_STATUS;
        assert!(audio_status(&reply, 8).is_err());
        reply.message[1] = REPORT_AUDIO_STATUS;
        for status in [RX_TIMEOUT, RX_ABORTED, RX_OK | RX_FEATURE_ABORT] {
            reply.rx_status = status;
            assert!(audio_status(&reply, 8).is_err());
        }
    }
}
