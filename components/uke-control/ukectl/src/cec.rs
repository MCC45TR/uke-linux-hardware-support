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

#[derive(Clone, Copy)]
pub enum Action {
    Status,
    PowerStatus,
    Wake,
    ActiveSource,
    Standby,
}

impl Action {
    pub fn parse(operation: &str) -> Option<Self> {
        match operation {
            "status" => Some(Self::Status),
            "power-status" => Some(Self::PowerStatus),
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
        Action::ActiveSource => {
            packet.message[0] |= 0x0f;
            packet.message[2..4].copy_from_slice(&address.to_be_bytes());
            packet.length = 4;
            0x82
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

fn tv_power_status(reply: &Message, initiator: u8) -> Result<&'static str, String> {
    if reply.rx_status & RX_TIMEOUT != 0 {
        return Err("The TV did not reply to the CEC power status request".into());
    }
    if reply.rx_status & RX_ABORTED != 0 {
        return Err("The CEC power status request was interrupted by an adapter change".into());
    }
    if reply.rx_status & RX_FEATURE_ABORT != 0 {
        return Err("The TV rejected the CEC power status request".into());
    }
    if reply.rx_status != RX_OK || reply.length != 3
        || reply.message[0] != initiator || reply.message[1] != REPORT_POWER_STATUS
    {
        return Err("The TV did not send a valid directed CEC power status report".into());
    }
    match reply.message[2] {
        0 => Ok("on"),
        1 => Ok("standby"),
        2 => Ok("transition-to-on"),
        3 => Ok("transition-to-standby"),
        _ => Err("The TV sent an unknown CEC power status".into()),
    }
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
        let address = physical.map(|[a, b, c, d]| format!("{a:x}.{b:x}.{c:x}.{d:x}"));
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
    if let Some(reply) = reply {
        let power = tv_power_status(&reply, initiator)?;
        return Ok(json!({"schema":"org.uke.control.cec.power-status.v1","adapter":path,"power_status":power}));
    }
    Ok(json!({"schema":"org.uke.control.cec.transmit.v1","adapter":path,"transmitted":true}))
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
        assert!(Action::parse("raw").is_none());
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
}
