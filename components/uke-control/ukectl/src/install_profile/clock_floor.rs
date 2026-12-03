// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;

use super::stored::Directory;

const FLOOR: &CStr = c"clock-floor";
pub(super) const UTC_BEGIN: libc::time_t = 1_793_577_600;
pub(super) const UTC_END: libc::time_t = 4_102_444_800;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct Timestamp {
    pub(super) seconds: libc::time_t,
    pub(super) nanos: libc::c_long,
}

impl From<Timestamp> for libc::timespec {
    fn from(value: Timestamp) -> Self {
        Self { tv_sec: value.seconds, tv_nsec: value.nanos }
    }
}

impl Timestamp {
    fn validate(self) -> io::Result<Self> {
        if !(UTC_BEGIN..UTC_END).contains(&self.seconds) || !(0..1_000_000_000).contains(&self.nanos) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Clock floor is outside supported bounds"));
        }
        Ok(self)
    }
}

#[derive(Clone, Copy)]
pub(super) struct ClockSample {
    pub(super) now: Timestamp,
    pub(super) synchronized: bool,
}

pub(super) fn clock_time(clock: libc::clockid_t) -> io::Result<Timestamp> {
    let mut clock_reading = MaybeUninit::<libc::timespec>::uninit();
    if unsafe { libc::clock_gettime(clock, clock_reading.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let time = unsafe { clock_reading.assume_init() };
    Ok(Timestamp { seconds: time.tv_sec, nanos: time.tv_nsec })
}

pub(super) fn sample() -> io::Result<ClockSample> {
    let now = clock_time(libc::CLOCK_REALTIME)?;
    // A zero modes field queries kernel time state without applying a correction.
    let mut status: libc::timex = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::adjtimex(&mut status) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ClockSample { now, synchronized: status.status & libc::STA_UNSYNC == 0 && result != libc::TIME_ERROR })
}

fn stored_floor(directory: &Directory) -> io::Result<Option<(File, Timestamp)>> {
    let Some(file) = directory.optional_file(FLOOR, libc::O_RDONLY)? else {
        return Ok(None);
    };
    let metadata = file.metadata()?;
    if metadata.len() != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "Invalid clock-floor state"));
    }
    let stored = Timestamp { seconds: metadata.mtime(), nanos: metadata.mtime_nsec() }.validate()?;
    Ok(Some((file, stored)))
}

pub(super) fn save(directory: &Directory, sample: ClockSample) -> io::Result<bool> {
    if !sample.synchronized {
        return Ok(false);
    }
    let now = sample.now.validate()?;
    let output = if let Some((checked, previous)) = stored_floor(directory)? {
        if previous >= now {
            return Ok(false);
        }
        let output = directory.file(FLOOR, libc::O_WRONLY)?;
        let original = checked.metadata()?;
        let current = output.metadata()?;
        if current.dev() != original.dev() || current.ino() != original.ino() || current.len() != 0
            || current.mtime() != previous.seconds || current.mtime_nsec() != previous.nanos
        {
            return Err(io::Error::other("Clock-floor state changed"));
        }
        output
    } else {
        directory.file(FLOOR, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?
    };
    let stamps = [libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT }, now.into()];
    if unsafe { libc::futimens(output.as_raw_fd(), stamps.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    output.sync_all()?;
    directory.sync()?;
    Ok(true)
}

pub(super) fn restore(
    directory: &Directory,
    sample: ClockSample,
    set_time: impl FnOnce(Timestamp) -> io::Result<()>,
) -> io::Result<bool> {
    let Some((_, saved)) = stored_floor(directory)? else {
        return Ok(false);
    };
    if sample.now >= saved {
        return Ok(false);
    }
    set_time(saved)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    fn synthetic(seconds: libc::time_t, nanos: libc::c_long, synchronized: bool) -> ClockSample {
        ClockSample { now: Timestamp { seconds, nanos }, synchronized }
    }

    #[test]
    fn saves_only_synchronized_mtime_and_restores_only_forward() {
        let root = Scratch::new();
        let state = root.directory();
        let unavailable = synthetic(0, 0, false);
        let exact = synthetic(UTC_BEGIN + 80_000, 123_456_789, true);
        assert!(!restore(&state, unavailable, |_| panic!("no saved state")).unwrap());
        assert!(!save(&state, synthetic(exact.now.seconds, 0, false)).unwrap());
        assert!(save(&state, exact).unwrap());
        assert_eq!(fs::metadata(root.0.join("clock-floor")).unwrap().len(), 0);
        assert!(!save(&state, exact).unwrap());
        assert!(!save(&state, synthetic(exact.now.seconds, 123_456_788, true)).unwrap());
        assert!(restore(&state, unavailable, |saved| {
            assert_eq!(saved, exact.now);
            Ok(())
        }).unwrap());
        assert!(!restore(&state, exact, |_| panic!("already at the saved time")).unwrap());
        assert!(restore(&state, unavailable, |_| Err(io::Error::other("fixture failure"))).is_err());
        let later = synthetic(exact.now.seconds, 123_456_790, true);
        let before = fs::metadata(root.0.join("clock-floor")).unwrap().ino();
        assert!(save(&state, later).unwrap());
        assert_eq!(fs::metadata(root.0.join("clock-floor")).unwrap().ino(), before);
        assert_eq!(stored_floor(&state).unwrap().unwrap().1, later.now);
    }

    #[test]
    fn rejects_unsafe_clock_floor_state_and_values_outside_bounds() {
        let root = Scratch::new();
        let state = root.directory();
        for invalid in [synthetic(UTC_BEGIN - 1, 0, true), synthetic(UTC_END, 0, true), synthetic(UTC_BEGIN, 1_000_000_000, true)] {
            assert!(save(&state, invalid).is_err());
        }
        let valid = synthetic(UTC_BEGIN, 0, true);
        let path = root.0.join("clock-floor");
        let outside = root.0.join("outside");
        fs::write(&outside, b"preserved").unwrap();
        symlink(&outside, &path).unwrap();
        assert!(save(&state, valid).is_err());
        fs::remove_file(&path).unwrap();
        fs::hard_link(&outside, &path).unwrap();
        assert!(stored_floor(&state).is_err());
        fs::remove_file(&path).unwrap();
        fs::write(&path, b"unexpected contents").unwrap();
        assert!(stored_floor(&state).is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"preserved");
    }
}
