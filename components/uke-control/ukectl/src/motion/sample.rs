// SPDX-License-Identifier: MIT

pub(super) const MAXIMUM_AGE_USEC: u64 = 1_500_000;
pub(super) type Vector = [f64; 3];

pub(super) const CHANNEL_NAMES: [&str; 7] = [
    "in_gravity_x", "in_gravity_y", "in_gravity_z", "in_accel_linear_x",
    "in_accel_linear_y", "in_accel_linear_z", "in_timestamp",
];

pub(super) fn trimmed(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\r', '\n'])
}

pub(super) fn unsigned(text: &str) -> Option<u32> {
    let text = trimmed(text);
    text.bytes().all(|byte| byte.is_ascii_digit()).then(|| text.parse().ok()).flatten()
}

pub(super) fn scalar(text: &str) -> Option<f64> {
    let text = trimmed(text);
    if text.starts_with('+') { return None; }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

#[derive(Clone, Copy)]
pub(super) struct Mount([Vector; 3]);

impl Mount {
    pub(super) fn parse(text: &str) -> Option<Self> {
        if text.len() > 512 { return None; }
        let mut values = text.split(';');
        let mut rows = [[0.0; 3]; 3];
        for row in &mut rows {
            let mut columns = values.next()?.split(',');
            for value in row { *value = scalar(columns.next()?)?; }
            if columns.next().is_some() { return None; }
        }
        if values.next().is_some() { return None; }
        for (i, row) in rows.iter().enumerate() {
            for (j, other) in rows.iter().enumerate() {
                let dot: f64 = row.iter().zip(other).map(|(a, b)| a * b).sum();
                let expected = if i == j { 1.0 } else { 0.0 };
                if !dot.is_finite() || (dot - expected).abs() > 0.0001 { return None; }
            }
        }
        Some(Self(rows))
    }

    fn gravity(self, vector: Vector) -> Vector {
        self.0.map(|row| row.into_iter().zip(vector).map(|(axis, component)| axis * component).sum())
    }
}

#[derive(Clone, Copy)]
pub(super) struct ScanType {
    bits: u32,
    storage: usize,
    shift: u32,
    big_endian: bool,
    signed: bool,
}

impl ScanType {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let text = trimmed(text);
        if text.len() < 7 || text.len() > 48 { return None; }
        let (byte_order, rest) = text.split_once(':')?;
        let big_endian = match byte_order { "be" => true, "le" => false, _ => return None };
        let signed = match rest.as_bytes().first()? { b's' => true, b'u' => false, _ => return None };
        let (bits, format) = rest[1..].split_once('/')?;
        let bits = unsigned(bits)?;
        let (storage, shift) = match format.split_once(">>") {
            Some((storage, shift)) => (unsigned(storage)?, unsigned(shift)?),
            None => (unsigned(format)?, 0),
        };
        if !(1..=64).contains(&bits) || shift > 63 || !matches!(storage, 8 | 16 | 32 | 64)
            || bits + shift > storage
        {
            return None;
        }
        Some(Self { bits, storage: (storage / 8) as usize, shift, big_endian, signed })
    }

    fn read(self, bytes: &[u8]) -> Option<i64> {
        if bytes.len() != self.storage { return None; }
        let unsigned = bytes.iter().enumerate().fold(0_u64, |value, (index, &byte)| {
            let order = if self.big_endian { self.storage - 1 - index } else { index };
            value | (u64::from(byte) << (8 * order))
        });
        let mask = u64::MAX >> (64 - self.bits);
        let raw = (unsigned >> self.shift) & mask;
        if self.signed {
            let extend = 64 - self.bits;
            Some(((raw << extend) as i64) >> extend)
        } else {
            i64::try_from(raw).ok()
        }
    }
}

#[derive(Clone)]
pub(super) struct Channel {
    pub(super) name: String,
    pub(super) index: u32,
    pub(super) scan: ScanType,
}

pub(super) struct Layout {
    channels: Vec<(usize, usize, ScanType)>,
    pub(super) bytes: usize,
}

pub(super) struct Packet {
    pub(super) gravity: Vector,
    pub(super) timestamp_usec: u64,
}

impl Layout {
    pub(super) fn make(mut channels: Vec<Channel>) -> Option<Self> {
        if !(4..=7).contains(&channels.len()) { return None; }
        channels.sort_unstable_by_key(|channel| channel.index);
        let mut result = Vec::with_capacity(channels.len());
        let mut seen_channels = 0_u8;
        let mut seen_indices = 0_u32;
        let mut bytes = 0_usize;
        let mut alignment = 1;
        for Channel { name, index, scan } in channels {
            let kind = CHANNEL_NAMES.iter().position(|&known| known == name)?;
            let index_mask = 1_u32.checked_shl(index)?;
            let channel_mask = 1_u8 << kind;
            if seen_channels & channel_mask != 0 || seen_indices & index_mask != 0 { return None; }
            if kind == 6 && (scan.bits != 64 || scan.storage != 8 || scan.shift != 0) { return None; }
            seen_channels |= channel_mask;
            seen_indices |= index_mask;
            let offset = bytes.div_ceil(scan.storage) * scan.storage;
            result.push((kind, offset, scan));
            bytes = offset + scan.storage;
            alignment = alignment.max(scan.storage);
        }
        if seen_channels & 0x47 != 0x47 { return None; }
        Some(Self { channels: result, bytes: bytes.div_ceil(alignment) * alignment })
    }

    pub(super) fn read(&self, data: &[u8], scale: Vector) -> Option<Packet> {
        if data.len() != self.bytes { return None; }
        let mut packet = Packet { gravity: [0.0; 3], timestamp_usec: 0 };
        for &(kind, offset, scan) in &self.channels {
            let value = scan.read(data.get(offset..offset + scan.storage)?)?;
            if kind == 6 {
                if value <= 0 { return None; }
                packet.timestamp_usec = (value as u64) / 1000;
            } else if kind < 3 {
                if !scale[kind].is_finite() || scale[kind] <= 0.0 { return None; }
                packet.gravity[kind] = value as f64 * scale[kind];
            }
        }
        Some(packet)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Snapshot {
    pub(super) inclination: f64,
    pub(super) timestamp_usec: u64,
}

#[derive(Default)]
pub(super) struct Samples {
    mount: Option<Mount>,
    epoch: u64,
    last_timestamp: u64,
    sample: Option<Snapshot>,
}

impl Samples {
    pub(super) fn begin(&mut self, mount: Option<Mount>, epoch: u64) -> bool {
        *self = Self { mount, epoch, last_timestamp: 0, sample: None };
        self.mount.is_some() && epoch != 0
    }

    pub(super) fn current(&self, now: u64) -> Option<Snapshot> {
        self.sample.filter(|sample| now.checked_sub(sample.timestamp_usec).is_some_and(|age| age < MAXIMUM_AGE_USEC))
    }

    pub(super) fn observe(&mut self, packet: Packet, now: u64) -> bool {
        let Some(mount) = self.mount else { return self.unknown(); };
        let previous = self.current(now);
        let timestamp = packet.timestamp_usec;
        if self.epoch == 0 || timestamp < self.epoch
            || now.checked_sub(timestamp).is_none_or(|age| age >= MAXIMUM_AGE_USEC)
        {
            return self.unknown();
        }
        if timestamp <= self.last_timestamp { return false; }
        self.last_timestamp = timestamp;
        let [x, y, z] = mount.gravity(packet.gravity);
        let magnitude = x.hypot(y).hypot(z);
        if !(7.0..=13.0).contains(&magnitude) { return self.unknown(); }
        let inclination = (z / magnitude).clamp(-1.0, 1.0).acos() * 180.0 / std::f64::consts::PI;
        if !inclination.is_finite() { return self.unknown(); }
        self.sample = Some(Snapshot { inclination, timestamp_usec: timestamp });
        previous.is_none_or(|sample| band(sample.inclination) != band(inclination))
    }

    pub(super) fn expire(&mut self, now: u64) -> bool {
        self.current(now).is_none() && self.unknown()
    }

    fn unknown(&mut self) -> bool { self.sample.take().is_some() }
}

fn band(angle: f64) -> u8 {
    if angle < 40.0 { 0 } else if angle <= 45.0 { 1 } else { 2 }
}
