// SPDX-License-Identifier: MIT

use super::{capabilities, commit, devices::{self, Node, View}, executor, fastboot, filesystem,
    policy, records, render::Proposal, storage::{self, Storage}, wizard};
use crate::{collection, monotonic_ns, resize::maintenance, state, sysfs::Sysfs, update_status::disk::sha256};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::Path;

pub(super) const PLAN: &str = "org.uke.control.layout.plan.v2";
pub(super) const CONSENT: &str = "org.uke.control.layout.consent.v2";
pub(super) const MAX_AGE: u64 = 600_000;

fn require(condition: bool, reason: &str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(reason.to_owned()) }
}

pub(super) fn boot_ms() -> Result<u64, String> { monotonic_ns(libc::CLOCK_BOOTTIME).map(|value| value / 1_000_000) }

pub(super) fn boot_id() -> Result<String, String> {
    sha256(&state::read_bounded(Path::new("/proc/sys/kernel/random/boot_id"), 128).map_err(|_| "Cannot inspect the current boot ID")?)
}

pub(super) fn authorization(plan: &Value, consent: &Value, digest: &str, boot: &str, now: u64) -> Result<(), String> {
    let requires = if plan["data_loss"].as_bool().ok_or("Invalid layout confirmation contract")? { 2 } else { 1 };
    require(plan["schema"] == PLAN && plan["firmware_profile"] == records::PROFILE && consent["schema"] == CONSENT
        && consent["sha256"] == digest && consent["plan_sha256"] == plan["sha256"] && consent["boot_id_sha256"] == boot
        && plan["confirmations_required"] == requires && consent["approvals"] == requires && plan["no_changes_required"] != true
        && matches!(plan["route"].as_str(), Some("direct" | "shutdown"))
        && consent["expires_ms"].as_u64().is_some_and(|expiry| expiry >= now && expiry - now <= MAX_AGE),
        "Layout approval is stale, changed, incomplete or belongs to another boot")
}

struct CriticalSignals(libc::sigset_t);
impl CriticalSignals {
    fn block() -> Result<Self, String> {
        let mut mask = unsafe { std::mem::zeroed() };
        let mut previous = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut mask);
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] { libc::sigaddset(&mut mask, signal); }
            if libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous) != 0 {
                return Err("Cannot protect critical storage operation".into());
            }
        }
        Ok(Self(previous))
    }
}
impl Drop for CriticalSignals {
    fn drop(&mut self) { unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.0, std::ptr::null_mut()); } }
}

fn fields(plan: &Value, field: &str) -> Result<u64, String> { plan[field].as_u64().ok_or_else(|| format!("Missing numeric layout field {field}")) }

fn phase(directory: &File, progress: &mut Value, value: &str, replace: bool) -> Result<(), String> {
    progress["phase"] = value.into();
    progress["updated_utc"] = collection::utc_now()?.into();
    records::save_state(directory, progress, replace)?;
    println!("Uke layout: {value}");
    Ok(())
}

fn execute(current: &Storage, plan: &Value, proposal: &Proposal, job: &Path, directory: &File, shutdown: bool) -> Result<(), String> {
    let rows = plan["old_rows"].as_array().ok_or("Missing existing partition rows")?;
    let next = plan["new_rows"].as_array().ok_or("Missing approved partition rows")?;
    let preserve = plan["preserve_userdata"].as_bool().ok_or("Missing userdata file policy")?;
    let index = u32::try_from(fields(plan, "userdata_index")?).map_err(|_| "Invalid userdata index")?;
    let live = &current.filesystem;
    let capacity = fields(&current.identity, "bytes")?;
    let goal = fields(&next[0], "bytes")?;
    let begin = fields(&plan["pool"], "offset")?;
    for row in rows {
        let index = u32::try_from(fields(row, "index")?).map_err(|_| "Invalid approved partition index")?;
        require(!current.usage.holders.contains(&index) && !current.usage.swapping.contains(&index)
            && (!shutdown || !current.usage.mounted.contains(&index)),
            "Affected partitions must be free of holders, active swaps and offline mounts")?;
        if row["label"] != "userdata" || !preserve { drop(Node::open(&current.identity, row)?.file(true)?); }
    }
    require(rows[0]["index"] == index, "Current userdata identity changed")?;
    wizard::power()?;
    require(plan["finish"] != "fastboot" || fastboot(), "Bound bootloader restart support is required")?;
    if shutdown { drop(devices::writable_disk(&current.identity, &current.disk, true)?); }
    let disk = devices::writable_disk(&current.identity, &current.disk, false)?;
    let changes = commit::kernel_changes(plan)?;
    let mut applied = 0;
    let mut gpt_committed = false;
    commit::verify(&disk, &proposal.before)?;
    let mut progress = json!({"schema": "org.uke.control.layout.state.v1", "plan_sha256": plan["sha256"], "completed": false});
    phase(directory, &mut progress, "saving-gpt-snapshots", false)?;
    let result = (|| -> Result<(), String> {
        records::snapshot(&job.join("before-gpt"), &current.identity, &proposal.before)?;
        records::snapshot(&job.join("after-gpt"), &current.identity, &proposal.after)?;
        commit::verify(&disk, &proposal.before)?;
        phase(directory, &mut progress, "checking-filesystems", true)?;
        let user_node = Node::open(&current.identity, &rows[0])?;
        let mounted = current.usage.userdata_mount.as_deref();
        if preserve {
            if mounted.is_none() {
                let mut view = View::open(&user_node)?;
                executor::check(&live.name, &view.path)?;
                view.close()?;
            }
            if live.bytes.ok_or("Filesystem geometry must be verified before preservation")? > goal {
                phase(directory, &mut progress, "shrinking-userdata", true)?;
                executor::resize(&live.name, mounted, &user_node, goal, true)?;
            }
            let mut measured = filesystem::inspect(&disk, capacity, begin, current.partition_bytes)?;
            if let Some(mount) = mounted {
                storage::mounted_size(&disk, begin, user_node.number, current.partition_bytes, &mut measured, mount)?;
            }
            require(measured.bytes.is_some_and(|bytes| bytes <= goal) && measured.uuid == live.uuid,
                "Filesystem geometry or UUID differs from the approved userdata extent")?;
        }
        phase(directory, &mut progress, "updating-kernel-partitions", true)?;
        if !shutdown {
            if let Err(error) = commit::apply_kernel(&disk, &changes, &mut applied) {
                let hint = Path::new("/run/uke-control-layout-require-shutdown");
                if !hint.exists() { let _ = state::atomic_write(hint, b"Kernel refused a live partition update\n"); }
                return Err(error);
            }
        }
        let mut claims = BTreeMap::new();
        if !shutdown {
            for row in next.iter().filter(|row| row["role"] != "userdata" || !preserve) {
                let index = fields(row, "index")?;
                let node = Node::open(&current.identity, row)?;
                claims.insert(index, View::open(&node)?);
            }
        }
        phase(directory, &mut progress, "committing-gpt", true)?;
        commit::metadata(&disk, capacity, &proposal.before, &proposal.after)?;
        gpt_committed = true;
        if shutdown {
            const BLKRRPART: libc::c_ulong = 0x125f;
            require(unsafe { libc::ioctl(disk.as_raw_fd(), BLKRRPART) } == 0, "GPT committed but kernel reread failed; retain the external journal")?;
        } else {
            let current_path = current.identity["sysfs_path"].as_str().ok_or("Cannot identify admitted UFS uevent")?;
            let sys = Sysfs::new(Path::new("/sys"))?;
            let event = sys.resolve(&Path::new(current_path).join("uevent")).ok_or("Cannot identify admitted UFS uevent")?;
            // A uevent trigger has no value readback. The GPT and each
            // kernel partition extent are verified separately in this worker.
            use std::io::Write as _;
            use std::os::unix::fs::OpenOptionsExt as _;
            std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(event).and_then(|mut file| file.write_all(b"change\n")).map_err(|_| "Cannot notify udev of the reviewed layout")?;
        }
        phase(directory, &mut progress, "initializing-filesystems", true)?;
        for row in next {
            let node = Node::open(&current.identity, row)?;
            if row["role"] == "userdata" && preserve {
                let mut observed = filesystem::inspect(&disk, capacity, begin, goal)?;
                if let Some(mount) = mounted { storage::mounted_size(&disk, begin, node.number, goal, &mut observed, mount)?; }
                let before = observed.bytes.ok_or("Cannot verify accepted userdata geometry")?;
                if goal.saturating_sub(before) >= 16 << 20 {
                    progress["payload_replacement_or_growth_started"] = true.into();
                    phase(directory, &mut progress, "growing-userdata", true)?;
                    executor::resize(&live.name, mounted, &node, goal, false)?;
                }
            } else {
                let index = fields(row, "index")?;
                let view = match claims.entry(index) {
                    std::collections::btree_map::Entry::Vacant(entry) => entry.insert(View::open(&node)?),
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                };
                progress["payload_replacement_or_growth_started"] = true.into();
                phase(directory, &mut progress, &format!("formatting-{}", row["label"].as_str().ok_or("Missing volume label")?), true)?;
                executor::format(row, &view.path, view.number, view.bytes)?;
                view.close()?;
            }
        }
        phase(directory, &mut progress, "verifying-layout", true)?;
        commit::verify(&disk, &proposal.after)?;
        if preserve {
            let node = Node::open(&current.identity, &next[0])?;
            let mut observed = filesystem::inspect(&disk, capacity, begin, goal)?;
            if let Some(mount) = mounted { storage::mounted_size(&disk, begin, node.number, goal, &mut observed, mount)?; }
            require(observed.name == live.name && observed.uuid == live.uuid
                && observed.bytes.is_some_and(|size| size <= goal && goal - size < 16 << 20),
                "Final userdata geometry or preserved UUID differs from the approved result")?;
        }
        let owned = next.iter().filter(|row| row["role"] != "userdata").collect::<Vec<_>>();
        records::save_sealed(directory, "ownership.json", json!({"schema": "org.uke.control.layout.ownership.v1", "completed": true,
            "disk_guid": current.identity["disk_guid"], "unit_identity_sha256": current.identity["unit_identity_sha256"],
            "lun_address": current.identity["lun_address"], "original_manifest_sha256": plan["original_manifest_sha256"],
            "plan_sha256": plan["sha256"], "owned_rows": owned}))?;
        progress["completed"] = true.into();
        phase(directory, &mut progress, "completed", true)
    })();
    if let Err(error) = result {
        let previous = commit::verify(&disk, &proposal.before).is_ok();
        let observed = if previous { "before" } else if commit::verify(&disk, &proposal.after).is_ok() { "after" } else { "mixed-or-unreadable" };
        if applied != 0 && !gpt_committed {
            if previous { progress["kernel_restore_failed"] = commit::recover_kernel(&disk, &changes, &mut applied).is_err().into(); }
            else { progress["kernel_restore_skipped"] = true.into(); }
        }
        progress["completed"] = false.into();
        progress["gpt_state"] = observed.into();
        progress["gpt_committed"] = gpt_committed.into();
        progress["error"] = error.clone().into();
        if let Err(journal) = phase(directory, &mut progress, "failed-no-automatic-retry", true) { eprintln!("{journal}"); }
        return Err(error);
    }
    Ok(())
}

pub(super) fn run(job: &Path, digest: &str, shutdown: bool) -> Result<(), String> {
    state::require_root()?;
    let _maintenance = maintenance::lock(Path::new("/run/uke-control-maintenance.lock"), true)?;
    let _layout = maintenance::lock(Path::new("/run/uke-control-layout.lock"), true)?;
    let directory = records::trusted(job)?;
    let plan = records::load_sealed(&directory, "plan.json")?;
    let consent = records::load_sealed(&directory, "consent.json")?;
    authorization(&plan, &consent, digest, &boot_id()?, boot_ms()?)?;
    require(!records::present(&directory, "state.json")?, "Layout job already started; inspect its journal before another operation")?;
    require(shutdown == (plan["route"] == "shutdown"), "Layout route differs from approval")?;
    let current = storage::open()?;
    let original = records::original(&job.join("original-gpt"), &current.identity)?;
    let ownership = job.join("previous-ownership.json");
    let ownership = records::present(&directory, "previous-ownership.json")?.then_some(ownership.as_path());
    let (fresh, proposal) = policy::plan(policy::Evidence { disk: &current.disk, table: &current.table, identity: &current.identity,
        filesystem: &current.filesystem, usage: &current.usage, force_shutdown: Path::new("/run/uke-control-layout-require-shutdown").exists() },
        policy::Request { allocation: &plan["request"], original: &original, ownership,
            preserve: plan["preserve_userdata"] == true, fastboot: plan["finish"] == "fastboot", available: &capabilities() })?;
    for key in ["request", "original_manifest_sha256", "pool", "before", "after", "old_rows", "new_rows", "protected_records", "userdata_filesystem", "userdata_uuid"] {
        require(fresh[key] == plan[key], &format!("Layout changed after confirmation: {key}"))?;
    }
    for key in ["unit_identity_sha256", "lun_address", "disk_guid", "bytes", "logical_sector_bytes", "boot_id_sha256"] {
        require(!current.identity[key].is_null() && current.identity[key] == plan["target_identity"][key], "Target identity changed after confirmation")?;
    }
    let locator = storage::external_journal(job, &directory, &current.identity)?;
    require(["uuid", "relative", "device_sysfs"].iter().all(|key| locator[*key] == consent["journal"][*key]),
        "External journal identity changed")?;
    require(fresh["blockers"].as_array().is_some_and(Vec::is_empty) && (shutdown || fresh["route"] == "direct"),
        "Fresh layout verification refused the approved route")?;
    authorization(&plan, &consent, digest, &boot_id()?, boot_ms()?)?;
    wizard::power()?;
    let _signals = CriticalSignals::block()?;
    execute(&current, &plan, &proposal, job, &directory, shutdown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_the_exact_approval_count_and_same_boot_lease() {
        let seal = "a".repeat(64);
        let plan = json!({"schema": PLAN, "firmware_profile": records::PROFILE, "sha256": "b".repeat(64),
            "route": "shutdown", "data_loss": true, "confirmations_required": 2, "no_changes_required": false});
        let consent = json!({"schema": CONSENT, "sha256": seal, "plan_sha256": "b".repeat(64),
            "boot_id_sha256": "c".repeat(64), "approvals": 2, "expires_ms": MAX_AGE + 1});
        assert!(authorization(&plan, &consent, &seal, &"c".repeat(64), 1).is_ok());
        assert!(authorization(&plan, &consent, &seal, &"c".repeat(64), 0).is_err());
        assert!(authorization(&plan, &consent, &seal, &"c".repeat(64), MAX_AGE + 2).is_err());
        assert!(authorization(&plan, &consent, &seal, &"d".repeat(64), 1).is_err());
        let mut incomplete = consent;
        incomplete["approvals"] = 1.into();
        assert!(authorization(&plan, &incomplete, &seal, &"c".repeat(64), 1).is_err());
    }
}
