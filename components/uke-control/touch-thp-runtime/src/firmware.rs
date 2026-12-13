// SPDX-License-Identifier: GPL-2.0-or-later
// Fitted normal RAM protocol from the retained Uke probe and measured CSOT layout.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::thread;
use std::time::Duration;

use super::packet::FRAME_SIZE;
use super::panel::{Guard, TransferError};
use super::spi::{Rate, Transport};

const SIZE: usize = 245_760;
const FRAME_START: u32 = 0x11c400;
const CHIP_TRIM: u32 = 0x1fb104;
const TOPOLOGY: u32 = 0x1fb12c;
const RESET: u32 = 0x1fb43e;
const COPY: u32 = 0x1fc925;
const MODE: u32 = 0x11c450;
const STATUS: u32 = 0x11c460;
const INFO: u32 = 0x11c478;
const BANK_CHUNK: usize = 1024;
const DIGEST: [u8; 32] = [
    0xa4,0xf9,0x49,0xfb,0x89,0xc7,0xea,0xad,0x9d,0xa8,0x5a,0x58,0x85,0xcd,0x2d,0xcc,
    0x1f,0xff,0xbf,0x08,0xbc,0x1e,0x7f,0xfe,0x9f,0x0b,0xb9,0x7c,0x17,0x69,0xb3,0x10,
];
const RESIDENT_INFO: [u8; 8] = [0x11, 0xee, 60, 40, 0x7d, 0, 0x53, 0x70];

#[derive(Clone, Copy)]
struct Bank {
    offset: usize,
    address: u32,
    len: usize,
}

const BANKS: [Bank; 4] = [
    Bank { offset: 0x200, address: 0, len: 0x174d8 },
    Bank { offset: 0x22000, address: 0x100000, len: 0x140a0 },
    Bank { offset: 0, address: 0x1140a0, len: 0x100 },
    Bank { offset: 0x100, address: 0x1141a0, len: 0x100 },
];

#[link(name = "crypto")]
unsafe extern "C" {
    fn SHA256(data: *const u8, len: usize, result: *mut u8) -> *mut u8;
}

pub struct Image(Vec<u8>);

impl Image {
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut bytes = Vec::with_capacity(SIZE + 1);
        OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW)
            .open(path)?.take((SIZE + 1) as u64).read_to_end(&mut bytes)?;
        Self::admit(bytes)
    }

    fn admit(bytes: Vec<u8>) -> io::Result<Self> {
        layout(&bytes)?;
        let mut digest = [0; 32];
        let result = unsafe { SHA256(bytes.as_ptr(), bytes.len(), digest.as_mut_ptr()) };
        if result.is_null() || digest != DIGEST {
            return Err(io::Error::other("Normal CSOT firmware SHA-256 mismatch"));
        }
        Ok(Self(bytes))
    }
}

fn layout(bytes: &[u8]) -> io::Result<()> {
    if bytes.len() != SIZE {
        return Err(io::Error::other("Unexpected normal firmware length"));
    }
    for (offset, expected) in [
        (0, 0x200u32), (4, 0), (8, 0x174d7), (12, 0x22000), (16, 0x100000),
        (20, 0x1409f), (24, 0xe4bdd7f0), (28, 0x89495247),
        (0xf0, 0x1140a0), (0xf4, 0xff), (0xf8, 0),
        (0x1f0, 0x1141a0), (0x1f4, 0xff), (0x1f8, 0x100),
    ] {
        if bytes[offset..offset + 4] != expected.to_le_bytes() {
            return Err(io::Error::other("Unsupported normal firmware layout"));
        }
    }
    if bytes[0x20] != 3 || bytes[0x28..0x2a] != [0, 0]
        || BANKS.iter().any(|bank| bank.offset + bank.len > bytes.len())
    {
        return Err(io::Error::other("Unsupported normal firmware bank layout"));
    }
    Ok(())
}

type Result<T> = std::result::Result<T, TransferError>;

fn invalid(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> TransferError {
    io::Error::other(message).into()
}

trait Link {
    fn transfer(&mut self, rate: Rate, tx: &[u8], rx: Option<&mut [u8]>) -> Result<()>;
    fn delay(&mut self, millis: u64);
}

struct Live<'a, 'b> {
    spi: &'a mut Transport,
    guard: Option<&'a Guard<'b>>,
}

impl Link for Live<'_, '_> {
    fn transfer(&mut self, rate: Rate, tx: &[u8], rx: Option<&mut [u8]>) -> Result<()> {
        self.spi.transfer(self.guard, rate, tx, rx)
    }

    fn delay(&mut self, millis: u64) {
        thread::sleep(Duration::from_millis(millis));
    }
}

fn page(address: u32) -> [u8; 3] {
    [0xff, (address >> 15) as u8, (address >> 7) as u8]
}

fn bank_range(address: u32, len: usize) -> bool {
    BANKS.iter().any(|bank| {
        address.checked_sub(bank.address).is_some_and(|offset| {
            (offset as usize).checked_add(len).is_some_and(|end| end <= bank.len)
        })
    })
}

fn register_write(address: u32, bytes: &[u8]) -> bool {
    match (address, bytes) {
        (RESET, [0x69 | 0xaa]) => true,
        (CHIP_TRIM, [0, 0, 0, 0, 0, 0]) => true,
        (0x1fb528 | 0x1fb518 | 0x1fb52c | 0x1fb530, [_, _, _]) => true,
        (0x1fb500 | 0x1fb504, [_, _, _, _]) => true,
        (COPY | 0x1fb50d, [_]) => true,
        (STATUS, [_, _, _, _, _, _]) => true,
        (MODE, [_, _]) => true,
        (MODE, [0xbf, 0x0f | 0x10 | 0x15, 0, 0 | 1, 0]) => true,
        (MODE, [0xbf, 1 | 4 | 5 | 6 | 0x0a | 0x0b | 0x0d | 0x0e | 0x0f | 0x10 | 0x15, 1]) => true,
        _ => false,
    }
}

fn write(link: &mut impl Link, address: u32, data: &[u8]) -> Result<()> {
    let bank = bank_range(address, data.len());
    if data.is_empty() || data.len() > BANK_CHUNK || !(bank || register_write(address, data)) {
        return Err(invalid("Write outside normal RAM-download scope"));
    }
    let mut outbound = [0; BANK_CHUNK + 1];
    outbound[0] = (address as u8 & 0x7f) | 0x80;
    outbound[1..=data.len()].copy_from_slice(data);
    link.transfer(Rate::Command, &page(address), None)?;
    link.transfer(if bank { Rate::Frame } else { Rate::Command }, &outbound[..=data.len()], None)
}

fn read(link: &mut impl Link, address: u32, rate: Rate, output: &mut [u8]) -> Result<()> {
    let len = output.len() + 2;
    let mut outbound = [0; BANK_CHUNK + 2];
    let mut inbound = [0; BANK_CHUNK + 2];
    outbound[0] = address as u8 & 0x7f;
    link.transfer(Rate::Command, &page(address), None)?;
    link.transfer(rate, &outbound[..len], Some(&mut inbound[..len]))?;
    output.copy_from_slice(&inbound[2..len]);
    Ok(())
}

fn status<const N: usize>(link: &mut impl Link, address: u32) -> Result<[u8; N]> {
    let allowed = matches!((address, N),
        (CHIP_TRIM, 6) | (TOPOLOGY | COPY | MODE | STATUS, 1) | (MODE, 5) | (STATUS, 6)
        | (0x1fb520 | 0x1fb524, 4) | (INFO, 16)
    );
    if !allowed {
        return Err(invalid("Read outside normal status scope"));
    }
    let mut bytes = [0; N];
    read(link, address, Rate::Command, &mut bytes)?;
    Ok(bytes)
}

fn identify(link: &mut impl Link) -> Result<()> {
    if status::<6>(link, CHIP_TRIM)?[3..] != [0x32, 0x65, 3] || status::<1>(link, TOPOLOGY)?[0] & 1 != 0 {
        return Err(invalid("Foreign NT36532 trim identity or topology"));
    }
    Ok(())
}

fn resident(link: &mut impl Link) -> Result<()> {
    if status::<16>(link, INFO)?[..8] != RESIDENT_INFO {
        return Err(invalid("Resident normal firmware unavailable"));
    }
    Ok(())
}

fn wait_byte(
    link: &mut impl Link, address: u32, iterations: usize, delay: u64, ready: impl Fn(u8) -> bool,
    error: &'static str,
) -> Result<()> {
    for _ in 0..iterations {
        if ready(status::<1>(link, address)?[0]) {
            return Ok(());
        }
        link.delay(delay);
    }
    Err(invalid(error))
}

fn custom(link: &mut impl Link, subcommand: u8) -> Result<u16> {
    link.delay(35);
    write(link, MODE, &[0xbf, subcommand, 1])?;
    for _ in 0..25 {
        link.delay(20);
        let response = status::<5>(link, MODE)?;
        if response[0] == 0 {
            return Ok(u16::from_le_bytes([response[3], response[4]]));
        }
    }
    Err(invalid(format!("Touch command {subcommand} timed out")))
}

fn boolean_mode(link: &mut impl Link, subcommand: u8, value: bool) -> Result<()> {
    link.delay(35);
    write(link, MODE, &[0xbf, subcommand, 0, u8::from(value), 0])?;
    for _ in 0..25 {
        link.delay(20);
        if status::<1>(link, MODE)?[0] == 0 {
            if custom(link, subcommand)? != u16::from(value) {
                return Err(invalid("Touch boolean-mode readback failed"));
            }
            return Ok(());
        }
    }
    Err(invalid("Touch boolean-mode acknowledgement timed out"))
}

fn check_modes(link: &mut impl Link) -> Result<()> {
    let operating = custom(link, 1)?;
    let stylus = custom(link, 5)?;
    let step = custom(link, 0x0e)?;
    println!("Touch operating modes: op={operating} stylus-only={stylus} single-step={step}");
    if (operating, stylus, step) != (1, 0, 0) {
        return Err(invalid("Touch operating mode unavailable"));
    }
    Ok(())
}

fn load(link: &mut impl Link, image: &Image) -> Result<()> {
    write(link, RESET, &[0x69])?;
    link.delay(5);
    for (address, data) in [
        (0x1fb528, &[0, 0, 0][..]), (0x1fb518, &[0xd7, 0x74, 1]),
        (0x1fb500, &[0xf0, 0xd7, 0xbd, 0xe4]), (0x1fb52c, &[0, 0, 0x10]),
        (0x1fb530, &[0x9f, 0x40, 1]), (0x1fb504, &[0x47, 0x52, 0x49, 0x89]),
        (COPY, &[0x56]),
    ] {
        write(link, address, data)?;
    }
    for bank in BANKS {
        for (index, chunk) in image.0[bank.offset..bank.offset + bank.len].chunks(BANK_CHUNK).enumerate() {
            write(link, bank.address + (index * BANK_CHUNK) as u32, chunk)?;
        }
    }
    wait_byte(link, COPY, 200, 1, |value| value == 0, "Normal cascade auto-copy timed out")?;
    let mut readback = [0u8; BANK_CHUNK];
    for bank in BANKS {
        for (index, expected) in image.0[bank.offset..bank.offset + bank.len].chunks(BANK_CHUNK).enumerate() {
            let received = &mut readback[..expected.len()];
            let address = bank.address + (index * BANK_CHUNK) as u32;
            read(link, address, Rate::Frame, received)?;
            if received != expected {
                return Err(invalid("Normal firmware bank readback mismatch"));
            }
        }
    }
    println!("All four normal RAM banks match the pinned image before boot-ready");
    write(link, STATUS, &[0; 6])?;
    write(link, MODE, &[0xae, 0])?;
    write(link, 0x1fb50d, &[1])?;
    link.delay(5);
    wait_byte(link, STATUS, 50, 10, |value| (0xa0..=0xaf).contains(&value), "Normal firmware reset state timed out")?;
    let ilm = u32::from_le_bytes(status::<4>(link, 0x1fb520)?);
    let dlm = u32::from_le_bytes(status::<4>(link, 0x1fb524)?);
    println!("Hardware CRC: ILM={ilm:x} DLM={dlm:x}");
    resident(link)
}

fn initialize(link: &mut impl Link, image: &Image, idle: bool) -> Result<()> {
    if idle {
        write(link, RESET, &[0xaa])?;
        link.delay(15);
    }
    write(link, RESET, &[0x69])?;
    link.delay(5);
    write(link, CHIP_TRIM, &[0; 6])?;
    identify(link)?;
    load(link, image)?;
    wait_byte(link, STATUS, 50, 10, |value| (0xa1..=0xaf).contains(&value), "Touch baseline not ready")?;
    resident(link)?;
    check_modes(link)
}

pub fn start(spi: &mut Transport, guard: &Guard<'_>, image: &Image, idle: bool) -> Result<()> {
    initialize(&mut Live { spi, guard: Some(guard) }, image, idle)
}

pub fn check_resident(spi: &mut Transport) -> Result<()> {
    let mut link = Live { spi, guard: None };
    identify(&mut link)?;
    resident(&mut link)?;
    check_modes(&mut link)
}

pub fn charger(spi: &mut Transport, guard: &Guard<'_>, supplied: bool) -> Result<()> {
    boolean_mode(&mut Live { spi, guard: Some(guard) }, 0x10, supplied)
}

pub fn inspect_rates(spi: &mut Transport, guard: &Guard<'_>) -> Result<()> {
    let mut link = Live { spi, guard: Some(guard) };
    identify(&mut link)?;
    let prior = match custom(&mut link, 0x0f)? {
        0 => false,
        1 => true,
        _ => return Err(invalid("Unqualified resident touch game mode")),
    };
    let report = (|| {
        for game in [false, true] {
            boolean_mode(&mut link, 0x0f, game)?;
            let hand = custom(&mut link, 0x0a)?;
            let pen = custom(&mut link, 0x0b)?;
            println!("Touch rate probe: game={} hand-scan-Hz={hand} pen-scan-Hz={pen}", u8::from(game));
        }
        Ok(())
    })();
    let restored = boolean_mode(&mut link, 0x0f, prior);
    report.and(restored)
}

pub fn capture(spi: &mut Transport, guard: Option<&Guard<'_>>) -> Result<[u8; FRAME_SIZE]> {
    let mut link = Live { spi, guard };
    let mut receive = [0; FRAME_SIZE + 2];
    link.transfer(Rate::Command, &page(FRAME_START), None)?;
    link.transfer(Rate::Frame, &[0; FRAME_SIZE + 2], Some(&mut receive))?;
    if let Some(guard) = guard {
        guard.check()?;
    }
    Ok(std::array::from_fn(|index| receive[index + 2]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct MemoryLink {
        selected: u32,
        writes: Vec<(u32, Vec<u8>)>,
        banks: BTreeMap<u32, Vec<u8>>,
        reads: usize,
        custom_command: u8,
        corrupted_bank: bool,
        foreign: bool,
    }

    impl Link for MemoryLink {
        fn transfer(&mut self, rate: Rate, tx: &[u8], rx: Option<&mut [u8]>) -> Result<()> {
            if let [0xff, high, mid] = tx {
                assert!(rx.is_none());
                assert!(matches!(rate, Rate::Command));
                self.selected = (u32::from(*high) << 15) | (u32::from(*mid) << 7);
                return Ok(());
            }
            let address = self.selected | u32::from(tx[0] & 0x7f);
            if let Some(rx) = rx {
                let payload = &mut rx[2..];
                match (address, payload.len()) {
                    (CHIP_TRIM, 6) => {
                        if !self.foreign { payload[3..].copy_from_slice(&[0x32, 0x65, 3]); }
                    }
                    (STATUS, 1) => payload[0] = 0xa1,
                    (INFO, 16) => payload[..8].copy_from_slice(&RESIDENT_INFO),
                    (MODE, 5) if self.custom_command == 1 => payload[3] = 1,
                    _ if bank_range(address, payload.len()) => {
                        assert!(matches!(rate, Rate::Frame));
                        payload.copy_from_slice(&self.banks[&address]);
                        if self.corrupted_bank { payload[0] ^= 1; }
                        self.reads += 1;
                    }
                    _ => {}
                }
            } else {
                let data = &tx[1..];
                assert_ne!(tx[0] & 0x80, 0);
                if bank_range(address, data.len()) {
                    assert!(matches!(rate, Rate::Frame));
                    self.banks.insert(address, data.to_vec());
                }
                if address == 0x1fb50d {
                    assert_eq!(self.reads, self.banks.len());
                }
                if matches!(data, [0xbf, _, 1]) {
                    self.custom_command = data[1];
                }
                self.writes.push((address, data.to_vec()));
            }
            Ok(())
        }

        fn delay(&mut self, _millis: u64) {}
    }

    #[test]
    fn allows_only_fitted_commands_and_never_boots_after_a_failed_bank_readback() {
        let image = Image((0..SIZE).map(|index| (index % 251) as u8).collect());
        assert!(Image::admit(image.0.clone()).is_err());
        let mut link = MemoryLink::default();
        assert!(write(&mut link, RESET, &[0x00]).is_err());
        assert!(write(&mut link, MODE, &[0xbf, 7, 1]).is_err());
        assert!(write(&mut link, 0x777, &[]).is_err());
        assert!(link.writes.is_empty());
        initialize(&mut link, &image, true).unwrap();
        assert_eq!(link.writes[0], (RESET, vec![0xaa]));
        assert_eq!(link.writes[1], (RESET, vec![0x69]));
        let expected = BANKS.iter().map(|bank| bank.len.div_ceil(BANK_CHUNK)).sum::<usize>();
        assert_eq!(link.reads, expected);
        assert!(link.writes.iter().any(|(address, data)| *address == 0x1fb50d && data == &[1]));

        let mut bad = MemoryLink { corrupted_bank: true, ..MemoryLink::default() };
        assert!(initialize(&mut bad, &image, false).is_err());
        assert!(!bad.writes.iter().any(|(address, _)| *address == 0x1fb50d));
        let mut foreign = MemoryLink { foreign: true, ..MemoryLink::default() };
        assert!(initialize(&mut foreign, &image, false).is_err());
        assert!(foreign.banks.is_empty());
    }
}
