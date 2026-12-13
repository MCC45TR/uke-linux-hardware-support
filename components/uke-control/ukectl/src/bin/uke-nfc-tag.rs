// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::process::ExitCode;

const MAX_TRANSFER: usize = 256;
const TYPE2: u32 = 1;
const MEMORY_READ: u32 = 1 << 1;
const RF_EVENTS: u32 = 1 << 2;
const WAKEUP: u32 = 1 << 3;
const USAGE: &str = "Usage: uke-nfc-tag info|events|read ADDRESS LENGTH|ndef ADDRESS LENGTH|wait [SECONDS]|--help";
const HELP: &str = "Usage: uke-nfc-tag info|events|read ADDRESS LENGTH|ndef ADDRESS LENGTH|wait [SECONDS]\n\
    Read-only FM19511 Type 2 tag client; no reader, memory writer or card emulation.\n\
    Read: unsigned decimal/hex address and 1..256 bytes, without address wrap.\n\
    NDEF: parse Type 2 TLVs from an explicit, bounded memory range. URI records are reported as JSON.\n\
    Wait: 1..60 seconds, default 10; exit 3 on timeout. Events are raw notifications.\n\
    Requires the matching kernel ABI and local-session access to /dev/fm-ntag.";

#[repr(C)]
#[derive(Default)]
struct Info { abi_version: u32, capabilities: u32, max_transfer: u32, reserved: [u32; 5] }

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
struct Events {
    irq_sequence: u64, status_sequence: u64, error: i32,
    main_irq: u8, fifo_irq: u8, aux_irq: u8, pending: u8, reserved: [u32; 2],
}

#[repr(C)]
struct Memory { address: u16, length: u16, reserved: u32, data: [u8; MAX_TRANSFER] }

const _: () = {
    assert!(std::mem::size_of::<Info>() == 32);
    assert!(std::mem::size_of::<Events>() == 32 && std::mem::offset_of!(Events, error) == 16);
    assert!(std::mem::size_of::<Memory>() == 264 && std::mem::offset_of!(Memory, data) == 8);
};

// These are the three requests from the pinned FM19511 UAPI header.
const IOC_INFO: libc::c_ulong = 0x8020_4670;
const IOC_EVENTS: libc::c_ulong = 0x8020_4671;
const IOC_READ_MEMORY: libc::c_ulong = 0xc108_4672;

#[derive(Debug)]
enum Error { Usage(&'static str), Failure(&'static str), Io(&'static str, io::Error) }

impl fmt::Display for Error {
    fn fmt(&self, writer: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(text) | Self::Failure(text) => writer.write_str(text),
            Self::Io(context, error) => write!(writer, "{context}: {error}"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Command { Help, Info, Events, Read(u16, u16), Ndef(u16, u16), Wait(i32) }

fn number(value: &OsStr, maximum: u32) -> Result<u32, Error> {
    const INVALID: Error = Error::Usage("Expected a bounded unsigned decimal or hexadecimal number");
    let text = value.to_str().ok_or(INVALID)?;
    let hex = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"));
    let (digits, base) = hex.map_or((text, 10), |digits| (digits, 16));
    if digits.is_empty() || !digits.bytes().all(|byte| {
        if base == 16 { byte.is_ascii_hexdigit() } else { byte.is_ascii_digit() }
    }) { return Err(INVALID); }
    u32::from_str_radix(digits, base).ok().filter(|&parsed| parsed <= maximum).ok_or(INVALID)
}

fn check_read(address: u32, length: u32, maximum: u32) -> Result<(), Error> {
    if address > u32::from(u16::MAX) || length == 0 || length > maximum || length > MAX_TRANSFER as u32
        || address + length > 0x1_0000
    {
        return Err(Error::Usage("Read requires a 16-bit address and 1..256 bytes without address wrap"));
    }
    Ok(())
}

fn parse(args: &[OsString]) -> Result<Command, Error> {
    match args {
        [word] if word == "--help" => Ok(Command::Help),
        [word] if word == "info" => Ok(Command::Info),
        [word] if word == "events" => Ok(Command::Events),
        [word] if word == "wait" => Ok(Command::Wait(10_000)),
        [word, time] if word == "wait" => {
            let seconds = number(time, 60)?;
            if seconds == 0 { return Err(Error::Usage("Wait duration must be 1..60 seconds")); }
            Ok(Command::Wait(seconds as i32 * 1000))
        }
        [word, address, length] if word == "read" || word == "ndef" => {
            let address = number(address, u16::MAX.into())?;
            let length = number(length, MAX_TRANSFER as u32)?;
            check_read(address, length, MAX_TRANSFER as u32)?;
            if word == "ndef" { Ok(Command::Ndef(address as u16, length as u16)) }
            else { Ok(Command::Read(address as u16, length as u16)) }
        }
        _ => Err(Error::Usage(USAGE)),
    }
}

trait Device {
    fn info(&mut self) -> Result<Info, Error>;
    fn events(&mut self) -> Result<Events, Error>;
    fn read_memory(&mut self, memory: &mut Memory) -> Result<(), Error>;
    fn poll(&mut self, timeout_ms: i32) -> Result<libc::c_short, Error>;
}

struct Native(File);

impl Native {
    fn open() -> Result<Self, Error> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open("/dev/fm-ntag").map_err(|error| Error::Io("Cannot open the NFC tag", error))?;
        let inaccessible = |error| Error::Io("NFC path is not an accessible character device", error);
        if !file.metadata().map_err(inaccessible)?.file_type().is_char_device() {
            return Err(inaccessible(io::Error::from_raw_os_error(libc::ENODEV)));
        }
        Ok(Self(file))
    }

    // The only call sites use the bound UAPI type for their ABI1 request.
    fn request<T>(&self, command: libc::c_ulong, output: &mut T) -> Result<(), Error> {
        let status = unsafe { libc::ioctl(self.0.as_raw_fd(), command, output as *mut T) };
        match status {
            0 => Ok(()),
            status if status < 0 => Err(Error::Io("NFC request failed", io::Error::last_os_error())),
            _ => Err(Error::Failure("Unexpected NFC ioctl result")),
        }
    }
}

impl Device for Native {
    fn info(&mut self) -> Result<Info, Error> {
        let mut info = Info::default();
        self.request(IOC_INFO, &mut info)?;
        Ok(info)
    }

    fn events(&mut self) -> Result<Events, Error> {
        let mut events = Events::default();
        self.request(IOC_EVENTS, &mut events)?;
        Ok(events)
    }

    fn read_memory(&mut self, memory: &mut Memory) -> Result<(), Error> { self.request(IOC_READ_MEMORY, memory) }

    fn poll(&mut self, timeout_ms: i32) -> Result<libc::c_short, Error> {
        let mut item = libc::pollfd { fd: self.0.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut item, 1, timeout_ms) } < 0 {
            return Err(Error::Io("NFC wait interrupted or failed", io::Error::last_os_error()));
        }
        Ok(item.revents)
    }
}

struct Tag<D> { device: D, info: Info }

impl<D: Device> Tag<D> {
    fn new(mut device: D) -> Result<Self, Error> {
        let info = match device.info() {
            Err(Error::Io(_, error)) if error.raw_os_error() == Some(libc::ENOTTY) =>
                return Err(Error::Failure("The running kernel lacks FM19511 ABI1; update and boot the matching Uke kernel")),
            result => result?,
        };
        if info.abi_version != 1 || info.capabilities & TYPE2 == 0
            || !(1..=MAX_TRANSFER as u32).contains(&info.max_transfer) || info.reserved != [0; 5]
        {
            return Err(Error::Failure("Unsupported or malformed FM19511 ABI information"));
        }
        Ok(Self { device, info })
    }

    fn read(&mut self, address: u16, length: u16) -> Result<Memory, Error> {
        check_read(address.into(), length.into(), self.info.max_transfer)?;
        if self.info.capabilities & MEMORY_READ == 0 {
            return Err(Error::Failure("This tag provider does not expose memory reads"));
        }
        let mut data = Memory { address, length, reserved: 0, data: [0; MAX_TRANSFER] };
        self.device.read_memory(&mut data)?;
        if data.address != address || data.length != length || data.reserved != 0
            || data.data[usize::from(length)..].iter().any(|&byte| byte != 0)
        {
            return Err(Error::Failure("Malformed FM19511 memory response"));
        }
        Ok(data)
    }

    fn events(&mut self) -> Result<Events, Error> {
        if self.info.capabilities & RF_EVENTS == 0 {
            return Err(Error::Failure("This tag provider does not expose RF notifications"));
        }
        let events = self.device.events()?;
        if events.pending > 1 || events.error > 0 || events.reserved != [0; 2] {
            return Err(Error::Failure("Malformed FM19511 event response"));
        }
        Ok(events)
    }

    fn wait(&mut self, timeout_ms: i32) -> Result<Option<Events>, Error> {
        if !(1..=60_000).contains(&timeout_ms) {
            return Err(Error::Usage("Wait duration must be 1..60000 milliseconds"));
        }
        let current = self.events()?;
        if current.pending != 0 || current.error != 0 { return Ok(Some(current)); }
        let result = self.device.poll(timeout_ms)?;
        if result == 0 { return Ok(None); }
        if result & libc::POLLNVAL != 0 {
            return Err(Error::Io("NFC descriptor is invalid", io::Error::from_raw_os_error(libc::EBADF)));
        }
        if result & libc::POLLHUP != 0 {
            return Err(Error::Io("NFC tag was removed", io::Error::from_raw_os_error(libc::ENODEV)));
        }
        if result & (libc::POLLIN | libc::POLLRDNORM | libc::POLLERR) == 0 {
            return Err(Error::Failure("Unexpected NFC poll result"));
        }
        self.events().map(Some)
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes { let _ = write!(output, "{byte:02x}"); }
    output
}


fn ndef_records(memory: &[u8]) -> Result<Vec<Value>, Error> {
    let invalid = || Error::Failure("Invalid or unsupported Type 2 NDEF data");
    let mut tlv = memory;
    let message = loop {
        let (&tag, rest) = tlv.split_first().ok_or_else(invalid)?;
        tlv = rest;
        if tag == 0 { continue; }
        if tag == 0xfe { return Err(Error::Failure("No NDEF message in the selected range")); }
        let (&first, rest) = tlv.split_first().ok_or_else(invalid)?;
        let (length, rest) = if first == 0xff {
            let length = rest.get(..2).ok_or_else(invalid)?;
            (usize::from(u16::from_be_bytes([length[0], length[1]])), &rest[2..])
        } else {
            (usize::from(first), rest)
        };
        let (value, rest) = rest.split_at_checked(length).ok_or_else(invalid)?;
        if tag == 0x03 { break value; }
        tlv = rest;
    };
    let mut records = Vec::new();
    let mut cursor = message;
    loop {
        let (&flags, rest) = cursor.split_first().ok_or_else(invalid)?;
        cursor = rest;
        let first = flags & 0x80 != 0;
        let last = flags & 0x40 != 0;
        // Accept complete, non-chunked NFC Forum well-known records only.
        if first != records.is_empty() || flags & 0x28 != 0 || flags & 7 != 1 {
            return Err(invalid());
        }
        let (&type_len, rest) = cursor.split_first().ok_or_else(invalid)?;
        cursor = rest;
        let payload_len = if flags & 0x10 != 0 {
            let (&length, rest) = cursor.split_first().ok_or_else(invalid)?;
            cursor = rest;
            usize::from(length)
        } else {
            let (length, rest) = cursor.split_at_checked(4).ok_or_else(invalid)?;
            cursor = rest;
            u32::from_be_bytes(length.try_into().map_err(|_| invalid())?) as usize
        };
        let (kind, rest) = cursor.split_at_checked(usize::from(type_len)).ok_or_else(invalid)?;
        let (payload, rest) = rest.split_at_checked(payload_len).ok_or_else(invalid)?;
        cursor = rest;
        let text = |bytes: &[u8]| -> Result<String, Error> {
            let value = std::str::from_utf8(bytes).map_err(|_| invalid())?;
            if value.chars().any(|character| {
                character.is_control() || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            }) {
                return Err(invalid());
            }
            Ok(value.to_owned())
        };
        let (&prefix, payload) = payload.split_first().ok_or_else(invalid)?;
        let record = match kind {
            b"T" if prefix & 0xc0 == 0 => {
                let (language, value) = payload.split_at_checked(usize::from(prefix)).ok_or_else(invalid)?;
                if !language.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-') {
                    return Err(invalid());
                }
                json!({"type":"text","language":text(language)?,"text":text(value)?})
            }
            b"U" => {
                let scheme = match prefix {
                    0 => "", 1 => "http://www.", 2 => "https://www.", 3 => "http://", 4 => "https://",
                    5 => "tel:", 6 => "mailto:", _ => return Err(invalid()),
                };
                json!({"type":"uri","uri":format!("{scheme}{}",text(payload)?)})
            }
            _ => return Err(invalid()),
        };
        records.push(record);
        if last {
            return if cursor.is_empty() { Ok(records) } else { Err(invalid()) };
        }
        if records.len() >= 16 { return Err(invalid()); }
    }
}
fn event_report(events: Events) -> (Value, u8) {
    (json!({
        "irq_sequence": events.irq_sequence, "status_sequence": events.status_sequence,
        "pending": events.pending != 0, "error": events.error,
        "raw_irq_hex": hex(&[events.main_irq, events.fifo_irq, events.aux_irq]),
    }), u8::from(events.error != 0))
}

fn report<D: Device>(tag: &mut Tag<D>, command: Command) -> Result<(Value, u8), Error> {
    match command {
        Command::Info => {
            let info = &tag.info;
            Ok((json!({
                "role": "type2-tag", "abi_version": info.abi_version, "max_transfer": info.max_transfer,
                "memory_read": info.capabilities & MEMORY_READ != 0,
                "rf_notifications": info.capabilities & RF_EVENTS != 0,
                "wake_capable": info.capabilities & WAKEUP != 0, "memory_write": false, "reader": false,
            }), 0))
        }
        Command::Read(address, length) => {
            let memory = tag.read(address, length)?;
            Ok((json!({ "address": memory.address, "length": memory.length,
                "data_hex": hex(&memory.data[..usize::from(length)]) }), 0))
        }
        Command::Ndef(address, length) => {
            let memory = tag.read(address, length)?;
            let records = ndef_records(&memory.data[..usize::from(length)])?;
            Ok((json!({"records":records}), 0))
        }
        Command::Events => tag.events().map(event_report),
        Command::Wait(timeout) => Ok(tag.wait(timeout)?.map_or((json!({ "timeout": true }), 3), event_report)),
        Command::Help => unreachable!("Help is handled before the device is opened"),
    }
}

fn execute() -> Result<u8, Error> {
    let command = parse(&std::env::args_os().skip(1).collect::<Vec<_>>())?;
    if command == Command::Help {
        println!("{HELP}");
        return Ok(0);
    }
    let (value, code) = report(&mut Tag::new(Native::open()?)?, command)?;
    writeln!(io::stdout().lock(), "{value}").map_err(|error| Error::Io("Cannot write NFC report", error))?;
    Ok(code)
}

fn main() -> ExitCode {
    match execute() {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(if matches!(error, Error::Usage(_)) { 2 } else { 1 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_bounded_type2_ndef_without_opening_uris() {
        let text = [0x03, 9, 0xd1, 1, 5, b'T', 2, b't', b'r', b'o', b'k', 0xfe];
        assert_eq!(ndef_records(&text).unwrap()[0], json!({"type":"text","language":"tr","text":"ok"}));
        let uri = [0x03, 8, 0xd1, 1, 4, b'U', 4, b'u', b'k', b'e'];
        assert_eq!(ndef_records(&uri).unwrap()[0], json!({"type":"uri","uri":"https://uke"}));
        assert!(ndef_records(&uri[..uri.len()-1]).is_err());
        assert!(ndef_records(&[0xfe]).is_err());
        let mut chunk = uri;
        chunk[2] |= 0x20;
        assert!(ndef_records(&chunk).is_err());
    }

    struct Fake {
        info: Info,
        info_error: Option<i32>,
        event: Events,
        readiness: libc::c_short,
        poll_error: Option<i32>,
        read_error: Option<i32>,
        corrupt: u8,
        reads: usize,
        event_reads: usize,
        polls: usize,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                info: Info { abi_version: 1, capabilities: TYPE2 | MEMORY_READ | RF_EVENTS,
                    max_transfer: 256, reserved: [0; 5] },
                info_error: None, event: Events::default(), readiness: 0, poll_error: None,
                read_error: None, corrupt: 0, reads: 0, event_reads: 0, polls: 0,
            }
        }
    }

    impl Device for Fake {
        fn info(&mut self) -> Result<Info, Error> {
            if let Some(code) = self.info_error {
                return Err(Error::Io("info", io::Error::from_raw_os_error(code)));
            }
            Ok(std::mem::take(&mut self.info))
        }

        fn events(&mut self) -> Result<Events, Error> {
            self.event_reads += 1;
            Ok(self.event)
        }

        fn read_memory(&mut self, memory: &mut Memory) -> Result<(), Error> {
            self.reads += 1;
            assert_eq!(memory.reserved, 0);
            assert_eq!(memory.data, [0; 256]);
            if let Some(code) = self.read_error {
                return Err(Error::Io("read", io::Error::from_raw_os_error(code)));
            }
            for (index, byte) in memory.data[..usize::from(memory.length)].iter_mut().enumerate() {
                *byte = index as u8;
            }
            match self.corrupt {
                1 => memory.address ^= 1,
                2 => memory.length -= 1,
                3 => memory.reserved = 1,
                4 => memory.data[usize::from(memory.length)] = 1,
                _ => (),
            }
            Ok(())
        }

        fn poll(&mut self, timeout_ms: i32) -> Result<libc::c_short, Error> {
            assert_eq!(timeout_ms, 10);
            self.polls += 1;
            if let Some(code) = self.poll_error {
                return Err(Error::Io("poll", io::Error::from_raw_os_error(code)));
            }
            if self.readiness & libc::POLLIN != 0 { self.event.pending = 1; }
            if self.readiness & libc::POLLERR != 0 { self.event.error = -libc::EREMOTEIO; }
            Ok(self.readiness)
        }
    }

    #[test]
    fn arguments_refuse_invalid_reads_before_opening_a_device() {
        let parse_words = |words: &[&str]| parse(&words.iter().copied().map(OsString::from).collect::<Vec<_>>());
        assert_eq!(parse_words(&["read", "0xffff", "1"]).unwrap(), Command::Read(u16::MAX, 1));
        assert_eq!(parse_words(&["wait", "0X3c"]).unwrap(), Command::Wait(60_000));
        for args in [
            &["read", "0xffff", "2"][..], &["write", "0", "1"], &["read", "0", "0"],
            &["read", "+1", "1"], &["read", "", "1"], &["read", "0x", "1"],
            &["read", "65536", "1"], &["read", "0", "257"], &["read", "4294967296", "1"],
            &["wait", "0"], &["wait", "61"],
        ] {
            assert!(matches!(parse_words(args), Err(Error::Usage(_))), "{args:?}");
        }
    }

    #[test]
    fn admission_checks_abi_and_keeps_future_capability_bits() {
        for fault in 0..5 {
            let mut fake = Fake::default();
            match fault {
                0 => fake.info.abi_version = 2,
                1 => fake.info.capabilities &= !TYPE2,
                2 => fake.info.max_transfer = 0,
                3 => fake.info.max_transfer = 257,
                _ => fake.info.reserved[4] = 1,
            }
            assert!(Tag::new(fake).is_err());
        }
        let mut fake = Fake::default();
        fake.info_error = Some(libc::ENOTTY);
        assert!(matches!(Tag::new(fake), Err(Error::Failure(message)) if message.contains("lacks FM19511 ABI1")));
        let mut fake = Fake::default();
        fake.info.capabilities |= 1 << 31;
        let mut tag = Tag::new(fake).unwrap();
        let (value, status) = report(&mut tag, Command::Info).unwrap();
        assert_eq!(status, 0);
        assert_eq!(value["role"], "type2-tag");
        assert_eq!(value["memory_write"], false);
        assert_eq!(value["reader"], false);
    }

    #[test]
    fn memory_verifies_response_bounds_and_does_not_retry_errors() {
        let mut tag = Tag::new(Fake::default()).unwrap();
        let (value, status) = report(&mut tag, Command::Read(0xff00, 256)).unwrap();
        assert_eq!(status, 0);
        assert_eq!(value["data_hex"].as_str().unwrap().len(), 512);
        assert!(value["data_hex"].as_str().unwrap().ends_with("feff"));
        assert!(tag.read(0xffff, 2).is_err());
        assert!(tag.read(0, 0).is_err());
        assert_eq!(tag.device.reads, 1);
        for fault in 1..=4 {
            tag.device.corrupt = fault;
            assert!(tag.read(0, 8).is_err());
        }
        tag.device.corrupt = 0;
        for code in [libc::EHOSTDOWN, libc::ENODEV, libc::EACCES, libc::EINTR, libc::EREMOTEIO] {
            tag.device.read_error = Some(code);
            let before = tag.device.reads;
            assert!(tag.read(0, 1).is_err());
            assert_eq!(tag.device.reads, before + 1);
        }
        let mut fake = Fake::default();
        fake.info.max_transfer = 8;
        let mut tag = Tag::new(fake).unwrap();
        assert!(tag.read(0, 9).is_err());
        assert_eq!(tag.device.reads, 0);
    }

    #[test]
    fn events_keep_timeout_cached_pending_and_poll_refusals() {
        let mut tag = Tag::new(Fake::default()).unwrap();
        assert_eq!(report(&mut tag, Command::Wait(10)).unwrap(), (json!({"timeout": true}), 3));
        tag.device.event.pending = 1;
        assert_eq!(tag.wait(10).unwrap().unwrap().pending, 1);
        assert_eq!(tag.device.polls, 1);
        tag.device.event = Events::default();
        tag.device.readiness = libc::POLLIN;
        assert_eq!(tag.wait(10).unwrap().unwrap().pending, 1);
        assert_eq!(tag.device.polls, 2);
        tag.device.event = Events { main_irq: 0xab, fifo_irq: 0x01, aux_irq: 0xf0, ..Events::default() };
        tag.device.readiness = libc::POLLERR;
        let (value, status) = report(&mut tag, Command::Wait(10)).unwrap();
        assert_eq!(status, 1);
        assert_eq!(value["error"], -libc::EREMOTEIO);
        assert_eq!(value["raw_irq_hex"], "ab01f0");
        for flag in [libc::POLLHUP, libc::POLLNVAL, libc::POLLOUT] {
            tag.device.event = Events::default();
            tag.device.readiness = flag;
            assert!(tag.wait(10).is_err());
        }
        tag.device.poll_error = Some(libc::EINTR);
        let before = tag.device.polls;
        assert!(tag.wait(10).is_err());
        assert_eq!(tag.device.polls, before + 1);
        let before = tag.device.event_reads;
        assert!(tag.wait(0).is_err());
        assert!(tag.wait(60_001).is_err());
        assert_eq!(tag.device.event_reads, before);
        for event in [Events { pending: 2, ..Events::default() }, Events { error: 1, ..Events::default() },
            Events { reserved: [0, 1], ..Events::default() }]
        {
            tag.device.event = event;
            assert!(tag.events().is_err());
        }
        let mut fake = Fake::default();
        fake.info.capabilities &= !(MEMORY_READ | RF_EVENTS);
        let mut tag = Tag::new(fake).unwrap();
        assert!(tag.read(0, 1).is_err());
        assert!(tag.wait(10).is_err());
        assert_eq!((tag.device.reads, tag.device.event_reads, tag.device.polls), (0, 0, 0));
    }
}
