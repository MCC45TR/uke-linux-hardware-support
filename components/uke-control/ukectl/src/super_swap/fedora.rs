// SPDX-License-Identifier: MIT

use std::io;

use crate::managed_firmware::logical::{Metadata, geometry, metadata, name, quad, word};

use super::topology::{PREFIX, SwapExtent};

const MIB: u64 = 1 << 20;
const SECTOR: u64 = 512;
const SWAP: u64 = 8 * 1024 * MIB;
const ESP: u64 = 512 * MIB;
const GEOMETRY_END: usize = 12_288;
const METADATA_SIZE: u64 = 65_536;
const METADATA_END: usize = GEOMETRY_END + 6 * METADATA_SIZE as usize;
const GROUP_NAME: &str = "fedora_volumes";

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn check_slot(parsed: Metadata<'_>, capacity: u64) -> io::Result<()> {
    let [partitions, extents, groups, devices] = parsed.tables;
    let count = partitions.count();
    if parsed.version != 10 || !matches!((count, parsed.bytes), (3, 516) | (4, 592))
        || extents.count() != count || groups.count() != 2 || devices.count() != 1
    {
        return Err(invalid("unsupported Fedora Super metadata shape"));
    }
    let device = devices.get(0)?;
    if name(device, 24)? != "super" || quad(device, 0)? != MIB / SECTOR
        || u64::from(word(device, 8)?) != MIB || word(device, 12)? != 0
        || quad(device, 16)? != capacity || word(device, 60)? != 0
    {
        return Err(invalid("Fedora Super physical geometry differs"));
    }
    let default = groups.get(0)?;
    let fedora = groups.get(1)?;
    if name(default, 0)? != "default" || word(default, 36)? != 0 || quad(default, 40)? != 0
        || name(fedora, 0)? != GROUP_NAME || word(fedora, 36)? != 0 || quad(fedora, 40)? != capacity - MIB
    {
        return Err(invalid("Fedora Super logical groups differ"));
    }

    let rescue = if count == 4 {
        let bytes = quad(extents.get(3)?, 0)?.checked_mul(SECTOR)
            .ok_or_else(|| invalid("Fedora rescue extent exceeds bounds"))?;
        if !(768 * MIB..=1024 * MIB).contains(&bytes) || bytes >= capacity
            || (capacity - bytes) % MIB != 0
        {
            return Err(invalid("Fedora rescue extent exceeds bounds"));
        }
        bytes
    } else {
        0
    };
    let boot = capacity.checked_sub(MIB + SWAP + ESP + rescue)
        .filter(|size| *size > 0).ok_or_else(|| invalid("Fedora boot extent does not fit"))?;
    let roles = [
        ("system_a", MIB, SWAP, 0),
        ("fedora_esp", MIB + SWAP, ESP, 0),
        ("fedora_boot", MIB + SWAP + ESP, boot, 0),
        ("fedora_rescue", capacity - rescue, rescue, 1),
    ];
    for (index, (role, start, size, attributes)) in roles.into_iter().take(count).enumerate() {
        let partition = partitions.get(index)?;
        let extent = extents.get(index)?;
        if name(partition, 0)? != role || word(partition, 36)? != attributes
            || word(partition, 40)? != index as u32 || word(partition, 44)? != 1 || word(partition, 48)? != 1
            || quad(extent, 0)? != size / SECTOR || word(extent, 8)? != 0
            || quad(extent, 12)? != start / SECTOR || word(extent, 20)? != 0
        {
            return Err(invalid("Fedora Super roles, attributes or extents differ"));
        }
    }
    Ok(())
}

pub(super) fn swap_extent(prefix: &[u8], capacity: u64) -> io::Result<Option<SwapExtent>> {
    if prefix.len() != PREFIX || capacity < MIB || capacity % 4096 != 0 {
        return Err(invalid("invalid Fedora Super capacity or metadata prefix"));
    }
    // Ordinary installations can retain a stock or unrelated Super layout.
    // A group name in these fixed metadata regions only selects strict
    // validation. Every slot still has to prove the complete Fedora layout.
    let marker = b"fedora_volumes\0";
    if !prefix[GEOMETRY_END..METADATA_END].windows(marker.len()).any(|bytes| bytes == marker) {
        return Ok(None);
    }
    let parameters = geometry(&prefix[4096..8192], &prefix[8192..GEOMETRY_END])?;
    if (parameters.maximum, parameters.slots, parameters.block) != (METADATA_SIZE, 3, 4096) {
        return Err(invalid("Fedora Super geometry differs"));
    }
    if prefix[..4096].iter().any(|&byte| byte != 0) {
        return Err(invalid("Fedora Super reserved bytes are not zero"));
    }
    let mut first = None;
    let slot = |index, backup| {
        let start = parameters.offset(index, backup) as usize;
        &prefix[start..start + parameters.maximum as usize]
    };
    for index in 0..parameters.slots {
        let data = slot(index, false);
        let copy = slot(index, true);
        let parsed = metadata(data, copy)?;
        let canonical = &data[..parsed.bytes];
        if first.is_some_and(|old| old != canonical) {
            return Err(invalid("Fedora Super slots disagree"));
        }
        check_slot(parsed, capacity)?;
        first = Some(canonical);
    }
    Ok(Some(SwapExtent { start_sector: MIB / SECTOR, sectors: SWAP / SECTOR }))
}
