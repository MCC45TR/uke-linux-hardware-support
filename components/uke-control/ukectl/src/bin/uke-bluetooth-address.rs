// SPDX-License-Identifier: GPL-3.0-or-later
// Port of the Uke boot integration's Bluetooth factory address helper.

use std::fs::File;
use std::io::{self, Read};
use std::mem;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

#[path = "../factory_persist.rs"]
mod factory_persist;

use factory_persist::{open_child, open_factory, AdmissionError};
const BTPROTO_HCI: libc::c_int = 1;
const HCI_DEV_NONE: u16 = 0xffff;
const HCI_CHANNEL_CONTROL: u16 = 3;
const CONTROLLER: u16 = 0;
const READ_INFO: u16 = 0x0004;
const READ_CONFIG: u16 = 0x0037;
const SET_PUBLIC_ADDRESS: u16 = 0x0039;
const COMMAND_COMPLETE: u16 = 0x0001;
const COMMAND_STATUS: u16 = 0x0002;
const INDEX_ADDED: u16 = 0x0004;
const UNCONFIGURED_INDEX_ADDED: u16 = 0x001d;
const BUSY: u8 = 0x0a;
const INVALID_INDEX: u8 = 0x11;
const PUBLIC_ADDRESS_REQUIRED: u32 = 1 << 1;
const HEADER_BYTES: usize = 6;
const MAX_PACKET: usize = 4096;
const ADDRESS_BYTES: usize = 6;

type Failure = &'static str;
type Address = [u8; ADDRESS_BYTES];

#[repr(C)]
struct HciAddress {
    family: libc::sa_family_t,
    device: u16,
    channel: u16,
}

const _: () = {
    assert!(mem::size_of::<HciAddress>() == 6);
    assert!(mem::align_of::<HciAddress>() == 2);
    assert!(mem::offset_of!(HciAddress, device) == 2);
    assert!(mem::offset_of!(HciAddress, channel) == 4);
};

fn input_bytes(path: &Path, maximum: usize) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    File::open(path).map_err(|_| "Bluetooth factory input unavailable")?
        .take(maximum as u64 + 1).read_to_end(&mut bytes)
        .map_err(|_| "Bluetooth factory input read failed")?;
    if bytes.len() > maximum {
        return Err("Bluetooth factory input exceeds bounds");
    }
    Ok(bytes)
}

fn compatible(bytes: &[u8], expected: &[u8]) -> Result<bool, Failure> {
    if !bytes.is_empty() && !bytes.ends_with(b"\0") {
        return Err("Invalid Bluetooth device identity");
    }
    Ok(bytes.split(|&byte| byte == 0).any(|item| item == expected))
}

fn factory_record(root: &File, expected_device: u64) -> Result<Address, Failure> {
    const DEVICE: &str = "Factory Bluetooth record must remain on persist";
    let directory = open_child(root, c"bluetooth", libc::O_DIRECTORY)
        .map_err(|_| "Factory Bluetooth directory unavailable")?;
    let mut input = open_child(&directory, c".bt_nv.bin", libc::O_NONBLOCK)
        .map_err(|_| "Factory Bluetooth record unavailable")?;
    let record = input.metadata().map_err(|_| DEVICE)?;
    if root.metadata().map_err(|_| DEVICE)?.dev() != expected_device
        || directory.metadata().map_err(|_| DEVICE)?.dev() != expected_device
        || record.dev() != expected_device || !record.is_file() || record.len() != ADDRESS_BYTES as u64
    {
        return Err(DEVICE);
    }
    const LENGTH: &str = "Uke Bluetooth factory address must contain six bytes";
    let mut bytes = [0; ADDRESS_BYTES];
    input.read_exact(&mut bytes).map_err(|_| LENGTH)?;
    if input.read(&mut [0]).map_err(|_| LENGTH)? != 0 {
        return Err(LENGTH);
    }
    Ok(bytes)
}

fn factory_address(mut address: Address) -> Result<Address, Failure> {
    if address == [0; ADDRESS_BYTES] || address == [0xff; ADDRESS_BYTES] {
        return Err("Invalid factory Bluetooth address");
    }
    // bdaddr_t carries the least significant octet first.
    address.reverse();
    if address == [0xad, 0x5a, 0, 0, 0, 0] {
        return Err("Default Bluetooth address is not a factory identity");
    }
    Ok(address)
}

fn open_management_socket() -> Result<OwnedFd, Failure> {
    // This socket can only be created after the platform and read-only input pass admission.
    let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_RAW | libc::SOCK_CLOEXEC, BTPROTO_HCI) };
    if fd < 0 {
        return Err("Bluetooth management socket unavailable");
    }
    let socket = unsafe { OwnedFd::from_raw_fd(fd) };
    let address = HciAddress { family: libc::AF_BLUETOOTH as libc::sa_family_t,
        device: HCI_DEV_NONE, channel: HCI_CHANNEL_CONTROL };
    // HciAddress matches the three native shorts of sockaddr_hci.
    if unsafe { libc::bind(socket.as_raw_fd(), (&address as *const HciAddress).cast(),
                            mem::size_of_val(&address) as libc::socklen_t) } != 0 {
        return Err("Bluetooth management bind failed");
    }
    Ok(socket)
}

struct Packet {
    code: u16,
    index: u16,
    data: Vec<u8>,
}

impl Packet {
    fn decode(frame: &[u8]) -> Result<Self, Failure> {
        const INVALID: &str = "Invalid Bluetooth management packet";
        let [code_lo, code_hi, index_lo, index_hi, size_lo, size_hi, data @ ..] = frame else {
            return Err(INVALID);
        };
        if frame.len() > MAX_PACKET || usize::from(u16::from_le_bytes([*size_lo, *size_hi])) != data.len() {
            return Err(INVALID);
        }
        Ok(Self { code: u16::from_le_bytes([*code_lo, *code_hi]),
            index: u16::from_le_bytes([*index_lo, *index_hi]), data: data.into() })
    }

    fn indicates_ready(&self) -> bool {
        self.index == CONTROLLER && matches!(self.code, INDEX_ADDED | UNCONFIGURED_INDEX_ADDED)
    }
}

fn wait_ready(fd: RawFd, interest: libc::c_short, deadline: Instant) -> Result<(), Failure> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("Bluetooth controller readiness timed out");
        }
        let timeout = left.as_millis().max(1).min(libc::c_int::MAX as u128) as libc::c_int;
        let mut pending = libc::pollfd { fd, events: interest, revents: 0 };
        // The timeout is recalculated after an interruption.
        let result = unsafe { libc::poll(&mut pending, 1, timeout) };
        if result < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
            continue;
        }
        if result > 0 && pending.revents & interest != 0 {
            return Ok(());
        }
        return Err("Bluetooth management event unavailable");
    }
}

fn receive(fd: RawFd, deadline: Instant) -> Result<Packet, Failure> {
    let mut buffer = [0; MAX_PACKET];
    loop {
        wait_ready(fd, libc::POLLIN, deadline)?;
        // MSG_TRUNC exposes the full packet size even if the buffer is too short.
        let len = unsafe { libc::recv(fd, buffer.as_mut_ptr().cast(), buffer.len(),
                                      libc::MSG_TRUNC | libc::MSG_DONTWAIT) };
        if len < 0 && matches!(io::Error::last_os_error().kind(),
                               io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) {
            continue;
        }
        let frame = usize::try_from(len).ok().and_then(|size| buffer.get(..size))
            .ok_or("Invalid Bluetooth management packet")?;
        return Packet::decode(frame);
    }
}

fn frame(code: u16, index: u16, payload: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
    bytes.extend(code.to_le_bytes());
    bytes.extend(index.to_le_bytes());
    bytes.extend((payload.len() as u16).to_le_bytes());
    bytes.extend(payload);
    bytes
}

fn accepted_send(sent: isize, len: usize) -> bool {
    // Before HCI setup completes, Linux can return zero and deliver a Command Status event.
    sent == 0 || usize::try_from(sent) == Ok(len)
}

fn send_request(fd: RawFd, request: &[u8], deadline: Instant) -> Result<(), Failure> {
    loop {
        if Instant::now() >= deadline {
            return Err("Bluetooth controller readiness timed out");
        }
        // This single request is a complete management datagram.
        let sent = unsafe { libc::send(fd, request.as_ptr().cast(), request.len(),
                                       libc::MSG_NOSIGNAL | libc::MSG_DONTWAIT) };
        if sent >= 0 {
            return accepted_send(sent, request.len()).then_some(())
                .ok_or("Bluetooth management command failed");
        }
        match io::Error::last_os_error().kind() {
            io::ErrorKind::WouldBlock => wait_ready(fd, libc::POLLOUT, deadline)?,
            io::ErrorKind::Interrupted => continue,
            _ => return Err("Bluetooth management command failed"),
        }
    }
}

struct Reply {
    status: u8,
    data: Vec<u8>,
}

fn command(fd: RawFd, code: u16, payload: &[u8], deadline: Instant,
           index_changed: &mut bool) -> Result<Reply, Failure> {
    send_request(fd, &frame(code, CONTROLLER, payload), deadline)?;
    loop {
        let packet = receive(fd, deadline)?;
        *index_changed |= packet.indicates_ready();
        if packet.index != CONTROLLER || !matches!(packet.code, COMMAND_COMPLETE | COMMAND_STATUS) {
            continue;
        }
        let [lo, hi, status, data @ ..] = packet.data.as_slice() else {
            return Err("Truncated Bluetooth command response");
        };
        if u16::from_le_bytes([*lo, *hi]) == code {
            return Ok(Reply { status: *status, data: data.into() });
        }
    }
}

fn configure(fd: RawFd, address: &Address, deadline: Instant) -> Result<(), Failure> {
    loop {
        let mut index_changed = false;
        let config = command(fd, READ_CONFIG, &[], deadline, &mut index_changed)?;
        match config.status {
            0 => {
                let [_, _, _, _, _, _, a, b, c, d] = config.data.as_slice() else {
                    return Err("Invalid Bluetooth configuration information");
                };
                match u32::from_le_bytes([*a, *b, *c, *d]) {
                    PUBLIC_ADDRESS_REQUIRED => {
                        let reply = command(fd, SET_PUBLIC_ADDRESS, address, deadline, &mut index_changed)?;
                        return (reply.status == 0).then_some(())
                            .ok_or("Bluetooth factory address was refused");
                    }
                    0 => (),
                    _ => return Err("Bluetooth controller has unexpected configuration requirements"),
                }
            }
            BUSY | INVALID_INDEX => (),
            _ => return Err("Bluetooth configuration query failed"),
        }
        let info = command(fd, READ_INFO, &[], deadline, &mut index_changed)?;
        match info.status {
            0 => return info.data.starts_with(address).then_some(())
                .ok_or("Configured Bluetooth address differs from factory input"),
            BUSY | INVALID_INDEX => (),
            _ => return Err("Bluetooth information query failed"),
        }
        if !index_changed {
            while !receive(fd, deadline)?.indicates_ready() {}
        }
    }
}

fn run() -> Result<(), Failure> {
    let board = input_bytes(Path::new("/sys/firmware/devicetree/base/compatible"), 4096)?;
    let controller = Path::new("/sys/class/bluetooth/hci0/device/of_node/compatible");
    if !compatible(&board, b"xiaomi,uke")?
        || !compatible(&input_bytes(controller, 4096)?, b"xiaomi,uke-wcn6750-bt")?
    {
        return Err("Factory Bluetooth setup is restricted to the exact Uke controller");
    }
    const MOUNT: &str = "Factory persist must be the physical partition mounted read-only, nodev, nosuid and noexec";
    let (root, device) = open_factory().map_err(|error| match error {
        AdmissionError::Open => "Factory persist directory unavailable",
        AdmissionError::Device | AdmissionError::Flags => MOUNT,
    })?;
    let address = factory_address(factory_record(&root, device)?)?;
    let socket = open_management_socket()?;
    configure(socket.as_raw_fd(), &address, Instant::now() + Duration::from_secs(30))?;
    println!("Uke Bluetooth factory address admitted");
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use factory_persist::{matches_partition, open_directory, protected_flags, PROTECTED_MOUNT};
    use std::ffi::{CStr, CString, OsStr};
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    const FACTORY: Address = [0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc];
    const BLUEZ: Address = [0xbc, 0x9a, 0x78, 0x56, 0x34, 0x12];
    const MISSING_ADDRESS: [u8; 10] = [1, 0, 2, 0, 0, 0, 2, 0, 0, 0];

    struct Pair(OwnedFd, OwnedFd);

    impl Pair {
        fn new() -> Self {
            let mut fds = [-1; 2];
            // This transport is isolated within the test process.
            assert_eq!(unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                                                 0, fds.as_mut_ptr()) }, 0);
            unsafe { Self(OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
        }

        fn event(&self, event: u16, index: u16, data: &[u8]) {
            send_request(self.1.as_raw_fd(), &frame(event, index, data), deadline()).unwrap();
        }

        fn reply(&self, event: u16, index: u16, code: u16, status: u8, data: &[u8]) {
            let mut reply = code.to_le_bytes().to_vec();
            reply.push(status);
            reply.extend(data);
            self.event(event, index, &reply);
        }

        fn configure(&self) -> Result<(), Failure> {
            configure(self.0.as_raw_fd(), &BLUEZ, deadline())
        }

        fn assert_requests(&self, requests: &[(u16, &[u8])]) {
            for (code, payload) in requests {
                let request = receive(self.1.as_raw_fd(), deadline()).unwrap();
                assert_eq!(request.code, *code);
                assert_eq!(request.index, CONTROLLER);
                assert_eq!(request.data.as_slice(), *payload);
            }
            let mut pending = libc::pollfd { fd: self.1.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            assert_eq!(unsafe { libc::poll(&mut pending, 1, 0) }, 0);
        }
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(2)
    }

    #[test]
    fn parses_exact_identity_and_protected_mount() {
        assert_eq!(factory_address(FACTORY), Ok(BLUEZ));
        for invalid in [[0; 6], [0xff; 6], [0, 0, 0, 0, 0x5a, 0xad]] {
            assert!(factory_address(invalid).is_err());
        }
        assert_eq!(compatible(b"x\0xiaomi,uke\0", b"xiaomi,uke"), Ok(true));
        assert_eq!(compatible(b"xiaomi,ukex\0", b"xiaomi,uke"), Ok(false));
        assert!(compatible(b"xiaomi,uke\0truncated", b"xiaomi,uke").is_err());
        assert!(matches_partition(42, 42, true));
        assert!(protected_flags(PROTECTED_MOUNT));
        for flag in [libc::ST_RDONLY, libc::ST_NODEV, libc::ST_NOSUID, libc::ST_NOEXEC] {
            assert!(!protected_flags(PROTECTED_MOUNT & !flag));
        }
        assert!(!matches_partition(42, 43, true));
        assert!(!matches_partition(42, 42, false));
        assert!(accepted_send(0, 12) && accepted_send(12, 12));
        assert!(!accepted_send(6, 12) && !accepted_send(-1, 12));
    }

    #[test]
    fn readiness_during_command_and_later_both_set_only_the_missing_address() {
        for ready_during_command in [true, false] {
            let pair = Pair::new();
            pair.reply(COMMAND_STATUS, CONTROLLER, READ_CONFIG, INVALID_INDEX, &[]);
            pair.event(UNCONFIGURED_INDEX_ADDED, 1, &[]);
            if ready_during_command {
                pair.event(UNCONFIGURED_INDEX_ADDED, CONTROLLER, &[]);
            }
            pair.reply(COMMAND_STATUS, CONTROLLER, READ_INFO, BUSY, &[]);
            if !ready_during_command {
                pair.event(INDEX_ADDED, CONTROLLER, &[]);
            }
            pair.reply(COMMAND_COMPLETE, 1, READ_CONFIG, 0, &[0; 10]);
            pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_INFO, 0, &BLUEZ);
            pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_CONFIG, 0, &MISSING_ADDRESS);
            pair.reply(COMMAND_COMPLETE, CONTROLLER, SET_PUBLIC_ADDRESS, 0, &[]);
            assert_eq!(pair.configure(), Ok(()));
            pair.assert_requests(&[(READ_CONFIG, &[]), (READ_INFO, &[]), (READ_CONFIG, &[]),
                                   (SET_PUBLIC_ADDRESS, &BLUEZ)]);
        }
    }

    #[test]
    fn existing_matching_address_is_idempotent_and_foreign_address_fails() {
        for address in [BLUEZ, FACTORY] {
            let pair = Pair::new();
            pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_CONFIG, 0, &[0; 10]);
            pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_INFO, 0, &address);
            let result = pair.configure();
            if address == BLUEZ {
                assert_eq!(result, Ok(()));
            } else {
                assert_eq!(result, Err("Configured Bluetooth address differs from factory input"));
            }
            pair.assert_requests(&[(READ_CONFIG, &[]), (READ_INFO, &[])]);
        }
    }

    #[test]
    fn refuses_malformed_packets_unsupported_configuration_and_rejected_writes() {
        let pair = Pair::new();
        let mut invalid = MISSING_ADDRESS;
        invalid[6] = 3;
        pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_CONFIG, 0, &invalid);
        assert!(pair.configure().is_err());
        pair.assert_requests(&[(READ_CONFIG, &[])]);
        pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_CONFIG, 0, &MISSING_ADDRESS[..9]);
        assert!(pair.configure().is_err());
        pair.assert_requests(&[(READ_CONFIG, &[])]);
        pair.reply(COMMAND_COMPLETE, CONTROLLER, READ_CONFIG, 0, &MISSING_ADDRESS);
        pair.reply(COMMAND_STATUS, CONTROLLER, SET_PUBLIC_ADDRESS, 0x0b, &[]);
        assert_eq!(pair.configure(), Err("Bluetooth factory address was refused"));
        pair.assert_requests(&[(READ_CONFIG, &[]), (SET_PUBLIC_ADDRESS, &BLUEZ)]);
        send_request(pair.1.as_raw_fd(), &[1, 0, 0, 0, 1, 0], deadline()).unwrap();
        assert!(receive(pair.0.as_raw_fd(), deadline()).is_err());
        pair.event(INDEX_ADDED, CONTROLLER, &vec![0; MAX_PACKET]);
        assert!(receive(pair.0.as_raw_fd(), deadline()).is_err());
        assert!(receive(pair.0.as_raw_fd(), Instant::now()).is_err());
    }

    #[test]
    fn opens_only_exact_regular_records_below_the_pinned_mount() {
        struct TempRoot(PathBuf);
        impl Drop for TempRoot {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let template = std::env::temp_dir().join("uke-bt-test.XXXXXX");
        let mut bytes = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
        // mkdtemp initialises the template in this writable buffer.
        let ptr = unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) };
        assert!(!ptr.is_null());
        let fixture = TempRoot(PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(ptr) }.to_bytes())));
        let root = open_directory(&fixture.0).unwrap();
        let device = root.metadata().unwrap().dev();
        let factory = fixture.0.join("bluetooth");
        fs::create_dir(&factory).unwrap();
        let file = factory.join(".bt_nv.bin");
        fs::write(&file, FACTORY).unwrap();
        assert_eq!(factory_record(&root, device), Ok(FACTORY));
        assert_eq!(input_bytes(&file, 6).unwrap(), FACTORY);
        assert!(input_bytes(&file, 5).is_err());
        assert!(factory_record(&root, device ^ 1).is_err());
        for len in [5, 7] {
            fs::write(&file, vec![1; len]).unwrap();
            assert!(factory_record(&root, device).is_err());
        }
        fs::remove_file(&file).unwrap();
        let standin = fixture.0.join("standin");
        fs::write(&standin, FACTORY).unwrap();
        symlink(&standin, &file).unwrap();
        assert!(factory_record(&root, device).is_err());
        fs::remove_file(&file).unwrap();
        let fifo = CString::new(file.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(factory_record(&root, device).is_err());
        let moved = fixture.0.join("moved");
        fs::rename(&factory, &moved).unwrap();
        symlink(&moved, &factory).unwrap();
        assert!(factory_record(&root, device).is_err());
        assert_eq!(fs::read(&standin).unwrap(), FACTORY);
    }
}
