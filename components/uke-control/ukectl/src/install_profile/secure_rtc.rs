// SPDX-License-Identifier: MIT

use std::io;
use std::mem::MaybeUninit;

use super::clock_floor::ClockSample;

const FIRST_UTC: i64 = 1_577_836_800;
const LAST_UTC: i64 = 4_102_444_800;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Calendar {
    second: libc::c_int,
    minute: libc::c_int,
    hour: libc::c_int,
    day: libc::c_int,
    month: libc::c_int,
    year: libc::c_int,
    weekday: libc::c_int,
    yearday: libc::c_int,
    dst: libc::c_int,
}

impl Calendar {
    pub(super) fn epoch(self) -> io::Result<i64> {
        if !(120..200).contains(&self.year) || !(0..12).contains(&self.month) || !(1..=31).contains(&self.day)
            || !(0..24).contains(&self.hour) || !(0..60).contains(&self.minute) || !(0..60).contains(&self.second)
        {
            return Err(invalid("Invalid RTC calendar"));
        }
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = self.year;
        tm.tm_mon = self.month;
        tm.tm_mday = self.day;
        tm.tm_hour = self.hour;
        tm.tm_min = self.minute;
        tm.tm_sec = self.second;
        let epoch = unsafe { libc::timegm(&mut tm) };
        let round_trip = calendar_from_epoch(epoch)?;
        if (round_trip.year, round_trip.month, round_trip.day, round_trip.hour, round_trip.minute, round_trip.second)
            != (self.year, self.month, self.day, self.hour, self.minute, self.second)
        {
            return Err(invalid("RTC calendar does not round-trip as UTC"));
        }
        bounds(epoch)?;
        Ok(epoch)
    }

    pub(super) fn from_epoch(epoch: i64) -> io::Result<Self> {
        bounds(epoch)?;
        let input = calendar_from_epoch(epoch)?;
        if input.epoch()? != epoch {
            return Err(invalid("RTC UTC encoding differs"));
        }
        Ok(input)
    }
}

fn calendar_from_epoch(epoch: libc::time_t) -> io::Result<Calendar> {
    let mut output = MaybeUninit::<libc::tm>::uninit();
    if unsafe { libc::gmtime_r(&epoch, output.as_mut_ptr()) }.is_null() {
        return Err(invalid("Cannot encode RTC UTC"));
    }
    let tm = unsafe { output.assume_init() };
    Ok(Calendar {
        second: tm.tm_sec, minute: tm.tm_min, hour: tm.tm_hour, day: tm.tm_mday, month: tm.tm_mon,
        year: tm.tm_year, weekday: tm.tm_wday, yearday: tm.tm_yday, dst: 0,
    })
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn bounds(utc: i64) -> io::Result<()> {
    if !(FIRST_UTC..LAST_UTC).contains(&utc) {
        return Err(invalid("RTC UTC is outside 2020-2099"));
    }
    Ok(())
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    Deferred,
    Correct,
    Written,
}

pub(super) trait Rtc {
    fn read(&mut self) -> io::Result<Option<i64>>;
    fn write(&mut self, utc: i64) -> io::Result<()>;
}

pub(super) fn synchronize(device: &mut impl Rtc, mut clock: impl FnMut() -> io::Result<ClockSample>) -> io::Result<Outcome> {
    let first = clock()?;
    if !first.synchronized {
        return Ok(Outcome::Deferred);
    }
    bounds(first.now.seconds)?;
    if let Some(previous) = device.read()? {
        bounds(previous)?;
        if previous.abs_diff(first.now.seconds) <= 1 {
            return Ok(Outcome::Correct);
        }
    }
    let authorized = clock()?;
    bounds(authorized.now.seconds)?;
    if !authorized.synchronized || !(first.now.seconds..=first.now.seconds + 2).contains(&authorized.now.seconds) {
        return Err(invalid("System time or synchronization changed before RTC write"));
    }
    device.write(authorized.now.seconds)?;
    let after = clock()?;
    bounds(after.now.seconds)?;
    let verified = device.read()?;
    let readback = verified.filter(|_| {
        after.synchronized && (authorized.now.seconds..=authorized.now.seconds + 3).contains(&after.now.seconds)
    }).ok_or_else(|| invalid("RTC write could not be verified against synchronized UTC"))?;
    bounds(readback)?;
    if readback.abs_diff(after.now.seconds) > 2 || readback < authorized.now.seconds - 1 {
        return Err(invalid("RTC readback differs from synchronized UTC"));
    }
    Ok(Outcome::Written)
}

pub(super) fn check(device: &mut impl Rtc, clock: impl FnOnce() -> io::Result<ClockSample>) -> io::Result<()> {
    let sample = clock()?;
    bounds(sample.now.seconds)?;
    let stored = device.read()?.ok_or_else(|| invalid("RTC calendar is uninitialized; trusted UTC provisioning is pending"))?;
    bounds(stored)?;
    if stored.abs_diff(sample.now.seconds) > 2 {
        return Err(invalid("RTC calendar differs from the system clock"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::clock_floor::Timestamp;

    const NOW: i64 = 1_793_730_000;

    fn sample(seconds: i64, synchronized: bool) -> io::Result<ClockSample> {
        Ok(ClockSample { now: Timestamp { seconds, nanos: 0 }, synchronized })
    }

    #[derive(Default)]
    struct Device {
        time: Option<i64>,
        reads: usize,
        writes: usize,
        refuse_read: bool,
        refuse_write: bool,
        misreport_write: bool,
    }

    impl Rtc for Device {
        fn read(&mut self) -> io::Result<Option<i64>> {
            self.reads += 1;
            if self.refuse_read { Err(io::Error::other("fixture read failure")) } else { Ok(self.time) }
        }

        fn write(&mut self, utc: i64) -> io::Result<()> {
            self.writes += 1;
            if self.refuse_write {
                return Err(io::Error::other("fixture write failure"));
            }
            self.time = Some(if self.misreport_write { utc + 5 } else { utc });
            Ok(())
        }
    }

    #[test]
    fn keeps_exact_calendar_layout_and_rejects_normalized_invalid_dates() {
        assert_eq!(std::mem::size_of::<Calendar>(), 36);
        for epoch in [FIRST_UTC, NOW, 1_709_164_800, LAST_UTC - 1] {
            assert_eq!(Calendar::from_epoch(epoch).unwrap().epoch().unwrap(), epoch);
        }
        for epoch in [0, FIRST_UTC - 1, LAST_UTC, i64::MAX] {
            assert!(Calendar::from_epoch(epoch).is_err());
        }
        let calendar = Calendar::from_epoch(NOW).unwrap();
        for invalid in [
            Calendar { month: 12, ..calendar },
            Calendar { year: 123, month: 1, day: 29, ..calendar },
            Calendar { month: 3, day: 31, ..calendar },
            Calendar { second: 60, ..calendar },
        ] {
            assert!(invalid.epoch().is_err());
        }
    }

    #[test]
    fn secure_rtc_requires_stable_synchronized_utc_and_verified_readback() {
        let mut device = Device::default();
        let synchronized = || sample(NOW, true);
        assert_eq!(synchronize(&mut device, || sample(NOW, false)).unwrap(), Outcome::Deferred);
        assert_eq!((device.reads, device.writes), (0, 0));
        assert!(check(&mut device, synchronized).is_err());
        assert_eq!(synchronize(&mut device, synchronized).unwrap(), Outcome::Written);
        assert_eq!(synchronize(&mut device, synchronized).unwrap(), Outcome::Correct);
        assert_eq!((device.writes, device.time), (1, Some(NOW)));
        check(&mut device, || sample(NOW, false)).unwrap();
        for (second, synced) in [(NOW - 1, true), (NOW + 3, true), (NOW, false)] {
            let mut device = Device::default();
            let mut times = [(NOW, true), (second, synced)].into_iter();
            assert!(synchronize(&mut device, || {
                let (time, quality) = times.next().unwrap();
                sample(time, quality)
            }).is_err());
            assert_eq!(device.writes, 0);
        }
        let mut bad_read = Device { refuse_read: true, ..Device::default() };
        assert!(synchronize(&mut bad_read, synchronized).is_err());
        assert_eq!(bad_read.writes, 0);
        let mut bad_write = Device { refuse_write: true, ..Device::default() };
        assert!(synchronize(&mut bad_write, synchronized).is_err());
        let mut bad_readback = Device { misreport_write: true, ..Device::default() };
        assert!(synchronize(&mut bad_readback, synchronized).is_err());
        assert!(check(&mut bad_readback, synchronized).is_err());
    }
}
