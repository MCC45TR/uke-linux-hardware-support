// SPDX-License-Identifier: MIT
// Keep libfdisk serialization private and reread exact metadata before commit.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileExt, FileTypeExt, MetadataExt};
use std::ptr::{self, NonNull};

use super::gpt_slots::{Changes, Partition, Parts};
use super::gpt_snapshot::Snapshot;
use super::transaction::{release_token, require};

type Handle = *mut c_void;
type Result<T> = std::result::Result<T, &'static str>;

const LABEL_GPT: c_int = 1 << 5;

#[link(name = "fdisk")]
extern "C" {
    fn fdisk_new_context() -> Handle;
    fn fdisk_unref_context(context: Handle);
    fn fdisk_set_ask(context: Handle, callback: unsafe extern "C" fn(Handle, Handle, Handle) -> c_int, data: Handle) -> c_int;
    fn fdisk_ask_get_type(ask: Handle) -> c_int;
    fn fdisk_save_user_sector_size(context: Handle, physical: c_uint, logical: c_uint) -> c_int;
    fn fdisk_enable_bootbits_protection(context: Handle, enable: c_int) -> c_int;
    fn fdisk_assign_device_by_fd(context: Handle, fd: c_int, name: *const c_char, readonly: c_int) -> c_int;
    fn fdisk_is_labeltype(context: Handle, kind: c_int) -> c_int;
    fn fdisk_gpt_is_hybrid(context: Handle) -> c_int;
    fn fdisk_verify_disklabel(context: Handle) -> c_int;
    fn fdisk_get_partitions(context: Handle, table: *mut Handle) -> c_int;
    fn fdisk_unref_table(table: Handle);
    fn fdisk_table_get_nents(table: Handle) -> usize;
    fn fdisk_table_get_partition(table: Handle, index: usize) -> Handle;
    fn fdisk_partition_get_name(partition: Handle) -> *const c_char;
    fn fdisk_partition_get_uuid(partition: Handle) -> *const c_char;
    fn fdisk_partition_get_type(partition: Handle) -> Handle;
    fn fdisk_parttype_get_string(kind: Handle) -> *const c_char;
    fn fdisk_partition_get_start(partition: Handle) -> u64;
    fn fdisk_partition_get_size(partition: Handle) -> u64;
    fn fdisk_partition_get_partno(partition: Handle) -> usize;
    fn fdisk_gpt_get_partition_attrs(context: Handle, number: usize, attrs: *mut u64) -> c_int;
    fn fdisk_gpt_set_partition_attrs(context: Handle, number: usize, attrs: u64) -> c_int;
    fn fdisk_new_parttype() -> Handle;
    fn fdisk_unref_parttype(kind: Handle);
    fn fdisk_parttype_set_typestr(kind: Handle, value: *const c_char) -> c_int;
    fn fdisk_set_partition_type(context: Handle, number: usize, kind: Handle) -> c_int;
    fn fdisk_write_disklabel(context: Handle) -> c_int;
}

struct Context(NonNull<c_void>);
impl Drop for Context {
    fn drop(&mut self) { unsafe { fdisk_unref_context(self.0.as_ptr()) }; }
}

struct Table(NonNull<c_void>);
impl Drop for Table {
    fn drop(&mut self) { unsafe { fdisk_unref_table(self.0.as_ptr()) }; }
}

struct PartType(NonNull<c_void>);
impl Drop for PartType {
    fn drop(&mut self) { unsafe { fdisk_unref_parttype(self.0.as_ptr()) }; }
}

unsafe extern "C" fn ask(_: Handle, what: Handle, warning: Handle) -> c_int {
    match fdisk_ask_get_type(what) {
        3 | 4 => { (*warning.cast::<Cell<bool>>()).set(true); 0 }
        5 => 0,
        _ => -libc::EINVAL,
    }
}

fn write_checked(file: &File, offset: u64, bytes: &[u8]) -> Result<()> {
    file.write_all_at(bytes, offset).map_err(|_| "Incomplete GPT restoration")?;
    file.sync_all().map_err(|_| "GPT sync failed")?;
    let mut fresh = vec![0; bytes.len()];
    file.read_exact_at(&mut fresh, offset).map_err(|_| "GPT restoration readback failed")?;
    require(fresh == bytes, "GPT restoration readback failed")
}

fn write_metadata(file: &File, snapshot: &Snapshot) -> Result<()> {
    write_checked(file, snapshot.backup_entries, &snapshot.entries)?;
    write_checked(file, snapshot.last * snapshot.sector, &snapshot.backup)?;
    write_checked(file, snapshot.primary_entries, &snapshot.entries)?;
    write_checked(file, snapshot.sector, &snapshot.primary)
}

fn copied_string(pointer: *const c_char) -> Result<String> {
    require(!pointer.is_null(), "Invalid GPT partition identity")?;
    unsafe { CStr::from_ptr(pointer) }.to_str().map(str::to_owned).map_err(|_| "Invalid GPT partition identity")
}

struct Staged {
    context: Context,
    warning: Box<Cell<bool>>,
    file: File,
}

impl Staged {
    fn new(snapshot: &Snapshot, size: u64) -> Result<Self> {
        let descriptor = unsafe { libc::memfd_create(c"uke-slot-metadata".as_ptr(), libc::MFD_CLOEXEC) };
        require(descriptor >= 0, "Cannot allocate private GPT staging file")?;
        let file = unsafe { File::from_raw_fd(descriptor) };
        file.set_len(size).map_err(|_| "Cannot size private GPT staging file")?;
        write_checked(&file, 0, &snapshot.mbr)?;
        write_metadata(&file, snapshot)?;

        let warning = Box::new(Cell::new(false));
        let context = Context(NonNull::new(unsafe { fdisk_new_context() }).ok_or("Cannot allocate libfdisk context")?);
        let raw = context.0.as_ptr();
        let sector = snapshot.sector as c_uint;
        let configured = unsafe {
            fdisk_set_ask(raw, ask, (&*warning as *const Cell<bool>).cast_mut().cast()) == 0
                && fdisk_save_user_sector_size(raw, sector, sector) == 0
                && fdisk_enable_bootbits_protection(raw, 1) == 0
                && fdisk_assign_device_by_fd(raw, file.as_raw_fd(), c"Uke UFS slot metadata".as_ptr(), 0) == 0
        };
        require(configured, "Cannot inspect GPT with libfdisk")?;
        let verified = unsafe {
            fdisk_is_labeltype(raw, LABEL_GPT) != 0 && fdisk_gpt_is_hybrid(raw) == 0 && fdisk_verify_disklabel(raw) == 0
        };
        require(verified && !warning.get(), "GPT validation reported damage or a hybrid layout")?;
        Ok(Self { context, warning, file })
    }

    fn parts(&self) -> Result<Parts> {
        let context = self.context.0.as_ptr();
        let mut raw = ptr::null_mut();
        require(unsafe { fdisk_get_partitions(context, &mut raw) } == 0, "Cannot enumerate GPT partitions")?;
        let table = Table(NonNull::new(raw).ok_or("Cannot enumerate GPT partitions")?);
        let mut parts = Parts::new();
        for row in 0..unsafe { fdisk_table_get_nents(table.0.as_ptr()) } {
            let partition = unsafe { fdisk_table_get_partition(table.0.as_ptr(), row) };
            require(!partition.is_null(), "Invalid GPT partition identity")?;
            let (name, identity) = unsafe {
                let name = copied_string(fdisk_partition_get_name(partition))?;
                let kind = fdisk_partition_get_type(partition);
                require(release_token(&name) && !kind.is_null(), "Invalid GPT partition identity")?;
                let number = fdisk_partition_get_partno(partition);
                let mut attrs = 0;
                require(fdisk_gpt_get_partition_attrs(context, number, &mut attrs) == 0, "Cannot read QTI slot flags")?;
                let identity = Partition {
                    number,
                    type_guid: copied_string(fdisk_parttype_get_string(kind))?,
                    uuid: copied_string(fdisk_partition_get_uuid(partition))?,
                    start: fdisk_partition_get_start(partition),
                    size: fdisk_partition_get_size(partition),
                    attrs,
                };
                (name, identity)
            };
            require(parts.insert(name, identity).is_none(), "Duplicate GPT partition name")?;
        }
        require(!self.warning.get(), "libfdisk reported a slot staging warning")?;
        Ok(parts)
    }

    fn serialize(&mut self, parts: &Parts, changes: &Changes) -> Result<()> {
        let context = self.context.0.as_ptr();
        for (name, change) in changes {
            let entry = parts.get(name).ok_or("Unknown staged GPT partition")?;
            if change.type_guid != entry.type_guid {
                let kind = PartType(NonNull::new(unsafe { fdisk_new_parttype() }).ok_or("Cannot stage QTI slot type GUID")?);
                let guid = CString::new(change.type_guid.as_bytes()).map_err(|_| "Cannot stage QTI slot type GUID")?;
                require(unsafe {
                    fdisk_parttype_set_typestr(kind.0.as_ptr(), guid.as_ptr()) == 0
                        && fdisk_set_partition_type(context, entry.number, kind.0.as_ptr()) == 0
                }, "Cannot stage QTI slot type GUID")?;
            }
            require(unsafe { fdisk_gpt_set_partition_attrs(context, entry.number, change.attrs) } == 0,
                "Cannot stage QTI slot flags")?;
        }
        require(!self.warning.get() && unsafe { fdisk_write_disklabel(context) } == 0
            && self.file.sync_all().is_ok() && !self.warning.get(), "Private GPT serialization failed")
    }
}

pub(crate) struct Disk {
    file: File,
    size: u64,
    observed: Snapshot,
    normalized: Snapshot,
    pub(crate) parts: Parts,
}

#[derive(Debug)]
pub(super) enum WriteFailure {
    BeforeWrite(&'static str),
    AfterWriteStarted(&'static str),
}

#[cfg(test)]
impl WriteFailure {
    fn message(&self) -> &'static str {
        match *self {
            Self::BeforeWrite(message) | Self::AfterWriteStarted(message) => message,
        }
    }
}

pub(super) struct Prepared<'a> {
    disk: &'a Disk,
    after: Snapshot,
}

impl Prepared<'_> {
    pub(super) fn publish(&self) -> std::result::Result<Snapshot, WriteFailure> {
        let disk = self.disk;
        disk.unchanged("GPT changed during serialization; concurrent storage mutation refused")
            .map_err(WriteFailure::BeforeWrite)?;
        write_metadata(&disk.file, &self.after).map_err(WriteFailure::AfterWriteStarted)?;
        let readback = Snapshot::read(&disk.file, disk.size, disk.observed.sector, false)
            .map_err(WriteFailure::AfterWriteStarted)?;
        require(readback == self.after, "Committed GPT metadata differs")
            .map_err(WriteFailure::AfterWriteStarted)?;
        Ok(readback)
    }

    pub(super) fn restore(&self) -> Result<()> {
        let disk = self.disk;
        let observed = &disk.observed;
        let after = &self.after;
        for (offset, before, planned) in [
            (0, observed.mbr.as_slice(), after.mbr.as_slice()),
            (observed.backup_entries, observed.backup_array.as_slice(), after.backup_array.as_slice()),
            (observed.last * observed.sector, observed.backup.as_slice(), after.backup.as_slice()),
            (observed.primary_entries, observed.entries.as_slice(), after.entries.as_slice()),
            (observed.sector, observed.primary.as_slice(), after.primary.as_slice()),
        ] {
            let mut bytes = vec![0; before.len()];
            disk.file.read_exact_at(&mut bytes, offset).map_err(|_| "Cannot read GPT before restoration")?;
            // A failed write may leave a prefix of the planned value. Reject
            // bytes that could not have come from either side of this transaction.
            require(bytes.iter().zip(before).zip(planned).all(|((&current, &old), &new)| current == old || current == new),
                "GPT changed outside the attempted transaction; restoration refused")?;
        }
        disk.restore()
    }
}

impl Disk {
    pub(crate) fn read(file: &File, size: u64, sector: u64, allow_backup_crc: bool) -> Result<Self> {
        let observed = Snapshot::read(file, size, sector, allow_backup_crc)?;
        let normalized = observed.normalized();
        let parts = Staged::new(&normalized, size)?.parts()?;
        let file = file.try_clone().map_err(|_| "Cannot retain physical UFS GPT descriptor")?;
        Ok(Self { file, size, observed, normalized, parts })
    }

    pub(crate) fn observed(&self) -> &Snapshot {
        &self.observed
    }

    pub(super) fn identity(&self) -> Result<(bool, u64, u64)> {
        let meta = self.file.metadata().map_err(|_| "Cannot identify physical UFS GPT descriptor")?;
        Ok(if meta.file_type().is_block_device() { (true, meta.rdev(), 0) } else { (false, meta.dev(), meta.ino()) })
    }

    pub(crate) fn preview(&self, changes: &Changes) -> Result<Snapshot> {
        let mut stage = Staged::new(&self.normalized, self.size)?;
        stage.serialize(&self.parts, changes)?;
        let after = Snapshot::read(&stage.file, self.size, self.observed.sector, false)?;
        let paired: BTreeSet<_> = self.parts.iter().filter_map(|(name, part)| {
            (name.len() > 2 && (name.ends_with("_a") || name.ends_with("_b"))).then_some(part.number)
        }).collect();
        self.normalized.validate_slot_changes(&after, &paired)?;
        let actual = Staged::new(&after, self.size)?.parts()?;
        require(actual.len() == self.parts.len(), "GPT partition count changed")?;
        for (name, before) in &self.parts {
            let observed = actual.get(name).ok_or("GPT partition disappeared")?;
            let (kind, flags) = changes.get(name)
                .map_or((before.type_guid.as_str(), before.attrs), |change| (change.type_guid.as_str(), change.attrs));
            require(observed.number == before.number && observed.uuid == before.uuid && observed.start == before.start
                && observed.size == before.size && observed.type_guid == kind && observed.attrs == flags,
                "GPT slot metadata readback differs")?;
        }
        Ok(after)
    }

    fn unchanged(&self, message: &'static str) -> Result<()> {
        let actual = Snapshot::read(&self.file, self.size, self.observed.sector, self.observed.needs_backup_repair())?;
        require(actual == self.observed, message)
    }

    pub(super) fn prepare(&self, changes: &Changes) -> Result<Prepared<'_>> {
        self.unchanged("GPT changed after admission; concurrent storage mutation refused")?;
        let mut after = self.preview(changes)?;
        // The private libfdisk copy may normalize the protective MBR. Only
        // GPT headers and arrays are published during a slot transition.
        after.mbr.clone_from(&self.observed.mbr);
        Ok(Prepared { disk: self, after })
    }

    #[cfg(test)]
    pub(crate) fn commit(&self, changes: &Changes) -> Result<Snapshot> {
        self.prepare(changes)?.publish().map_err(|error| error.message())
    }

    pub(crate) fn restore(&self) -> Result<()> {
        write_metadata(&self.file, &self.normalized)?;
        write_checked(&self.file, 0, &self.normalized.mbr)?;
        let readback = Snapshot::read(&self.file, self.size, self.observed.sector, false)?;
        require(readback == self.normalized, "GPT restoration differs")
    }

    pub(crate) fn reread(&self, expected: &Snapshot) -> Result<Self> {
        let next = Self::read(&self.file, self.size, self.observed.sector, false)?;
        require(next.observed == *expected, "GPT changed while reloading the checked transaction state")?;
        Ok(next)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use crate::kernel_update::gpt_slots::{
        self, Change, ACTIVE, PRIORITY, SUCCESS,
    };
    use crate::kernel_update::transaction::Slot;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::process::{Command, Stdio};

    const SIZE: u64 = 64 * 1024 * 1024;
    const TABLE: &str = "\
label: gpt\n\
size=8M,name=boot_a,type=11111111-1111-1111-1111-111111111111\n\
size=8M,name=boot_b,type=22222222-2222-2222-2222-222222222222\n\
size=8M,name=abl_a,type=33333333-3333-3333-3333-333333333333\n\
size=8M,name=abl_b,type=44444444-4444-4444-4444-444444444444\n\
size=8M,name=userdata,type=55555555-5555-5555-5555-555555555555\n";

    pub(in crate::kernel_update) fn fixture(sector: u64) -> (Scratch, File, Disk) {
        let scratch = Scratch::new();
        let image = scratch.0.join("regular-file.img");
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(&image).unwrap();
        file.set_len(SIZE).unwrap();
        let mut writer = Command::new("/usr/sbin/sfdisk")
            .arg("--sector-size").arg(sector.to_string()).arg(&image)
            .stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        writer.stdin.take().unwrap().write_all(TABLE.as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());

        let initial = Disk::read(&file, SIZE, sector, false).unwrap();
        let setup = [("boot_a", ACTIVE | PRIORITY | SUCCESS), ("abl_a", ACTIVE), ("boot_b", SUCCESS)]
            .into_iter().map(|(name, attrs)| (name.into(), Change {
                type_guid: initial.parts[name].type_guid.clone(), attrs,
            })).collect();
        initial.commit(&setup).unwrap();
        let baseline = Disk::read(&file, SIZE, sector, false).unwrap();
        (scratch, file, baseline)
    }

    #[test]
    fn serializes_only_private_metadata_before_commit_and_refuses_stale_observations() {
        for sector in [512, 4096] {
            let (_scratch, file, baseline) = fixture(sector);
            gpt_slots::require_selected(&baseline.parts, Slot::A).unwrap();
            let changes = gpt_slots::prepare(&baseline.parts, Slot::A, false).unwrap();
            let _preview = baseline.preview(&changes).unwrap();
            assert_eq!(&Snapshot::read(&file, SIZE, sector, false).unwrap(), baseline.observed());
            let published = baseline.commit(&changes).unwrap();
            assert_eq!(published.mbr, baseline.observed().mbr);
            assert!(baseline.reread(baseline.observed()).is_err());
            let staged = baseline.reread(&published).unwrap();
            gpt_slots::require_selected(&staged.parts, Slot::B).unwrap();
            assert_eq!(staged.parts["boot_b"].type_guid, baseline.parts["boot_a"].type_guid);
            assert_eq!(staged.parts["userdata"], baseline.parts["userdata"]);
            assert!(baseline.commit(&changes).is_err());

            let disallowed = [("userdata".to_owned(), Change {
                type_guid: staged.parts["userdata"].type_guid.clone(),
                attrs: 1,
            })].into_iter().collect();
            assert!(staged.commit(&disallowed).is_err());
            assert_eq!(Snapshot::read(&file, SIZE, sector, false).unwrap(), published);
            baseline.restore().unwrap();
            assert_eq!(&Snapshot::read(&file, SIZE, sector, false).unwrap(), baseline.observed());
        }
    }

    #[test]
    fn repairs_the_backup_retry_byte_without_changing_the_primary_partition_table() {
        for sector in [512, 4096] {
            let (_scratch, file, baseline) = fixture(sector);
            let changes = [("boot_a".to_owned(), Change {
                type_guid: baseline.parts["boot_a"].type_guid.clone(),
                attrs: ACTIVE | PRIORITY | (6 << 51),
            })].into_iter().collect();
            let accepted = baseline.commit(&changes).unwrap();
            let offset = accepted.backup_entries + (baseline.parts["boot_a"].number * 128 + 54) as u64;
            write_checked(&file, offset, &[0x3f]).unwrap();
            assert!(Disk::read(&file, SIZE, sector, false).is_err());
            let disk = Disk::read(&file, SIZE, sector, true).unwrap();
            assert_eq!(disk.observed().normalized(), accepted);
            gpt_slots::require_selected(&disk.parts, Slot::A).unwrap();
            write_checked(&file, offset, &[0x2f]).unwrap();
            assert!(disk.prepare(&Changes::new()).is_err());
            write_checked(&file, offset, &[0x3f]).unwrap();
            assert_eq!(disk.commit(&Changes::new()).unwrap(), accepted);
            assert_eq!(Snapshot::read(&file, SIZE, sector, false).unwrap(), accepted);
        }
    }
}
