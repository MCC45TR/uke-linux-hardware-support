// SPDX-License-Identifier: GPL-3.0-or-later
// Only request the admitted O82 panel ID and touch interrupt as inputs.

use std::fs::{self, File};
use std::io::{self, Read};
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};

use super::uapi::{compatible, exact_cells, request, status, IN, OUT};

const IRQ: u32 = 54;
const PANEL_ID: u32 = 26;
const INPUT: u64 = 1 << 2;
const OUTPUT: u64 = 1 << 3;
const RISING_EDGE: u64 = 1 << 4;
const RECORD_BYTES: usize = 48;
const EVENTS_PER_READ: usize = 16;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Attribute {
    id: u32,
    reserved: u32,
    value: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ConfigAttribute {
    attribute: Attribute,
    mask: u64,
}

#[repr(C)]
#[derive(Default)]
struct Config {
    flags: u64,
    count: u32,
    padding: [u32; 5],
    attributes: [ConfigAttribute; 10],
}

#[repr(C)]
struct LineRequest {
    offsets: [u32; 64],
    consumer: [u8; 32],
    config: Config,
    lines: u32,
    event_capacity: u32,
    padding: [u32; 5],
    fd: i32,
}

#[repr(C)]
#[derive(Default)]
struct LineInfo {
    name: [u8; 32],
    consumer: [u8; 32],
    offset: u32,
    attribute_count: u32,
    flags: u64,
    attributes: [Attribute; 10],
    padding: [u32; 4],
}

#[repr(C)]
struct LineValues {
    bits: u64,
    mask: u64,
}

const LINE_INFO: libc::c_ulong = request(IN | OUT, 0xb4, 0x05, size_of::<LineInfo>());
const GET_LINE: libc::c_ulong = request(IN | OUT, 0xb4, 0x07, size_of::<LineRequest>());
const GET_VALUES: libc::c_ulong = request(IN | OUT, 0xb4, 0x0e, size_of::<LineValues>());

fn wrong_pin(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub struct Controller(PathBuf);

impl Controller {
    pub fn discover(spi_device: &Path, gpio_bus: &Path) -> io::Result<Self> {
        let node = spi_device.join("of_node");
        let irq = exact_cells::<12>(&node.join("novatek,irq-gpio"))?;
        let id = exact_cells::<12>(&node.join("novatek,lcd_id-gpio"))?;
        if irq[4..8] != IRQ.to_be_bytes() || irq[8..] != 0x2001u32.to_be_bytes() {
            return Err(wrong_pin("Unqualified touch IRQ mapping"));
        }
        if irq[..4] != id[..4] || id[4..8] != PANEL_ID.to_be_bytes() || id[8..] != [0; 4] {
            return Err(wrong_pin("Unqualified panel-ID mapping"));
        }
        let mut selected = None;
        for entry in fs::read_dir(gpio_bus)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(index) = name.to_str().and_then(|value| value.strip_prefix("gpiochip")) else { continue; };
            if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
                continue;
            }
            let node = entry.path().join("of_node");
            if compatible(&node.join("compatible"), b"qcom,cliffs-pinctrl")
                && exact_cells::<4>(&node.join("phandle")).is_ok_and(|handle| handle == irq[..4])
            {
                if selected.is_some() {
                    return Err(wrong_pin("Ambiguous touch GPIO controller"));
                }
                selected = Some(Path::new("/dev").join(&name));
            }
        }
        selected.map(Self).ok_or_else(|| io::Error::other("Touch GPIO controller unavailable"))
    }

    fn open(&self) -> io::Result<File> {
        let chip = File::open(&self.0)?;
        if !chip.metadata()?.file_type().is_char_device() {
            return Err(wrong_pin("Touch GPIO controller is not a character device"));
        }
        Ok(chip)
    }

    fn read_only_line(chip: &File, offset: u32, rising: bool) -> io::Result<File> {
        let mut line = LineRequest {
            offsets: [0; 64], consumer: [0; 32], config: Config::default(),
            lines: 1, event_capacity: 0, padding: [0; 5], fd: -1,
        };
        line.offsets[0] = offset;
        line.config.flags = INPUT;
        if rising {
            line.config.flags |= RISING_EDGE;
            let label = b"uke-nt36532-thp";
            line.consumer[..label.len()].copy_from_slice(label);
        }
        status(unsafe { libc::ioctl(chip.as_raw_fd(), GET_LINE, &mut line) })?;
        if line.fd < 0 {
            return Err(io::Error::other("No GPIO input descriptor returned"));
        }
        // GET_LINE gives the caller ownership of this anonymous descriptor.
        Ok(unsafe { File::from_raw_fd(line.fd) })
    }

    pub fn confirm_panel_id(&self) -> io::Result<()> {
        let chip = self.open()?;
        let mut info = LineInfo { offset: PANEL_ID, ..LineInfo::default() };
        status(unsafe { libc::ioctl(chip.as_raw_fd(), LINE_INFO, &mut info) })?;
        if info.flags & (INPUT | OUTPUT) != INPUT {
            return Err(wrong_pin("Touch panel-ID must already be an available input"));
        }
        let line = Self::read_only_line(&chip, PANEL_ID, false)?;
        let mut values = LineValues { bits: 0, mask: 1 };
        status(unsafe { libc::ioctl(line.as_raw_fd(), GET_VALUES, &mut values) })?;
        if values.bits & 1 == 0 {
            return Err(wrong_pin("Touch panel-ID must be high"));
        }
        Ok(())
    }

    pub fn interrupt(&self) -> io::Result<Interrupt> {
        Self::read_only_line(&self.open()?, IRQ, true).map(Interrupt)
    }
}

pub struct Interrupt(File);

impl AsRawFd for Interrupt {
    fn as_raw_fd(&self) -> libc::c_int {
        self.0.as_raw_fd()
    }
}

fn read_batch(mut source: impl Read) -> io::Result<usize> {
    let mut events = [0; EVENTS_PER_READ * RECORD_BYTES];
    let size = source.read(&mut events)?;
    if size == 0 || size % RECORD_BYTES != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Touch IRQ batch read failed"));
    }
    Ok(size / RECORD_BYTES)
}

impl Interrupt {
    pub fn consume(&self) -> io::Result<usize> {
        read_batch(&self.0)
    }

    pub fn drain(&self) -> io::Result<()> {
        let mut readiness = libc::pollfd { fd: self.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        for _ in 0..64 {
            let ready = unsafe { libc::poll(&mut readiness, 1, 0) };
            status(ready)?;
            if ready == 0 {
                return Ok(());
            }
            if readiness.revents & libc::POLLIN == 0
                || readiness.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0
            {
                return Err(io::Error::other("Touch IRQ drain failed"));
            }
            self.consume()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn retains_the_native_gpio_layout_and_rejects_partial_events() {
        assert_eq!(size_of::<LineInfo>(), 256);
        assert_eq!(size_of::<LineRequest>(), 592);
        assert_eq!(offset_of!(LineRequest, fd), 588);
        assert_eq!(LINE_INFO, 0xc100_b405);
        assert_eq!(GET_LINE, 0xc250_b407);
        assert_eq!(GET_VALUES, 0xc010_b40e);
        assert_eq!(read_batch(&[0; 16 * 48][..]).unwrap(), 16);
        assert!(read_batch(&[0; 49][..]).is_err());
        assert!(read_batch(&[][..]).is_err());
    }
}
