// SPDX-License-Identifier: MIT

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

use super::secure_rtc::{Calendar, Rtc};
use super::stored::bounded_read;

pub(super) const RTC_CLASS: &str = "/sys/class/rtc/rtc0";
pub(super) const PMIC_NODE: &str = "/sys/firmware/devicetree/base/soc/qcom,spmi@c42d000/qcom,pmk8550@0/rtc@6100";
const DEVICE: &str = "/dev/rtc0";
const RTC_RD_TIME: libc::c_ulong = 0x8024_7009;
const RTC_SET_TIME: libc::c_ulong = 0x4024_700a;
const _: () = assert!(std::mem::size_of::<Calendar>() == 36);

pub(super) fn matches_node() -> io::Result<bool> {
    let class = Path::new(RTC_CLASS);
    if class.join("device/of_node").canonicalize()? != Path::new(PMIC_NODE).canonicalize()? {
        return Ok(false);
    }
    Ok(class.join("device/driver").canonicalize()?.file_name().is_some_and(|name| name == "rtc-pm8xxx"))
}

pub(super) fn requested() -> io::Result<bool> {
    Path::new(PMIC_NODE).join("qcom,uefi-rtc-info").try_exists()
}

fn parse_identity(input: &[u8]) -> io::Result<libc::dev_t> {
    let input = input.strip_suffix(b"\n").unwrap_or(input);
    let mut fields = input.split(|byte| *byte == b':');
    let number = |digits: &[u8]| {
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        std::str::from_utf8(digits).ok()?.parse::<u32>().ok()
    };
    let identity = fields.next().and_then(number).zip(fields.next().and_then(number));
    match (identity, fields.next()) {
        (Some((major, minor)), None) => Ok(libc::makedev(major, minor)),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "RTC device identity unavailable")),
    }
}

fn identity() -> io::Result<libc::dev_t> {
    if !requested()? {
        return Err(io::Error::other("The running kernel has no secure RTC offset contract"));
    }
    let node = Path::new(PMIC_NODE);
    if node.join("allow-set-time").try_exists()? || node.join("nvmem-cells").try_exists()? {
        return Err(io::Error::other("Conflicting RTC direct-write or NVMEM contract"));
    }
    if !matches_node()? {
        return Err(io::Error::other("RTC0 is not the measured PMK secure RTC"));
    }
    let dev = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(Path::new(RTC_CLASS).join("dev"))?;
    parse_identity(&bounded_read(&dev, 31)?)
}

fn admitted(metadata: &Metadata, expected: libc::dev_t) -> bool {
    metadata.file_type().is_char_device() && metadata.uid() == 0
        && metadata.mode() & 0o002 == 0 && metadata.rdev() == expected
}

pub(super) struct Device {
    file: File,
    writable: bool,
}

impl Device {
    pub(super) fn open(writable: bool) -> io::Result<Self> {
        let expected = identity()?;
        if !admitted(&fs::symlink_metadata(DEVICE)?, expected) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "RTC character device changed"));
        }
        let mut options = OpenOptions::new();
        options.read(true).write(writable).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        for attempt in 0..21 {
            match options.open(DEVICE) {
                Ok(file) => {
                    if !admitted(&file.metadata()?, expected) || identity()? != expected {
                        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "RTC character device changed"));
                    }
                    return Ok(Self { file, writable });
                }
                Err(error) if error.raw_os_error() == Some(libc::EBUSY) && attempt < 20 => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("Cannot open the admitted RTC device"))
    }
}

impl Rtc for Device {
    fn read(&mut self) -> io::Result<Option<i64>> {
        let mut value = MaybeUninit::<Calendar>::zeroed();
        if unsafe { libc::ioctl(self.file.as_raw_fd(), RTC_RD_TIME, value.as_mut_ptr()) } < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::ENODATA) {
                return Ok(None);
            }
            return Err(io::Error::new(error.kind(), "RTC read failed; no write attempted"));
        }
        unsafe { value.assume_init() }.epoch().map(Some)
    }

    fn write(&mut self, utc: i64) -> io::Result<()> {
        if !self.writable {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut value = Calendar::from_epoch(utc)?;
        if unsafe { libc::ioctl(self.file.as_raw_fd(), RTC_SET_TIME, &mut value) } != 0 {
            return Err(io::Error::other("Secure RTC write failed; persistence is not confirmed"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_the_rtc_class_device_number_syntax() {
        let device = parse_identity(b"253:0\n").unwrap();
        assert_eq!((libc::major(device), libc::minor(device)), (253, 0));
        let invalid: &[&[u8]] = &[b"", b"253", b":0\n", b"253:0:7\n", b"-1:0\n", b"1:0\n\n", b"4294967296:0"];
        for bytes in invalid {
            assert!(parse_identity(bytes).is_err());
        }
    }
}
