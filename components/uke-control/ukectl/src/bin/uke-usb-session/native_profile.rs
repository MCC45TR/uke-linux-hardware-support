// SPDX-License-Identifier: MIT
//! Kernel-owned FunctionFS descriptors, with compatibility for earlier kernels.
use super::{adb, mtp};
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsRawFd;

// FUNCTIONFS_SELECT_PROFILE, _IOW('g', 135, __u32) on Linux arm64.
const SELECT: libc::c_ulong = 0x40046787;

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub(super) enum Profile {
    Mtp = 0x554b0001,
    Ptp = 0x554b0002,
    Adb = 0x554b0003,
}

impl Profile {
    pub(super) fn select(kind: &str, ptp: bool) -> io::Result<Self> {
        match (kind, ptp) {
            ("adb", _) => Ok(Self::Adb),
            ("mtp", true) => Ok(Self::Ptp),
            ("mtp", false) => Ok(Self::Mtp),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }

    pub(super) fn install(self, ep: &mut File) -> io::Result<()> {
        let value = self as u32;
        // The ioctl consumes a single u32 synchronously on the open ep0.
        let result = unsafe { libc::ioctl(ep.as_raw_fd(), SELECT, &value) };
        let status = if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        };
        self.finish(ep, status)
    }

    fn finish(self, ep: &mut impl Write, status: io::Result<()>) -> io::Result<()> {
        match status {
            Ok(()) => return Ok(()),
            Err(e) if e.raw_os_error() == Some(libc::ENOTTY) => {}
            Err(e) => return Err(e),
        }
        // Old kernels have no profile selector. Keep each ep0 record atomic.
        let descriptors = if self == Self::Adb {
            adb::descriptors()
        } else {
            mtp::descriptors()
        };
        let mut strings = Vec::with_capacity(22);
        for n in [2u32, 22, 1, 1] {
            strings.extend(n.to_le_bytes());
        }
        strings.extend(b"\x09\x04");
        strings.extend(match self {
            Self::Adb => b"ADB\0",
            Self::Ptp => b"PTP\0",
            Self::Mtp => b"MTP\0",
        });
        for record in [descriptors, strings] {
            if ep.write(&record)? != record.len() {
                return Err(io::ErrorKind::WriteZero.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_selection_never_replays_after_refusal() {
        let mut bytes = Vec::new();
        for p in [Profile::Mtp, Profile::Ptp, Profile::Adb] {
            p.finish(&mut bytes, Ok(())).unwrap();
            for code in [
                libc::EPERM,
                libc::EBUSY,
                libc::EINVAL,
                libc::ENOMEM,
                libc::EIO,
            ] {
                let e = p
                    .finish(&mut bytes, Err(io::Error::from_raw_os_error(code)))
                    .unwrap_err();
                assert_eq!(e.raw_os_error(), Some(code));
            }
        }
        assert!(bytes.is_empty());
        assert!(Profile::select("unknown", false).is_err());
    }

    #[test]
    fn old_kernel_keeps_all_three_profiles() {
        for (kind, ptp, label, id) in [
            ("mtp", false, b"MTP", 1),
            ("mtp", true, b"PTP", 2),
            ("adb", true, b"ADB", 3),
        ] {
            let p = Profile::select(kind, ptp).unwrap();
            assert_eq!(p as u32, 0x554b0000 + id);
            let mut bytes = Vec::new();
            p.finish(&mut bytes, Err(io::Error::from_raw_os_error(libc::ENOTTY)))
                .unwrap();
            let d = if kind == "adb" {
                adb::descriptors()
            } else {
                mtp::descriptors()
            };
            assert_eq!(&bytes[..d.len()], &d);
            assert_eq!(bytes.len(), d.len() + 22);
            assert_eq!(&bytes[d.len() + 18..d.len() + 21], label);
            assert_eq!(bytes.last(), Some(&0));
        }
    }
}
