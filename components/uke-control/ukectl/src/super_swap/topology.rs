// SPDX-License-Identifier: MIT
// Seed4 super topology and layout from the retained Uke liblp helpers.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use serde_json::{json, Value};

use crate::managed_firmware::logical::{geometry, metadata, name, quad, word};

pub const PREFIX: usize = 1024 * 1024;
const ALIGNMENT: u64 = PREFIX as u64;
const MAX_CAPACITY: u64 = 2 * 1024 * 1024 * 1024 * 1024;
const METADATA_SIZE: u64 = 65_536;
const SLOT_COUNT: u64 = 3;
const RESERVED: u64 = 12_288 + 2 * METADATA_SIZE * SLOT_COUNT;
const MIN_RESCUE: u64 = 768 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SwapExtent {
    pub(super) start_sector: u64,
    pub(super) sectors: u64,
}

impl SwapExtent {
    pub(super) fn bytes(self) -> u64 {
        self.sectors * 512
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Ready,
    Seed,
    Growing,
}

impl Phase {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ready" => Some(Self::Ready),
            "seed" => Some(Self::Seed),
            "growing" => Some(Self::Growing),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Seed => "seed",
            Self::Growing => "growing",
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Ready => "uke_linux",
            Self::Seed => "uke_seed",
            Self::Growing => "uke_growing",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Layout {
    pub capacity: u64,
    phase: Phase,
    usable: u64,
    pub rescue: u64,
    pub swap: u64,
}

impl Layout {
    pub fn new(capacity: u64, phase: Phase) -> io::Result<Self> {
        if capacity > MAX_CAPACITY {
            return Err(invalid("unsupported capacity or phase"));
        }
        let usable = (capacity / ALIGNMENT * ALIGNMENT).saturating_sub(ALIGNMENT);
        let swap = (usable / ALIGNMENT * 80 / 100) * ALIGNMENT;
        let rescue = usable - swap;
        if swap < ALIGNMENT || rescue < MIN_RESCUE {
            return Err(invalid("unsupported capacity or phase"));
        }
        Ok(Self { capacity, phase, usable, rescue, swap })
    }

    pub fn seed(rescue: u64, minimum_super: u64) -> io::Result<Self> {
        if rescue == 0 || rescue > 64 * 1024 * 1024 * 1024 || minimum_super > MAX_CAPACITY {
            return Err(invalid("unsupported seed inputs"));
        }
        let capacity = (rescue.div_ceil(ALIGNMENT) * ALIGNMENT * 5 + ALIGNMENT).max(4 * 1024 * 1024 * 1024);
        if capacity > minimum_super {
            return Err(invalid("unsupported seed inputs"));
        }
        Self::new(capacity, Phase::Seed)
    }

    pub fn swap_start(self) -> u64 {
        (ALIGNMENT + self.rescue) / 512
    }

    pub fn json(self) -> Value {
        json!({
            "schema_version": 3, "super_bytes": self.capacity, "phase": self.phase.name(),
            "partition_table_changes": false, "layout_kind": "liblp", "metadata_size": METADATA_SIZE,
            "metadata_slots": SLOT_COUNT, "metadata_reserved_bytes": RESERVED, "alignment_bytes": ALIGNMENT,
            "first_logical_byte": ALIGNMENT, "usable_payload_bytes": self.usable,
            "alignment_padding_bytes": self.capacity - RESERVED - self.usable,
            "group": {"name": self.phase.group(), "maximum_size": self.usable},
            "allocation_order": ["system_b", "system_a"], "rescue_relocation_required": false,
            "partitions": [
                {"name": "system_a", "label": "linux_swap", "role": "swap", "format": "swap",
                    "bytes": self.swap, "start_byte": ALIGNMENT + self.rescue, "percentage": 80},
                {"name": "system_b", "label": "FEDORA_RESCUE", "role": "fedora-live-rescue", "format": "ext4",
                    "bytes": self.rescue, "start_byte": ALIGNMENT, "percentage": 20}
            ],
            "opt_partition": false,
            "android_restore": "restore matching stock super and boot cohort; GPT geometry remains unchanged",
            "physical_acceptance": false
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SlotSelection {
    All,
    Slot0,
    Slot1,
    Slot2,
}

impl SlotSelection {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "0" => Some(Self::Slot0),
            "1" => Some(Self::Slot1),
            "2" => Some(Self::Slot2),
            _ => None,
        }
    }

    fn slots(self) -> &'static [u64] {
        match self {
            Self::All => &[0, 1, 2],
            Self::Slot0 => &[0],
            Self::Slot1 => &[1],
            Self::Slot2 => &[2],
        }
    }
}

pub(super) fn check_prefix(prefix: &[u8], layout: Layout, selection: SlotSelection) -> io::Result<()> {
    if layout.capacity % 4096 != 0 {
        return Err(invalid("capacity is not 4096-byte aligned"));
    }
    if prefix.len() != PREFIX || prefix[..4096].iter().any(|&byte| byte != 0) {
        return Err(invalid("raw super reserved prefix is not zero or metadata is incomplete"));
    }
    let parameters = geometry(&prefix[4096..8192], &prefix[8192..12_288])?;
    if (parameters.maximum, parameters.slots, parameters.block) != (METADATA_SIZE, SLOT_COUNT, 4096) {
        return Err(invalid("super metadata geometry does not match seed4"));
    }
    let slot = |index, backup| {
        let offset = parameters.offset(index, backup) as usize;
        &prefix[offset..offset + METADATA_SIZE as usize]
    };
    for &index in selection.slots() {
        let parsed = metadata(slot(index, false), slot(index, true))?;
        let [partitions, extents, groups, devices] = parsed.tables;
        if parsed.version != 10 || parsed.bytes != 440
            || (partitions.count(), extents.count(), groups.count(), devices.count()) != (2, 2, 2, 1)
        {
            return Err(invalid("slot does not describe the two Linux roles"));
        }
        let device = devices.get(0)?;
        if quad(device, 0)? != ALIGNMENT / 512 || u64::from(word(device, 8)?) != ALIGNMENT
            || word(device, 12)? != 0 || quad(device, 16)? != layout.capacity
            || name(device, 24)? != "super" || word(device, 60)? != 0
        {
            return Err(invalid("slot has unexpected physical super geometry"));
        }
        let default = groups.get(0)?;
        let linux = groups.get(1)?;
        if name(default, 0)? != "default" || word(default, 36)? != 0 || quad(default, 40)? != 0
            || name(linux, 0)? != layout.phase.group() || word(linux, 36)? != 0 || quad(linux, 40)? != layout.usable
        {
            return Err(invalid("slot has unexpected logical groups"));
        }
        let roles = [("system_b", ALIGNMENT / 512, layout.rescue), ("system_a", layout.swap_start(), layout.swap)];
        for (number, (label, start, size)) in roles.into_iter().enumerate() {
            let partition = partitions.get(number)?;
            let extent = extents.get(number)?;
            if name(partition, 0)? != label || word(partition, 36)? != 0 || word(partition, 40)? != number as u32
                || word(partition, 44)? != 1 || word(partition, 48)? != 1
                || quad(extent, 0)? != size / 512 || word(extent, 8)? != 0
                || quad(extent, 12)? != start || word(extent, 20)? != 0
            {
                return Err(invalid("slot has unexpected extents or partition attributes"));
            }
        }
    }
    Ok(())
}

pub struct Topology {
    pub layout: Layout,
    selection: SlotSelection,
}

impl Topology {
    pub fn json(&self) -> Value {
        json!({
            "schema_version": 2, "layout": self.layout.json(), "verified_metadata_slots": self.selection.slots(),
            "three_slot_topology_verified": self.selection == SlotSelection::All,
            "mappings": [
                {"role": "swap", "start_sector": self.layout.swap_start(), "sectors": self.layout.swap / 512},
                {"role": "rescue", "start_sector": ALIGNMENT / 512, "sectors": self.layout.rescue / 512}
            ],
            "metadata_authenticity_verified": false, "operating_system_verified": false,
            "block_mapping_created": false, "partition_write_executed": false
        })
    }
}

pub(super) fn verify_prefix(file: &File, prefix: &[u8]) -> io::Result<()> {
    let mut scratch = [0; 64 * 1024];
    for (index, bytes) in prefix.chunks_exact(scratch.len()).enumerate() {
        file.read_exact_at(&mut scratch, (index * bytes.len()) as u64)?;
        if bytes != scratch.as_slice() {
            return Err(invalid("super topology changed while mapping"));
        }
    }
    Ok(())
}

pub(super) fn read_prefix(file: &File) -> io::Result<Vec<u8>> {
    let mut prefix = vec![0; PREFIX];
    file.read_exact_at(&mut prefix, 0)?;
    Ok(prefix)
}

pub fn read_topology(file: &File, layout: Layout, selection: SlotSelection) -> io::Result<Topology> {
    let prefix = read_prefix(file)?;
    check_prefix(&prefix, layout, selection)?;
    Ok(Topology { layout, selection })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sha256::sha256;

    fn set32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }
    fn set64(bytes: &mut [u8], at: usize, value: u64) { bytes[at..at + 8].copy_from_slice(&value.to_le_bytes()); }

    fn checksum(bytes: &[u8]) -> [u8; 32] {
        let hex = sha256(bytes).unwrap();
        std::array::from_fn(|index| u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).unwrap())
    }

    fn image(layout: Layout, wrong_attributes: bool) -> Vec<u8> {
        let attributes = u32::from(wrong_attributes);
        image_for_roles(layout.capacity, layout.usable, layout.phase.group(), &[
            ("system_b", ALIGNMENT / 512, layout.rescue, attributes),
            ("system_a", layout.swap_start(), layout.swap, attributes),
        ])
    }

    fn image_for_roles(capacity: u64, usable: u64, group: &str, roles: &[(&str, u64, u64, u32)]) -> Vec<u8> {
        let mut prefix = vec![0; PREFIX];
        let mut geometry = [0; 4096];
        for (at, value) in [(0, 0x616c_4467), (4, 52), (40, 65_536), (44, 3), (48, 4096)] {
            set32(&mut geometry, at, value);
        }
        let digest = checksum(&geometry[..52]);
        geometry[8..40].copy_from_slice(&digest);
        prefix[4096..8192].copy_from_slice(&geometry);
        prefix[8192..12_288].copy_from_slice(&geometry);

        let count = roles.len() as u32;
        let extent_start = count * 52;
        let group_start = extent_start + count * 24;
        let device_start = group_start + 96;
        let table_size = device_start + 64;
        let mut data = vec![0; 128 + table_size as usize];
        for (at, value) in [(0, 0x414c_5030), (4, 10), (8, 128), (44, table_size)] {
            set32(&mut data, at, value);
        }
        for (index, (offset, count, width)) in [
            (0, count, 52), (extent_start, count, 24), (group_start, 2, 48), (device_start, 1, 64),
        ].into_iter().enumerate() {
            set32(&mut data, 80 + index * 12, offset);
            set32(&mut data, 84 + index * 12, count);
            set32(&mut data, 88 + index * 12, width);
        }
        let table = &mut data[128..];
        for (index, &(label, start, size, attributes)) in roles.iter().enumerate() {
            let part = index * 52;
            let extent = extent_start as usize + index * 24;
            table[part..part + label.len()].copy_from_slice(label.as_bytes());
            set32(table, part + 36, attributes);
            set32(table, part + 40, index as u32);
            set32(table, part + 44, 1);
            set32(table, part + 48, 1);
            set64(table, extent, size / 512);
            set64(table, extent + 12, start);
        }
        let group_start = group_start as usize;
        let device_start = device_start as usize;
        table[group_start..group_start + 7].copy_from_slice(b"default");
        table[group_start + 48..group_start + 48 + group.len()].copy_from_slice(group.as_bytes());
        set64(table, group_start + 88, usable);
        set64(table, device_start, ALIGNMENT / 512);
        set32(table, device_start + 8, ALIGNMENT as u32);
        set64(table, device_start + 16, capacity);
        table[device_start + 24..device_start + 29].copy_from_slice(b"super");
        let digest = checksum(table);
        data[48..80].copy_from_slice(&digest);
        let digest = checksum(&data[..128]);
        data[12..44].copy_from_slice(&digest);
        for index in 0..6 {
            let offset = 12_288 + index * METADATA_SIZE as usize;
            prefix[offset..offset + data.len()].copy_from_slice(&data);
        }
        prefix
    }

    #[test]
    fn fedora_swap_admits_only_consistent_installed_and_standalone_profiles() {
        use crate::super_swap::fedora::swap_extent;
        let capacity = 11_274_289_152;
        let usable = capacity - ALIGNMENT;
        let legacy = Layout::new(capacity, Phase::Ready).unwrap();
        assert_eq!(swap_extent(&image(legacy, false), capacity).unwrap(), None);

        let mut roles = vec![
            ("system_a", 2048, 8_589_934_592, 0),
            ("fedora_esp", 16_779_264, 536_870_912, 0),
            ("fedora_boot", 17_827_840, 2_146_435_072, 0),
        ];
        let fitted = image_for_roles(capacity, usable, "fedora_volumes", &roles);
        let expected = Some(SwapExtent { start_sector: 2048, sectors: 16_777_216 });
        assert_eq!(swap_extent(&fitted, capacity).unwrap(), expected);
        roles[2].2 -= 1_073_741_824;
        roles.push(("fedora_rescue", 19_922_944, 1_073_741_824, 1));
        let standalone = image_for_roles(capacity, usable, "fedora_volumes", &roles);
        assert_eq!(swap_extent(&standalone, capacity).unwrap(), expected);

        let mut copy = fitted.clone();
        let backup = 12_288 + 3 * METADATA_SIZE as usize;
        copy[backup + 4096] = 1; // Padding has no role in the checksummed LP record.
        assert_eq!(swap_extent(&copy, capacity).unwrap(), expected);
        copy[backup + 12] ^= 1;
        assert!(swap_extent(&copy, capacity).is_err());
        copy[backup..backup + METADATA_SIZE as usize].copy_from_slice(&standalone[backup..backup + METADATA_SIZE as usize]);
        assert!(swap_extent(&copy, capacity).is_err());

        roles[2].1 -= 2048;
        let overlapping = image_for_roles(capacity, usable, "fedora_volumes", &roles);
        assert!(swap_extent(&overlapping, capacity).is_err());
        roles[2].1 += 2048;
        roles[0].2 -= 4096;
        let shortened = image_for_roles(capacity, usable, "fedora_volumes", &roles);
        assert!(swap_extent(&shortened, capacity).is_err());
        roles[0].2 += 4096;
        roles[3].3 = 0;
        let writable_rescue = image_for_roles(capacity, usable, "fedora_volumes", &roles);
        assert!(swap_extent(&writable_rescue, capacity).is_err());
    }

    #[test]
    fn validates_all_three_primary_and_backup_slots_and_exact_linux_roles() {
        let layout = Layout::new(4 * 1024 * 1024 * 1024, Phase::Ready).unwrap();
        let mut prefix = image(layout, false);
        assert!(check_prefix(&prefix, layout, SlotSelection::All).is_ok());
        let backup_one = 12_288 + 4 * METADATA_SIZE as usize;
        prefix[backup_one + 136] ^= 1;
        assert!(check_prefix(&prefix, layout, SlotSelection::All).is_err());
        assert!(check_prefix(&prefix, layout, SlotSelection::Slot0).is_ok());
        assert!(check_prefix(&image(layout, true), layout, SlotSelection::All).is_err());
        prefix[511] = 1;
        assert!(check_prefix(&prefix, layout, SlotSelection::Slot0).is_err());
    }

    #[test]
    fn seed_sizing_preserves_rescue_and_rounding_order() {
        let capacity = 4 * 1024 * 1024 * 1024;
        assert!(Layout::new(capacity, Phase::Ready).is_ok());
        let layout = Layout::seed(100 * 1024 * 1024, capacity).unwrap();
        assert_eq!(layout.capacity, capacity);
        assert_eq!(layout.swap / ALIGNMENT, 3276);
        assert_eq!(layout.rescue / ALIGNMENT, 819);
        assert!(Layout::seed(1024 * 1024 * 1024, capacity).is_err());
        let growing = Layout::new(capacity, Phase::Growing).unwrap();
        assert!(check_prefix(&image(layout, false), growing, SlotSelection::All).is_err());
    }
}
