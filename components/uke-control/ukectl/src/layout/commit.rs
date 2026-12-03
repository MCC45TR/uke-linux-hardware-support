// SPDX-License-Identifier: MIT

use super::gpt::{self, Region, RegionName};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileExt;

const SECTOR: usize = 4096;
const ORDER: [RegionName; 4] = [RegionName::BackupTable, RegionName::BackupHeader, RegionName::PrimaryTable, RegionName::PrimaryHeader];

#[derive(Clone, Copy)]
#[repr(i32)]
enum KernelOperation { Add = 1, Remove = 2, Resize = 3 }

#[derive(Clone, Copy)]
#[repr(C)]
struct Partition { start: i64, length: i64, index: i32, device: [u8; 64], volume: [u8; 64] }

#[repr(C)]
struct Blkpg { op: i32, flags: i32, size: i32, data: *const Partition }

const _: () = assert!(std::mem::size_of::<Partition>() == 152 && std::mem::size_of::<Blkpg>() == 24);

pub(super) struct KernelChange { operation: KernelOperation, row: Partition, rollback: KernelOperation, previous: Partition }

fn partition(value: &serde_json::Value) -> Result<Partition, String> {
    let value_i64 = |name: &str| value[name].as_i64().ok_or("Invalid reviewed kernel partition geometry");
    let start = value_i64("offset")?;
    let length = value_i64("bytes")?;
    let index = value_i64("index")?;
    if start < 4096 || length < 4096 || start % 4096 != 0 || length % 4096 != 0
        || start.checked_add(length).is_none() || !(1..=128).contains(&index) {
        return Err("Invalid reviewed kernel partition geometry".into());
    }
    Ok(Partition { start, length, index: index as i32, device: [0; 64], volume: [0; 64] })
}

pub(super) fn kernel_changes(plan: &serde_json::Value) -> Result<Vec<KernelChange>, String> {
    use KernelOperation::{Add, Remove, Resize};
    let old = plan["old_rows"].as_array().filter(|rows| (1..=8).contains(&rows.len())).ok_or("Invalid current layout rows")?;
    let new = plan["new_rows"].as_array().filter(|rows| (1..=8).contains(&rows.len())).ok_or("Invalid proposed layout rows")?;
    if old[0]["label"] != "userdata" || new[0]["role"] != "userdata" { return Err("Userdata must lead the reviewed layout".into()); }
    let old_user = partition(&old[0])?;
    let new_user = partition(&new[0])?;
    if old_user.index != new_user.index || old_user.start != new_user.start { return Err("Userdata kernel identity cannot change".into()); }
    let mut changes = Vec::with_capacity(old.len() + new.len());
    for value in old.iter().skip(1) {
        let row = partition(value)?;
        changes.push(KernelChange { operation: Remove, row, rollback: Add, previous: row });
    }
    if old_user.length != new_user.length {
        changes.push(KernelChange { operation: Resize, row: new_user, rollback: Resize, previous: old_user });
    }
    for value in new.iter().skip(1) {
        let row = partition(value)?;
        changes.push(KernelChange { operation: Add, row, rollback: Remove, previous: row });
    }
    Ok(changes)
}

fn blkpg(disk: &File, operation: KernelOperation, row: &Partition) -> Result<(), String> {
    const BLKPG: libc::c_ulong = 0x1269;
    let args = Blkpg { op: operation as i32, flags: 0, size: std::mem::size_of::<Partition>() as i32, data: row };
    if unsafe { libc::ioctl(disk.as_raw_fd(), BLKPG, &args) } != 0 { return Err("Kernel partition update was refused".into()); }
    Ok(())
}

pub(super) fn apply_kernel(disk: &File, changes: &[KernelChange], applied: &mut usize) -> Result<(), String> {
    for change in changes {
        blkpg(disk, change.operation, &change.row)?;
        *applied += 1;
    }
    Ok(())
}

pub(super) fn recover_kernel(disk: &File, changes: &[KernelChange], applied: &mut usize) -> Result<(), String> {
    let prior = changes.get(..*applied).ok_or("Uncertain kernel partition progress")?;
    for change in prior.iter().rev() {
        blkpg(disk, change.rollback, &change.previous)?;
        *applied -= 1;
    }
    Ok(())
}

fn exact<'a>(regions: &'a [Region], name: RegionName) -> Result<&'a Region, String> {
    let mut matches = regions.iter().filter(|range| range.name == name);
    match (matches.next(), matches.next()) {
        (Some(region), None) => Ok(region),
        _ => Err("Missing or ambiguous GPT metadata range".into()),
    }
}

pub(super) fn verify(disk: &File, ranges: &[Region]) -> Result<(), String> {
    for range in ranges {
        if range.offset > i64::MAX as u64 || range.bytes.len() > (4 << 20) || range.bytes.is_empty()
            || range.bytes.len() as u64 > i64::MAX as u64 - range.offset {
            return Err("Unsupported GPT verification bounds".into());
        }
        let discard = unsafe { libc::posix_fadvise(disk.as_raw_fd(), range.offset as i64, range.bytes.len() as i64, libc::POSIX_FADV_DONTNEED) };
        if discard != 0 { return Err("Cannot refresh GPT readback".into()); }
        let mut observed = vec![0; range.bytes.len()];
        disk.read_exact_at(&mut observed, range.offset).map_err(|_| "Cannot read back GPT metadata")?;
        if observed != range.bytes { return Err("GPT readback differs; retain the external journal".into()); }
    }
    Ok(())
}

// The caller must have an admitted whole-disk claim, sealed consent, and
// durable before/after snapshots. Never retry a partial write in this function.
pub(super) fn metadata(disk: &File, capacity: u64, before: &[Region], after: &[Region]) -> Result<(), String> {
    if before.len() != 5 || after.len() != 5 || capacity > i64::MAX as u64 || capacity % SECTOR as u64 != 0 {
        return Err("Both complete 4 KiB GPT copies are required".into());
    }
    let observed = gpt::inspect(disk, capacity, SECTOR as u64)?;
    let ranges = gpt::regions(disk, capacity, SECTOR as u64, &observed)?;
    for admitted in &ranges {
        let old = exact(before, admitted.name)?;
        let new = exact(after, admitted.name)?;
        if old.offset != admitted.offset || old.bytes != admitted.bytes || new.offset != old.offset || new.bytes.len() != old.bytes.len()
            || new.offset % SECTOR as u64 != 0 || new.bytes.len() % SECTOR != 0
            || (new.name == RegionName::ProtectiveMbr && new.bytes != old.bytes) {
            return Err("Reviewed GPT geometry or the protective MBR changed before commit".into());
        }
    }
    verify(disk, before)?;
    for name in ORDER {
        let old = exact(before, name)?;
        let new = exact(after, name)?;
        // Preserve padding and every unchanged sector. Keep the first copy
        // valid until the second copy has reached a verified durable state.
        for (index, (old_sector, new_sector)) in old.bytes.chunks_exact(SECTOR).zip(new.bytes.chunks_exact(SECTOR)).enumerate() {
            if old_sector == new_sector { continue; }
            let offset = new.offset + (index * SECTOR) as u64;
            disk.write_all_at(new_sector, offset).map_err(|_| "GPT metadata write failed; retain the external journal")?;
        }
        disk.sync_all().map_err(|_| "Cannot synchronize GPT metadata; retain the external journal")?;
        verify(disk, std::slice::from_ref(new))?;
    }
    verify(disk, after)?;
    if gpt::inspect(disk, capacity, SECTOR as u64)?["healthy"] != true {
        return Err("Final GPT copies do not agree; retain the external journal".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{allocation, render};
    use serde_json::json;
    use std::os::fd::FromRawFd;

    #[test]
    fn plans_only_admitted_rows_and_stops_on_the_first_kernel_refusal() {
        let base = json!({"label": "userdata", "role": "userdata", "index": 2, "bytes": 8192, "offset": 4096});
        let extra = json!({"label": "linux", "role": "linux", "index": 3, "bytes": 4096, "offset": 8192});
        let plan = json!({"old_rows": [base], "new_rows": [{"label": "userdata", "role": "userdata", "index": 2, "bytes": 4096, "offset": 4096}, extra]});
        let changes = kernel_changes(&plan).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].operation as i32, KernelOperation::Resize as i32);
        assert_eq!(changes[1].operation as i32, KernelOperation::Add as i32);
        let fd = unsafe { libc::memfd_create(c"uke-disposable-gpt-kernel".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let image = unsafe { File::from_raw_fd(fd) };
        let mut applied = 0;
        assert!(apply_kernel(&image, &changes, &mut applied).is_err());
        assert_eq!(applied, 0);
        assert!(recover_kernel(&image, &changes, &mut applied).is_ok());
        let mut wrong = plan.clone();
        wrong["new_rows"][0]["index"] = 3.into();
        assert!(kernel_changes(&wrong).is_err());
    }

    #[test]
    fn commits_only_changed_metadata_on_a_sparse_4k_image() {
        let Some(source) = std::env::var_os("UKE_LAYOUT_COMMIT_FIXTURE") else { return };
        let source = File::open(source).unwrap();
        let capacity = source.metadata().unwrap().len();
        let table = gpt::inspect(&source, capacity, SECTOR as u64).unwrap();
        let fd = unsafe { libc::memfd_create(c"uke-disposable-gpt-commit".as_ptr(), libc::MFD_CLOEXEC) };
        assert!(fd >= 0);
        let image = unsafe { File::from_raw_fd(fd) };
        image.set_len(capacity).unwrap();
        let initial = gpt::regions(&source, capacity, SECTOR as u64, &table).unwrap();
        for range in &initial { image.write_all_at(&range.bytes, range.offset).unwrap(); }
        let user = table["partitions"].as_array().unwrap().iter().find(|row| row["label"] == "userdata").unwrap();
        let start = user["start_lba"].as_u64().unwrap() * SECTOR as u64;
        image.write_all_at(b"contents", start + (2 << 20)).unwrap();
        let layout = allocation::normalize(&json!({"schema": 1, "format": "uke-multiboot-request", "action": "setup", "advanced": false,
            "keep_userdata": true, "userdata_filesystem": "ext4", "partitions": [{"role": "linux", "filesystem": "ext4", "size": "40", "unit": "GiB"}]}),
            user["bytes"].as_u64().unwrap()).unwrap();
        let proposal = render::propose(&image, &table, &table, &[], &"a".repeat(64), &layout).unwrap();
        let mut invalid = proposal.after.clone();
        invalid.last_mut().unwrap().bytes[0] = 90;
        assert!(metadata(&image, capacity, &proposal.before, &invalid).is_err());
        verify(&image, &initial).unwrap();

        metadata(&image, capacity, &proposal.before, &proposal.after).unwrap();
        let committed = gpt::inspect(&image, capacity, SECTOR as u64).unwrap();
        assert_eq!(committed["partitions"][0], table["partitions"][0]);
        assert_eq!(committed["partitions"][2]["label"], "linux");
        let mut data = [0u8; 8];
        image.read_exact_at(&mut data, start + (2 << 20)).unwrap();
        assert_eq!(&data, b"contents");
        assert!(metadata(&image, capacity, &proposal.before, &proposal.after).is_err());
        println!("PASS: Rust GPT commit protected OEM bytes and payload on a disposable 4 KiB image");
    }
}
