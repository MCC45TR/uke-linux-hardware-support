// SPDX-License-Identifier: GPL-3.0-or-later
// Admission and Linux SPI ABI for the retained O82 touch transport.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use super::packet::FRAME_SIZE;
use super::panel::{Guard, TransferError};
use super::uapi::{compatible, exact_cells, request, status, IN, OUT};

const SPI_CEILING: u32 = 19_200_000;

pub struct Device {
    sysfs: PathBuf,
    suffix: String,
}

fn spi_suffix(name: &str) -> Option<&str> {
    let suffix = name.strip_prefix("spi")?;
    let (bus, child) = suffix.split_once('.')?;
    (!bus.is_empty() && !child.is_empty()
        && bus.bytes().chain(child.bytes()).all(|byte| byte.is_ascii_digit())).then_some(suffix)
}

impl Device {
    pub fn discover(board: &Path, bus: &Path) -> io::Result<Self> {
        if !compatible(board, b"xiaomi,uke") {
            return Err(io::Error::other("Foreign Uke touch board"));
        }
        let mut selected = None;
        for entry in fs::read_dir(bus)? {
            let entry = entry?;
            let path = entry.path();
            if !compatible(&path.join("of_node/compatible"), b"novatek,NVT-ts-spi") {
                continue;
            }
            if selected.is_some() {
                return Err(io::Error::other("Ambiguous Uke touch SPI leaf"));
            }
            let name = entry.file_name();
            let suffix = name.to_str().and_then(spi_suffix).ok_or_else(|| io::Error::other("Invalid touch SPI leaf"))?;
            selected = Some(Self { sysfs: path, suffix: suffix.to_owned() });
        }
        let device = selected.ok_or_else(|| io::Error::other("Uke touch SPI leaf unavailable"))?;
        if exact_cells::<4>(&device.sysfs.join("of_node/spi-max-frequency"))? != SPI_CEILING.to_be_bytes() {
            return Err(io::Error::other("Unqualified touch SPI ceiling"));
        }
        Ok(device)
    }

    pub fn sysfs(&self) -> &Path { &self.sysfs }

    pub fn bind_legacy(&self) -> io::Result<()> {
        let driver = self.sysfs.join("driver");
        if driver.try_exists()? {
            if driver.canonicalize()?.file_name().is_some_and(|name| name == "spidev") {
                return Ok(());
            }
            return Err(io::Error::other("Touch transport already belongs to another driver"));
        }
        OpenOptions::new().write(true).open(self.sysfs.join("driver_override"))?.write_all(b"spidev\n")?;
        OpenOptions::new().write(true).open("/sys/bus/spi/drivers/spidev/bind")?
            .write_all(format!("spi{}\n", self.suffix).as_bytes())?;
        if !driver.canonicalize()?.file_name().is_some_and(|name| name == "spidev") {
            return Err(io::Error::other("Touch SPI bind did not select spidev"));
        }
        Ok(())
    }

    pub fn open(&self, buffer: &Path) -> io::Result<Transport> {
        check_buffer(buffer)?;
        let path = format!("/dev/spidev{}", self.suffix);
        let mut opened = None;
        for attempt in 0..40 {
            match OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(&path) {
                Ok(file) => {
                    opened = Some(file);
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound && attempt < 39 => {
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
        }
        let file = opened.ok_or_else(|| io::Error::other("Reviewed SPI leaf unavailable"))?;
        if !file.metadata()?.file_type().is_char_device() {
            return Err(io::Error::other("Reviewed SPI leaf is not a character device"));
        }
        status(unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) })?;
        let mut mode = 255u8;
        status(unsafe { libc::ioctl(file.as_raw_fd(), READ_MODE, &mut mode) })?;
        if mode != 0 {
            return Err(io::Error::other("Unexpected SPI mode"));
        }
        Ok(Transport(file))
    }
}

fn check_buffer(path: &Path) -> io::Result<()> {
    let mut contents = String::new();
    File::open(path)?.take(65).read_to_string(&mut contents)?;
    if contents.len() > 64 || contents.trim().parse::<usize>().ok().is_none_or(|size| size < FRAME_SIZE + 2) {
        return Err(io::Error::other("spidev buffer too small for the fitted touch frame"));
    }
    Ok(())
}

#[repr(C)]
#[derive(Default)]
struct Message {
    send_buffer: u64,
    receive_buffer: u64,
    len: u32,
    speed_hz: u32,
    delay_usecs: u16,
    bits_per_word: u8,
    cs_change: u8,
    tx_bits: u8,
    rx_bits: u8,
    word_delay: u8,
    padding: u8,
}

const MESSAGE: libc::c_ulong = request(IN, b'k', 0, size_of::<Message>());
const READ_MODE: libc::c_ulong = request(OUT, b'k', 1, size_of::<u8>());

#[derive(Clone, Copy)]
pub(crate) enum Rate {
    Command,
    Frame,
}

pub struct Transport(File);

impl Transport {
    pub(crate) fn transfer(
        &mut self, guard: Option<&Guard<'_>>, rate: Rate, tx: &[u8], rx: Option<&mut [u8]>,
    ) -> Result<(), TransferError> {
        let speed_hz = match rate {
            Rate::Command if (1..=FRAME_SIZE + 2).contains(&tx.len()) => 1_000_000,
            Rate::Frame if tx.len() == FRAME_SIZE + 2 || (2..=1026).contains(&tx.len()) => SPI_CEILING,
            _ => return Err(io::Error::other("Unreviewed SPI transfer size or speed").into()),
        };
        if rx.as_ref().is_some_and(|data| data.len() != tx.len()) {
            return Err(io::Error::other("SPI transmit and receive lengths differ").into());
        }
        let message = Message {
            send_buffer: tx.as_ptr() as usize as u64,
            receive_buffer: rx.map_or(0, |data| data.as_mut_ptr() as usize as u64),
            len: tx.len() as u32,
            speed_hz,
            bits_per_word: 8,
            ..Message::default()
        };
        let operation = || {
            let result = unsafe { libc::ioctl(self.0.as_raw_fd(), MESSAGE, &message) };
            status(result)?;
            if result as u32 != message.len {
                return Err(io::Error::other("Short SPI transfer"));
            }
            Ok(())
        };
        if let Some(guard) = guard {
            guard.transfer(operation)
        } else {
            Ok(operation()?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn retains_native_spi_layout_and_never_accepts_unreviewed_leaf_names() {
        assert_eq!(size_of::<Message>(), 32);
        assert_eq!(offset_of!(Message, speed_hz), 20);
        assert_eq!(offset_of!(Message, bits_per_word), 26);
        assert_eq!(MESSAGE, 0x4020_6b00);
        assert_eq!(READ_MODE, 0x8001_6b01);
        assert_eq!(spi_suffix("spi0.0"), Some("0.0"));
        assert_eq!(spi_suffix("spi17.20"), Some("17.20"));
        for name in ["spi", "spi.1", "spi0.", "spidev0.0", "spi0.0/../other", "spi1.4.2"] {
            assert_eq!(spi_suffix(name), None);
        }
    }
}
