// SPDX-License-Identifier: MIT
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::time::{Duration, Instant};

use super::session::denied;

const ROLE: &str = "/sys/class/misc/uke-keyboard-panel/role";
const EVIOCGRAB: libc::c_ulong = 0x40044590;
const START: Duration = Duration::from_secs(4);

#[derive(PartialEq, Eq)]
enum Phase {
    New,
    Withdrawn,
    Offered,
    Rendering,
    Returning,
}

pub(super) struct Panel {
    // Close evdev first on every exit path, including loss of session ownership.
    touch: File,
    control: File,
    phase: Phase,
    deadline: Instant,
    ranges: [i32; 4],
}

fn send(socket: BorrowedFd<'_>, data: &[u8]) -> io::Result<()> {
    // A slow peer cannot stall session revocation or retain half a touch frame.
    let n = unsafe {
        libc::send(
            socket.as_raw_fd(),
            data.as_ptr().cast(),
            data.len(),
            libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
        )
    };
    if n != data.len() as isize {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Both retail names are emitted by the fitted NT36532 driver. A matching
// display name alone must never authorize access to an input device.
fn fitted_touchscreen(name: &str, driver: Option<&std::path::Path>) -> bool {
    matches!(
        name.trim_end_matches('\n'),
        "POCO Pad X1 Touchscreen" | "Xiaomi Pad 7 Touchscreen"
    ) && driver == Some(std::path::Path::new("/sys/bus/spi/drivers/nt36532-uke-touch"))
}

#[test]
fn fitted_panel_requires_nt36532_and_a_known_name() {
    let driver = std::path::Path::new("/sys/bus/spi/drivers/nt36532-uke-touch");
    let other = std::path::Path::new("/sys/bus/usb/drivers/usbhid");
    for name in ["POCO Pad X1 Touchscreen\n", "Xiaomi Pad 7 Touchscreen\n"] {
        assert!(fitted_touchscreen(name, Some(driver)));
        assert!(!fitted_touchscreen(name, None));
        assert!(!fitted_touchscreen(name, Some(other)));
    }
    for name in ["", "Xiaomi Pad 7 Touchscreen USB", "POCO Pad X1 Pen"] {
        assert!(!fitted_touchscreen(name, Some(driver)));
    }
}

fn touchscreen() -> io::Result<File> {
    for entry in fs::read_dir("/sys/class/input")? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|s| s.strip_prefix("event")) else {
            continue;
        };
        if id.parse::<u32>().is_err() {
            continue;
        }
        let path = entry.path();
        let label = fs::read_to_string(path.join("device/name")).unwrap_or_default();
        let driver = fs::canonicalize(path.join("device/device/driver")).ok();
        if !fitted_touchscreen(&label, driver.as_deref()) {
            continue;
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(std::path::Path::new("/dev/input").join(name))?;
        let dev = file.metadata()?.rdev();
        if fs::read_to_string(path.join("dev"))?.trim()
            == format!("{}:{}", libc::major(dev), libc::minor(dev))
        {
            return Ok(file);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no matching NT36532 touchscreen for the keyboard panel",
    ))
}

impl Panel {
    pub(super) fn open() -> io::Result<Self> {
        let control = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open("/dev/uke-keyboard-panel")?;
        let touch = touchscreen()?;
        let mut ranges = [0; 4];
        for (axis, out) in ranges.chunks_exact_mut(2).enumerate() {
            let mut info = [0i32; 6];
            // EVIOCGABS(ABS_MT_POSITION_X/Y), six signed Linux input_absinfo fields.
            if unsafe {
                libc::ioctl(
                    touch.as_raw_fd(),
                    (0x80184575 + axis) as libc::c_ulong,
                    info.as_mut_ptr(),
                )
            } < 0
                || info[1] >= info[2]
            {
                return Err(denied());
            }
            out.copy_from_slice(&info[1..3]);
        }
        Ok(Self {
            touch,
            control,
            phase: Phase::New,
            deadline: Instant::now() + START,
            ranges,
        })
    }

    pub(super) fn begin(&mut self, socket: BorrowedFd<'_>, pid: libc::pid_t) -> io::Result<()> {
        let mut command = [b'W'; 5];
        command[1..].copy_from_slice(&pid.to_le_bytes());
        // Prevent contacts from being remapped to DP during withdrawal.
        // No event is relayed until KWin has granted the lease and scanout is live.
        if unsafe { libc::ioctl(self.touch.as_raw_fd(), EVIOCGRAB, 1i32) } != 0 {
            return Err(io::Error::last_os_error());
        }
        self.control.write_all(&command)?;
        self.phase = Phase::Withdrawn;
        send(socket, b"W")
    }

    pub(super) fn watch(&self) -> io::Result<(i32, i32)> {
        let left = self
            .deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(denied)?;
        Ok((
            if self.phase == Phase::Rendering {
                self.touch.as_raw_fd()
            } else {
                -1
            },
            left.as_millis() as i32,
        ))
    }

    pub(super) fn request(&mut self, socket: BorrowedFd<'_>) -> io::Result<bool> {
        let mut op = 0u8;
        let n = unsafe {
            libc::recv(
                socket.as_raw_fd(),
                (&mut op as *mut u8).cast(),
                1,
                libc::MSG_TRUNC | libc::MSG_DONTWAIT,
            )
        };
        if n != 1 {
            return Ok(false);
        }
        match (&self.phase, op) {
            (Phase::Withdrawn, b'L') => {
                if let Err(e) = self.control.write_all(b"L") {
                    if e.kind() != io::ErrorKind::WouldBlock {
                        return Err(e);
                    }
                    send(socket, b"B")?;
                    return Ok(true);
                }
                self.phase = Phase::Offered;
                send(socket, b"L")?;
            }
            (Phase::Offered, b'K') => {
                if fs::read_to_string(ROLE)?.trim() != "scanout" {
                    return Err(denied());
                }
                let mut discard = [0u8; 4096];
                for _ in 0..16 {
                    match self.touch.read(&mut discard) {
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e),
                        Ok(0) => return Err(denied()),
                        _ => (),
                    }
                }
                let mut msg = vec![b'K'];
                for value in self.ranges {
                    msg.extend_from_slice(&value.to_le_bytes());
                }
                send(socket, &msg)?;
                self.phase = Phase::Rendering;
                self.deadline = Instant::now() + START;
            }
            (Phase::Rendering, b'H') if fs::read_to_string(ROLE)?.trim() == "scanout" => {
                self.deadline = Instant::now() + START;
            }
            (Phase::Offered | Phase::Rendering, b'R') => {
                self.control.write_all(b"R")?;
                self.phase = Phase::Returning;
                self.deadline = Instant::now() + Duration::from_secs(1);
                send(socket, b"R")?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn forward(&mut self, socket: BorrowedFd<'_>) -> io::Result<()> {
        if self.phase != Phase::Rendering {
            return Ok(());
        }
        let mut frame = [0u8; 1 + 24 * 64];
        frame[0] = b'T';
        let n = self.touch.read(&mut frame[1..])?;
        if n == 0 || n % 24 != 0 {
            return Err(denied());
        }
        send(socket, &frame[..1 + n])
    }
}
