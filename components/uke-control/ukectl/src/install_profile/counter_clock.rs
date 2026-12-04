// SPDX-License-Identifier: MIT

use std::io;

const FIRST_UTC: i64 = 1_577_836_800;
const LAST_UTC: i64 = 4_102_444_800;
const SECOND: u64 = 1_000_000_000;
const MAGIC: [u8; 8] = *b"UKERTC\x01\0";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Record {
    counter: u32,
    utc: i64,
}

impl Record {
    fn new(counter: u32, utc: i64) -> io::Result<Self> {
        utc_bounds(utc)?;
        Ok(Self { counter, utc })
    }

    fn mapped(self, counter: u32) -> io::Result<i64> {
        let elapsed = counter.checked_sub(self.counter)
            .ok_or_else(|| invalid("RTC counter reset or wrapped; trusted reprovisioning required"))?;
        let utc = self.utc + i64::from(elapsed);
        if utc >= LAST_UTC {
            return Err(invalid("Counter clock UTC exceeds supported range"));
        }
        Ok(utc)
    }

    pub(super) fn encode(self) -> [u8; 32] {
        let mut data = [0; 32];
        data[..8].copy_from_slice(&MAGIC);
        data[8..16].copy_from_slice(&u64::from(self.counter).to_le_bytes());
        data[16..24].copy_from_slice(&self.utc.to_le_bytes());
        let checksum = crc32(&data[..24]);
        data[24..28].copy_from_slice(&checksum.to_le_bytes());
        data
    }

    pub(super) fn decode(data: &[u8; 32]) -> io::Result<Self> {
        let expected = u32::from_le_bytes(data[24..28].try_into().unwrap());
        if data[..8] != MAGIC || data[28..] != [0; 4] || crc32(&data[..24]) != expected {
            return Err(invalid("Invalid private counter clock record format/checksum"));
        }
        let counter = u32::try_from(u64::from_le_bytes(data[8..16].try_into().unwrap()))
            .map_err(|_| invalid("Invalid private counter clock anchor bounds"))?;
        let utc = i64::from_le_bytes(data[16..24].try_into().unwrap());
        Self::new(counter, utc).map_err(|_| invalid("Invalid private counter clock anchor bounds"))
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut checksum = u32::MAX;
    for &byte in bytes {
        checksum ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (checksum & 1).wrapping_neg();
            checksum = (checksum >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !checksum
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn utc_bounds(value: i64) -> io::Result<()> {
    if !(FIRST_UTC..LAST_UTC).contains(&value) {
        return Err(invalid("Counter clock UTC outside supported bounds"));
    }
    Ok(())
}

pub(super) struct Sample {
    pub(super) utc: i64,
    pub(super) boot_ns: u64,
    pub(super) synchronized: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    Deferred,
    Unchanged,
    Saved,
    Restored,
}

pub(super) trait CounterClock {
    fn clock(&mut self) -> io::Result<Sample>;
    fn read_counter(&mut self) -> io::Result<u32>;
    fn wait_for_tick(&mut self);
}

pub(super) trait AnchorStore {
    fn read_for_sync(&mut self) -> io::Result<Option<Record>>;
    fn save(&mut self, record: Record) -> io::Result<()>;
}

fn elapsed_at_most(earlier: &Sample, later: &Sample, limit: u64) -> bool {
    later.boot_ns.checked_sub(earlier.boot_ns).is_some_and(|elapsed| elapsed <= limit)
}

fn pair_ok(earlier: &Sample, later: &Sample, synchronized: bool) -> io::Result<()> {
    utc_bounds(earlier.utc)?;
    utc_bounds(later.utc)?;
    if !elapsed_at_most(earlier, later, SECOND) || !(earlier.utc..=earlier.utc + 2).contains(&later.utc) {
        return Err(invalid("System clock changed during RTC counter sampling"));
    }
    if synchronized && !(earlier.synchronized && later.synchronized) {
        return Err(invalid("Trusted UTC changed during counter clock provisioning"));
    }
    Ok(())
}

fn advancing(source: &mut impl CounterClock) -> io::Result<()> {
    let first = source.read_counter()?;
    for _ in 0..6 {
        source.wait_for_tick();
        let next = source.read_counter()?;
        match next.checked_sub(first) {
            Some(0) => (),
            Some(1..=3) => return Ok(()),
            _ => return Err(invalid("PMIC counter changed discontinuously")),
        }
    }
    Err(invalid("PMIC counter did not advance; no clock change authorized"))
}

pub(super) fn synchronize(source: &mut impl CounterClock, store: &mut impl AnchorStore) -> io::Result<Outcome> {
    if !source.clock()?.synchronized {
        return Ok(Outcome::Deferred);
    }
    advancing(source)?;
    let before = source.clock()?;
    let counter = source.read_counter()?;
    let after = source.clock()?;
    pair_ok(&before, &after, true)?;
    let next = Record::new(counter, after.utc)?;
    if store.read_for_sync()?.and_then(|record| record.mapped(counter).ok())
        .is_some_and(|previous| previous.abs_diff(after.utc) <= 1)
    {
        return Ok(Outcome::Unchanged);
    }
    let authorized = source.clock()?;
    pair_ok(&after, &authorized, true)?;
    if next.mapped(source.read_counter()?)?.abs_diff(authorized.utc) > 2 {
        return Err(invalid("Counter clock sample differs before persistence"));
    }
    store.save(next)?;
    let verified = store.read_for_sync()?;
    let final_sample = source.clock()?;
    pair_ok(&authorized, &final_sample, true)?;
    if verified != Some(next) || next.mapped(source.read_counter()?)?.abs_diff(final_sample.utc) > 2 {
        return Err(invalid("Counter clock persistence could not be verified against trusted UTC"));
    }
    Ok(Outcome::Saved)
}

pub(super) fn restore<Source: CounterClock>(
    record: Record,
    source: &mut Source,
    set_time: impl FnOnce(&mut Source, i64) -> io::Result<()>,
) -> io::Result<Outcome> {
    let first = source.clock()?;
    if first.synchronized {
        return Ok(Outcome::Deferred);
    }
    advancing(source)?;
    let before = source.clock()?;
    if before.synchronized {
        return Ok(Outcome::Deferred);
    }
    if !(0..LAST_UTC).contains(&before.utc) {
        return Err(invalid("Invalid startup system clock"));
    }
    if !elapsed_at_most(&first, &before, 3 * SECOND) {
        return Err(invalid("Counter clock restore took too long"));
    }
    let target = record.mapped(source.read_counter()?)?;
    if before.utc >= target - 1 {
        return Ok(Outcome::Unchanged);
    }
    let authorized = source.clock()?;
    if authorized.synchronized {
        return Ok(Outcome::Deferred);
    }
    if !(0..LAST_UTC).contains(&authorized.utc) {
        return Err(invalid("Invalid system clock before counter restore"));
    }
    if !elapsed_at_most(&before, &authorized, SECOND) || !(before.utc..=before.utc + 2).contains(&authorized.utc) {
        return Err(invalid("System clock changed before counter restore"));
    }
    let fresh = record.mapped(source.read_counter()?)?;
    if authorized.utc >= fresh - 1 {
        return Ok(Outcome::Unchanged);
    }
    set_time(source, fresh)?;
    let after = source.clock()?;
    utc_bounds(after.utc)?;
    if !elapsed_at_most(&authorized, &after, 2 * SECOND) || record.mapped(source.read_counter()?)?.abs_diff(after.utc) > 2 {
        return Err(invalid("Restored counter clock differs from readback"));
    }
    Ok(Outcome::Restored)
}

pub(super) fn check(record: Record, source: &mut impl CounterClock) -> io::Result<()> {
    advancing(source)?;
    let before = source.clock()?;
    let value = source.read_counter()?;
    let after = source.clock()?;
    pair_ok(&before, &after, false)?;
    if record.mapped(value)?.abs_diff(after.utc) > 2 {
        return Err(invalid("Counter-derived UTC differs from the current system clock"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: i64 = 1_793_826_000;
    const RECORD: Record = Record { counter: 1000, utc: UTC };

    #[derive(Default)]
    struct Store {
        record: Option<Record>,
        writes: usize,
        corrupt_readback: bool,
    }

    impl AnchorStore for Store {
        fn read_for_sync(&mut self) -> io::Result<Option<Record>> {
            if self.corrupt_readback && self.writes > 0 {
                return Ok(None);
            }
            Ok(self.record)
        }

        fn save(&mut self, record: Record) -> io::Result<()> {
            self.record = Some(record);
            self.writes += 1;
            Ok(())
        }
    }

    struct Model {
        elapsed: u64,
        wall: i64,
        synchronized: bool,
        counter: fn(u32) -> u32,
        samples: usize,
        sample_fault: fn(usize, &mut Sample),
        reads: usize,
        sets: usize,
    }

    impl Model {
        fn new(synchronized: bool) -> Self {
            Self {
                elapsed: 0, wall: UTC, synchronized, counter: |seconds| 1000 + seconds,
                samples: 0, sample_fault: |_, _| {}, reads: 0, sets: 0,
            }
        }

        fn set(&mut self, time: i64) -> io::Result<()> {
            self.wall = time - (self.elapsed / SECOND) as i64;
            self.sets += 1;
            Ok(())
        }
    }

    impl CounterClock for Model {
        fn clock(&mut self) -> io::Result<Sample> {
            let mut sample = Sample {
                utc: self.wall + (self.elapsed / SECOND) as i64,
                boot_ns: 5 * SECOND + self.elapsed,
                synchronized: self.synchronized,
            };
            (self.sample_fault)(self.samples, &mut sample);
            self.samples += 1;
            Ok(sample)
        }

        fn read_counter(&mut self) -> io::Result<u32> {
            self.reads += 1;
            Ok((self.counter)((self.elapsed / SECOND) as u32))
        }

        fn wait_for_tick(&mut self) {
            self.elapsed += SECOND / 4;
        }
    }

    #[test]
    fn keeps_the_exact_counter_anchor_wire_format_and_bounds() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let wire = RECORD.encode();
        assert_eq!(wire, *b"UKERTC\x01\0\xe8\x03\0\0\0\0\0\0\xd0\x9c\xeb\x6a\0\0\0\0\x2a\x1a\xbc\xa7\0\0\0\0");
        assert_eq!(Record::decode(&wire).unwrap(), RECORD);
        for byte in 0..wire.len() {
            for bit in 0..8 {
                let mut damaged = wire;
                damaged[byte] ^= 1 << bit;
                assert!(Record::decode(&damaged).is_err());
            }
        }
        let mut invalid_counter = wire;
        invalid_counter[12] = 1;
        let checksum = crc32(&invalid_counter[..24]);
        invalid_counter[24..28].copy_from_slice(&checksum.to_le_bytes());
        assert!(Record::decode(&invalid_counter).is_err());
        assert!(Record::new(0, FIRST_UTC - 1).is_err());
        assert!(Record::new(0, LAST_UTC).is_err());
        assert!(RECORD.mapped(999).is_err());
        assert_eq!(RECORD.mapped(1060).unwrap(), UTC + 60);
        assert!(Record::new(0, LAST_UTC - 1).unwrap().mapped(1).is_err());
    }

    #[test]
    fn persists_only_a_stable_synchronized_counter_anchor() {
        let mut clock = Model::new(false);
        let mut store = Store::default();
        assert_eq!(synchronize(&mut clock, &mut store).unwrap(), Outcome::Deferred);
        assert_eq!((clock.reads, store.writes), (0, 0));
        clock.synchronized = true;
        assert_eq!(synchronize(&mut clock, &mut store).unwrap(), Outcome::Saved);
        assert_eq!(store.record, Some(Record { counter: 1001, utc: UTC + 1 }));
        assert_eq!(synchronize(&mut clock, &mut store).unwrap(), Outcome::Unchanged);
        store.record = Some(Record { counter: 2000, utc: UTC });
        assert_eq!(synchronize(&mut clock, &mut store).unwrap(), Outcome::Saved);
        assert_eq!(store.writes, 2);
        let invalid_counters: [fn(u32) -> u32; 3] = [|_| 1000, |seconds| 1000 - seconds, |seconds| 1000 + 4 * seconds];
        for counter in invalid_counters {
            let mut clock = Model::new(true);
            clock.counter = counter;
            let mut store = Store::default();
            assert!(synchronize(&mut clock, &mut store).is_err());
            assert_eq!(store.writes, 0);
        }
        let mut clock = Model::new(true);
        clock.sample_fault = |number, sample| {
            if number == 2 { sample.synchronized = false; }
        };
        let mut store = Store::default();
        assert!(synchronize(&mut clock, &mut store).is_err());
        assert_eq!(store.writes, 0);
        let mut clock = Model::new(true);
        store.corrupt_readback = true;
        assert!(synchronize(&mut clock, &mut store).is_err());
        assert_eq!(store.writes, 1);
    }

    #[test]
    fn restores_forward_only_and_verifies_the_injected_clock_readback() {
        let mut offline = Model::new(false);
        offline.wall = 0;
        assert_eq!(restore(RECORD, &mut offline, Model::set).unwrap(), Outcome::Restored);
        assert_eq!(offline.sets, 1);
        check(RECORD, &mut offline).unwrap();
        assert_eq!(restore(RECORD, &mut offline, Model::set).unwrap(), Outcome::Unchanged);
        assert_eq!(offline.sets, 1);
        let mut online = Model::new(true);
        assert_eq!(restore(RECORD, &mut online, Model::set).unwrap(), Outcome::Deferred);
        assert_eq!((online.reads, online.sets), (0, 0));
        let mut changing = Model::new(false);
        changing.wall = UTC - 5000;
        changing.sample_fault = |number, sample| {
            if number == 2 { sample.utc -= 1; }
        };
        assert!(restore(RECORD, &mut changing, Model::set).is_err());
        assert_eq!(changing.sets, 0);
        let mut stale = Model::new(false);
        stale.wall = UTC - 5000;
        assert!(restore(RECORD, &mut stale, |_, _| Ok(())).is_err());
        let mut reset = Model::new(false);
        reset.wall = UTC - 5000;
        assert!(restore(Record { counter: 2000, utc: UTC }, &mut reset, Model::set).is_err());
        assert_eq!(reset.sets, 0);
    }
}
