// SPDX-License-Identifier: MIT
// Publish GPT changes and the UFS boot selection with verified recovery.

use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::io::{self, Write};

use crate::install_profile::stored::{bounded_read, Directory};
use crate::sha256::sha256;

use super::gpt_disk::{Disk, Prepared, WriteFailure};
use super::gpt_slots::Changes;
use super::gpt_snapshot::Snapshot;
use super::transaction::{release_token, Slot};
use super::ufs_lun::BootLun;

type Result<T> = std::result::Result<T, String>;

pub(crate) struct Edit<'a> {
    pub(crate) name: &'a str,
    pub(crate) disk: &'a Disk,
    pub(crate) changes: Changes,
}

struct Planned<'a> {
    name: &'a str,
    disk: &'a Disk,
    prepared: Prepared<'a>,
}

pub(crate) struct Transaction<'a> {
    disks: Vec<Planned<'a>>,
}

#[derive(Clone, Copy)]
pub(crate) enum BackupName {
    Disk,
    Observed,
    Maintenance,
}

pub(crate) trait SelectionDevice {
    fn query(&self) -> std::result::Result<Slot, &'static str>;
    fn select(&self, target: Slot) -> std::result::Result<(), &'static str>;
}

impl SelectionDevice for BootLun {
    fn query(&self) -> std::result::Result<Slot, &'static str> { BootLun::query(self) }
    fn select(&self, target: Slot) -> std::result::Result<(), &'static str> { BootLun::select(self, target) }
}

pub(crate) struct Selection<'a> {
    pub(crate) endpoint: &'a dyn SelectionDevice,
    pub(crate) before: Slot,
    pub(crate) target: Slot,
}

fn save_backup(directory: &Directory, name: &CStr, bytes: &[u8]) -> io::Result<()> {
    let backup = match directory.optional_file(name, libc::O_RDONLY)? {
        Some(file) => file,
        None => {
            let pending = directory.temporary(".gpt-")?;
            pending.file().write_all(bytes)?;
            match pending.commit_once(name) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
            directory.file(name, libc::O_RDONLY)?
        }
    };
    if bounded_read(&backup, bytes.len() as u64)? != bytes {
        return Err(io::Error::other("Durable GPT backup differs from current metadata"));
    }
    Ok(())
}

impl<'a> Transaction<'a> {
    pub(crate) fn plan(edits: impl IntoIterator<Item = Edit<'a>>) -> Result<Self> {
        let mut names = BTreeSet::new();
        let mut descriptors = BTreeSet::new();
        let mut disks = Vec::new();
        for edit in edits {
            if !release_token(edit.name) || !names.insert(edit.name) || !descriptors.insert(edit.disk.identity()?) {
                return Err("Ambiguous metadata maintenance target".into());
            }
            if edit.changes.is_empty() && !edit.disk.observed().needs_backup_repair() {
                continue;
            }
            let prepared = edit.disk.prepare(&edit.changes)?;
            disks.push(Planned { name: edit.name, disk: edit.disk, prepared });
        }
        Ok(Self { disks })
    }

    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.disks.iter().map(|disk| disk.name)
    }

    fn backups(&self, directory: &Directory, naming: BackupName) -> Result<()> {
        for disk in &self.disks {
            let bytes = disk.disk.observed().bytes_for_backup();
            let name = match naming {
                BackupName::Disk => format!("{}.gpt", disk.name),
                BackupName::Observed => format!("{}-{}.gpt", disk.name, sha256(&bytes)?),
                BackupName::Maintenance => {
                    let observed = disk.disk.observed();
                    let format = if observed.entries != observed.backup_array { "boot-retry-v3" } else { "crc-only-v2" };
                    format!("{format}-{}-{}.gpt", sha256(&bytes)?, disk.name)
                }
            };
            let name = CString::new(name).map_err(|_| "Invalid GPT backup name")?;
            save_backup(directory, &name, &bytes).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    // Restore a completed quarantine only after its exact published metadata
    // and the original boot bytes have been verified by the caller.
    pub(super) fn restore_published(&self, published: &[(&str, Snapshot)]) -> Result<()> {
        if published.len() != self.disks.len() {
            return Err("Missing development quarantine restoration context".into());
        }
        for ((name, expected), disk) in published.iter().zip(&self.disks) {
            if *name != disk.name {
                return Err("Development quarantine identity differs".into());
            }
            disk.disk.reread(expected)?;
        }
        for disk in self.disks.iter().rev() {
            disk.prepared.restore()?;
        }
        Ok(())
    }

    pub(crate) fn execute(
        &self, directory: &Directory, naming: BackupName, selection: Option<Selection<'_>>,
        save: impl FnOnce() -> Result<()>,
        verify: impl FnOnce() -> Result<()>,
        restore_record: impl FnOnce() -> Result<()>,
    ) -> Result<Vec<(&'a str, Snapshot)>> {
        if let Some(selection) = &selection {
            if selection.endpoint.query()? != selection.before {
                return Err("UFS selection changed before metadata transaction".into());
            }
        }
        self.backups(directory, naming)?;
        let mut started = 0;
        let mut selecting = false;
        let published = (|| {
            save()?;
            let mut snapshots = Vec::with_capacity(self.disks.len());
            for disk in &self.disks {
                match disk.prepared.publish() {
                    Ok(snapshot) => {
                        started += 1;
                        snapshots.push((disk.name, snapshot));
                    }
                    Err(WriteFailure::BeforeWrite(error)) => return Err(error.into()),
                    Err(WriteFailure::AfterWriteStarted(error)) => {
                        started += 1;
                        return Err(error.into());
                    }
                }
            }
            if let Some(selection) = &selection {
                if selection.endpoint.query()? != selection.before {
                    return Err("UFS selection changed during metadata transaction".into());
                }
                if selection.before != selection.target {
                    selecting = true;
                    selection.endpoint.select(selection.target)?;
                }
            }
            verify()?;
            Ok(snapshots)
        })();
        let Err(ref failed) = published else { return published };
        let mut recovery_errors = Vec::new();
        for disk in self.disks[..started].iter().rev() {
            if let Err(error) = disk.prepared.restore() {
                recovery_errors.push(format!("{}: {error}", disk.name));
            }
        }
        if let Some(selection) = selection.filter(|_| recovery_errors.is_empty()) {
            let restored = if selecting {
                selection.endpoint.select(selection.before)
            } else {
                selection.endpoint.query().and_then(|current| {
                    if current != selection.before { Err("UFS selection changed outside this transaction") } else { Ok(()) }
                })
            };
            if let Err(error) = restored {
                recovery_errors.push(error.into());
            }
        }
        if recovery_errors.is_empty() {
            match restore_record() {
                Ok(()) => return Err(format!("Slot selection failed ({failed}); original GPT, UFS selection and approval record were restored")),
                Err(error) => recovery_errors.push(error),
            }
        }
        Err(format!("Slot selection failed ({failed}); restoration failed ({}); preserve transaction metadata and use recovery before rebooting",
            recovery_errors.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use crate::kernel_update::{gpt_disk::tests::fixture, gpt_slots};
    use std::cell::Cell;

    struct Lun {
        current: Cell<Slot>,
        fail: Cell<bool>,
    }

    impl SelectionDevice for Lun {
        fn query(&self) -> std::result::Result<Slot, &'static str> {
            Ok(self.current.get())
        }

        fn select(&self, target: Slot) -> std::result::Result<(), &'static str> {
            self.current.set(target);
            if self.fail.replace(false) { Err("Synthetic lost UFS reply") } else { Ok(()) }
        }
    }

    #[test]
    fn restores_changed_disks_and_ufs_after_a_lost_selection_reply() {
        let (_a, _first_file, first) = fixture(512);
        let (_b, _second_file, second) = fixture(4096);
        let planned = Transaction::plan([Edit {
            name: "first", disk: &first, changes: gpt_slots::prepare(&first.parts, Slot::A, false).unwrap(),
        }, Edit {
            name: "second", disk: &second, changes: gpt_slots::prepare(&second.parts, Slot::A, false).unwrap(),
        }]).unwrap();
        assert_eq!(planned.names().collect::<Vec<_>>(), ["first", "second"]);
        let backups = Scratch::new();
        let lun = Lun { current: Cell::new(Slot::A), fail: Cell::new(true) };
        let approval = Cell::new(false);
        let result = planned.execute(&backups.directory(), BackupName::Observed,
            Some(Selection { endpoint: &lun, before: Slot::A, target: Slot::B }),
            || { approval.set(true); Ok(()) },
            || panic!("selection rejected before final validation"),
            || { approval.set(false); Ok(()) },
        );
        assert!(result.unwrap_err().contains("original GPT, UFS selection and approval record were restored"));
        assert!(!approval.get());
        assert_eq!(lun.query().unwrap(), Slot::A);
        assert!(first.reread(first.observed()).is_ok());
        assert!(second.reread(second.observed()).is_ok());
        let durable = std::fs::read_dir(&backups.0).unwrap().count();
        assert_eq!(durable, 2);
    }

    #[test]
    fn ordinary_handoff_keeps_verified_fallback_selected_before_image_replacement() {
        for (sector, running) in [(512, Slot::A), (4096, Slot::B)] {
            let (_scratch, _file, baseline) = fixture(sector);
            let stage = baseline.commit(&gpt_slots::prepare(&baseline.parts, Slot::A, false).unwrap()).unwrap();
            let mut trial = baseline.reread(&stage).unwrap();
            if running == Slot::A {
                let accepted = trial.commit(&gpt_slots::success(&trial.parts, Slot::B).unwrap()).unwrap();
                trial = trial.reread(&accepted).unwrap();
                let stage = trial.commit(&gpt_slots::prepare(&trial.parts, Slot::B, false).unwrap()).unwrap();
                trial = trial.reread(&stage).unwrap();
            }
            let good = running.opposite();
            let plan = Transaction::plan([Edit {
                name: "boot", disk: &trial,
                changes: gpt_slots::quarantine_trial(&trial.parts, running).unwrap(),
            }]).unwrap();
            assert!(trial.reread(trial.observed()).is_ok());

            let backups = Scratch::new();
            let lun = Lun { current: Cell::new(running), fail: Cell::new(true) };
            let switch = || Some(Selection { endpoint: &lun, before: running, target: good });
            assert!(plan.execute(&backups.directory(), BackupName::Observed, switch(),
                || Ok(()), || panic!("refused UFS selection"), || Ok(())).is_err());
            assert_eq!(lun.query().unwrap(), running);
            assert!(trial.reread(trial.observed()).is_ok());

            let snapshots = plan.execute(&backups.directory(), BackupName::Observed, switch(),
                || Ok(()), || Ok(()), || Ok(())).unwrap();
            assert_eq!(lun.query().unwrap(), good);
            let quarantined = trial.reread(&snapshots[0].1).unwrap();
            gpt_slots::require_fallback(&quarantined.parts, good).unwrap();
            assert_eq!(quarantined.parts["userdata"], trial.parts["userdata"]);
        }
    }

    #[test]
    fn detects_unwritten_concurrent_disk_without_overwriting_it_during_recovery() {
        let (_a, _first_file, first) = fixture(512);
        let (_b, second_file, second) = fixture(512);
        let planned = Transaction::plan([Edit {
            name: "first", disk: &first, changes: gpt_slots::prepare(&first.parts, Slot::A, false).unwrap(),
        }, Edit {
            name: "second", disk: &second, changes: gpt_slots::prepare(&second.parts, Slot::A, false).unwrap(),
        }]).unwrap();
        let alias = second.reread(second.observed()).unwrap();
        assert!(Transaction::plan([
            Edit { name: "second", disk: &second, changes: Changes::new() },
            Edit { name: "same-device", disk: &alias, changes: Changes::new() },
        ]).is_err());
        let unrelated = Disk::read(&second_file, 64 * 1024 * 1024, 512, false).unwrap();
        let external = unrelated.commit(&gpt_slots::block_inactive(&unrelated.parts, Slot::A, false).unwrap()).unwrap();
        let backups = Scratch::new();
        let result = planned.execute(&backups.directory(), BackupName::Disk, None,
            || Ok(()), || panic!("stale disk should reject"), || Ok(()),
        );
        assert!(result.unwrap_err().contains("concurrent storage mutation refused"));
        assert!(first.reread(first.observed()).is_ok());
        assert!(second.reread(&external).is_ok());
    }
}
