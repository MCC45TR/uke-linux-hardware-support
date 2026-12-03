// SPDX-License-Identifier: MIT AND Apache-2.0
// Preserve the installed layout engine's admission checks and confirmation policy.

use super::{allocation, filesystem::{self, Filesystem}, records::{self, Original}, render::{self, Proposal}, storage::Use};
use crate::update_status::disk::sha256;
use serde_json::{json, Value};
use std::fs::File;
use std::path::Path;

const MIB: u64 = 1 << 20;
const OWNERSHIP: &str = "Existing children require a verified completed creation receipt";

pub(super) struct Evidence<'a> {
    pub disk: &'a File,
    pub table: &'a Value,
    pub identity: &'a Value,
    pub filesystem: &'a Filesystem,
    pub usage: &'a Use,
    pub force_shutdown: bool,
}

pub(super) struct Request<'a> {
    pub allocation: &'a Value,
    pub original: &'a Original,
    pub ownership: Option<&'a Path>,
    pub preserve: bool,
    pub fastboot: bool,
    pub available: &'a [Value],
}

fn require(value: bool, why: &'static str) -> Result<(), String> {
    if value { Ok(()) } else { Err(why.into()) }
}

pub(super) fn plan(evidence: Evidence<'_>, request: Request<'_>) -> Result<(Value, Proposal), String> {
    let original = &request.original.table;
    let originals = original["partitions"].as_array().filter(|rows| rows.len() <= 128)
        .ok_or("Original GPT partition inventory exceeds 128 records")?;
    let mut userdata = originals.iter().filter(|row| row["label"] == "userdata");
    let first = userdata.next().ok_or("Original userdata is missing")?;
    require(userdata.next().is_none() && first["attributes"] == 0, "Ambiguous or attributed original userdata")?;
    let mut protected = Vec::new();
    for row in originals.iter().filter(|row| row["label"] != "userdata") {
        require(row["label"].as_str().is_some_and(|label| allocation::known_role(label).is_none()),
            "Original GPT backup already contains a multiboot role")?;
        protected.push(row);
    }
    protected.extend(original["reserved_records"].as_array().ok_or("Missing original GPT reservation inventory")?);
    let size = first["bytes"].as_u64().ok_or("Original userdata size is unavailable")?;
    let sector = original["sector_bytes"].as_u64().filter(|&value| matches!(value, 512 | 4096)).ok_or("Missing original sector size")?;
    let capacity = original["bytes"].as_u64().filter(|&value| value <= i64::MAX as u64).ok_or("Missing original capacity")?;
    let start = first["start_lba"].as_u64().and_then(|value| value.checked_mul(sector)).ok_or("Invalid userdata pool start")?;
    let end = start.checked_add(size).filter(|&end| end <= capacity).ok_or("Invalid userdata pool end")?;

    let current = evidence.table["partitions"].as_array().filter(|rows| rows.len() <= 128)
        .ok_or("Live GPT partition inventory exceeds 128 records")?;
    let mut old = Vec::new();
    let mut children = Vec::new();
    let mut signature_blocker = false;
    for row in current {
        let offset = row["start_lba"].as_u64().and_then(|value| value.checked_mul(sector)).ok_or("Invalid GPT partition start")?;
        let bytes = row["bytes"].as_u64().filter(|&value| value != 0).ok_or("Invalid GPT partition size")?;
        let stop = offset.checked_add(bytes).filter(|&stop| stop <= capacity).ok_or("Invalid GPT partition end")?;
        if stop <= start || offset >= end { continue; }
        require(offset >= start && stop <= end, "A current partition crosses the original userdata boundary")?;
        if row["label"] != "userdata" { children.push(row.clone()); }
        let observed = filesystem::inspect(evidence.disk, capacity, offset, bytes)?;
        signature_blocker |= !observed.single_device || observed.external_journal || observed.ambiguous;
        let mut row = row.clone();
        let role = row["label"].as_str().and_then(allocation::known_role).unwrap_or("unclassified").to_owned();
        let fs = if observed.name == "vfat" { "fat32" } else { observed.name.as_str() };
        row["role"] = role.into();
        row["filesystem"] = fs.into();
        row["offset"] = offset.into();
        row["pool_offset"] = (offset - start).into();
        old.push(row);
    }
    old.sort_by_key(|row| row["offset"].as_u64());
    let Some(user) = old.first().filter(|row| row["label"] == "userdata") else { return Err("Userdata must be first".into()); };
    let user_index = user["index"].as_u64().and_then(|value| u32::try_from(value).ok()).ok_or("Invalid userdata index")?;
    if !children.is_empty() {
        records::ownership(request.ownership.ok_or(OWNERSHIP)?, evidence.identity, request.original, &children)?;
    }
    let allocation = allocation::normalize(request.allocation, size)?;
    let proposal = render::propose(evidence.disk, evidence.table, original, &children, &request.original.manifest, &allocation)?;
    let destination = proposal.rows.first().and_then(|row| row["bytes"].as_u64()).ok_or("Missing proposed userdata size")?;
    let used = |index: u32| evidence.usage.mounted.contains(&index) || evidence.usage.swapping.contains(&index)
        || evidence.usage.holders.contains(&index);
    let mut active_child = false;
    let mut removes_root = !request.preserve && evidence.usage.root_index == Some(user_index);
    for child in &children {
        let index = child["index"].as_u64().and_then(|value| u32::try_from(value).ok()).ok_or("Invalid owned partition index")?;
        active_child |= used(index);
        removes_root |= evidence.usage.root_index == Some(index);
    }

    let live = evidence.filesystem;
    let smaller = live.bytes.is_some_and(|bytes| bytes > destination);
    let larger = live.bytes.is_some_and(|bytes| bytes < destination);
    let mounted = evidence.usage.userdata_mount.is_some();
    let mut blockers = Vec::new();
    if request.preserve {
        if live.name != allocation.request["userdata_filesystem"].as_str().unwrap_or_default() || live.uuid.is_empty() {
            blockers.push("Preservation requires a verified unchanged userdata filesystem and UUID".into());
        }
        if smaller && live.name == "xfs" { blockers.push("XFS has no admitted shrink adapter".into()); }
        if smaller && live.name == "f2fs" { blockers.push("F2FS preservation shrink remains disabled after its integrity failure".into()); }
        if !matches!(live.name.as_str(), "ext4" | "f2fs" | "btrfs" | "xfs") {
            blockers.push("No reviewed userdata preservation adapter for this filesystem".into());
        }
        if live.bytes.is_none() { blockers.push("Filesystem geometry is not independently verified".into()); }
    }
    if !live.single_device || live.external_journal || live.ambiguous || signature_blocker {
        blockers.push("An affected filesystem has ambiguous signatures or dependencies outside its admitted partition".into());
    }
    if removes_root && !request.fastboot { blockers.push("Replacing the running root requires final fastboot".into()); }

    let same_table = proposal.before.iter().zip(&proposal.after).all(|(before, after)| {
        before.name == after.name && before.offset == after.offset && before.bytes == after.bytes
    });
    let full = live.bytes.is_some_and(|bytes| bytes <= destination && destination - bytes < 16 * MIB);
    let same_children = proposal.rows.iter().filter(|row| row["role"] != "userdata").all(|row| {
        let kind = if row["filesystem"] == "linux-swap" { "swap".into() } else { row["filesystem"].clone() };
        old.iter().any(|original| original["index"] == row["index"] && original["filesystem"] == kind)
    });
    let unchanged = same_table && request.preserve && full && same_children;
    if !unchanged {
        for row in proposal.rows.iter().filter(|row| row["role"] != "userdata" || !request.preserve) {
            let filesystem = row["filesystem"].as_str().ok_or("Missing planned filesystem")?;
            if !request.available.iter().any(|cap| cap["filesystem"] == filesystem && cap["available"] == true) {
                blockers.push(format!("Native format/check adapter is unavailable: {filesystem}"));
            }
            let minimum = match filesystem { "btrfs" => 256, "f2fs" | "xfs" | "fat32" => 512, _ => 32 } * MIB;
            if row["bytes"].as_u64().is_none_or(|bytes| bytes < minimum) {
                blockers.push("Volume is too small for its admitted native formatter".into());
            }
        }
    }
    let shutdown = evidence.force_shutdown || removes_root || active_child || evidence.usage.holders.contains(&user_index)
        || evidence.usage.swapping.contains(&user_index) || (!request.preserve && evidence.usage.mounted.contains(&user_index))
        || (request.preserve && mounted && ((smaller && live.name == "ext4") || (larger && live.name == "f2fs")));
    let route = if !blockers.is_empty() { "blocked" } else if unchanged { "none" } else if shutdown { "shutdown" } else { "direct" };
    let data_loss = !unchanged && (!request.preserve || !children.is_empty());
    let approvals = if unchanged { 0 } else if data_loss { 2 } else { 1 };
    let describe = |regions: &[super::gpt::Region]| -> Result<Vec<Value>, String> {
        regions.iter().map(|region| {
            let name = region.name.file().strip_suffix(".bin").expect("fixed GPT filename");
            Ok(json!({"name": name, "offset": region.offset, "bytes": region.bytes.len(), "sha256": sha256(&region.bytes)?}))
        }).collect()
    };
    let proposal_document = json!({
        "target_identity": evidence.identity, "request": allocation.request,
        "original_backup": "original-gpt", "original_manifest_sha256": request.original.manifest,
        "pool": {"source": "ORIGINAL_USERDATA_ONLY", "offset": start, "original_bytes": size,
            "bytes": size / MIB * MIB, "end_offset": end},
        "before": describe(&proposal.before)?, "after": describe(&proposal.after)?,
        "old_rows": old, "new_rows": proposal.rows, "protected_records": protected,
        "preserve_userdata": request.preserve, "finish": if request.fastboot { "fastboot" } else { "stay" },
        "route": route, "blockers": blockers, "oem_payload_writes": false,
        "data_loss": data_loss, "confirmations_required": approvals, "no_changes_required": unchanged,
        "root_partition_removed": removes_root, "userdata_index": user_index,
        "userdata_filesystem": live.name, "userdata_uuid": live.uuid,
        "userdata_filesystem_bytes": live.bytes.unwrap_or_default(), "userdata_mounted": mounted,
        "userdata_mount": evidence.usage.userdata_mount,
    });
    Ok((proposal_document, proposal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::gpt;

    #[test]
    fn routes_preserved_userdata_by_real_constraints_and_never_converts_shrink_to_erasure() {
        let Some(path) = std::env::var_os("UKE_LAYOUT_POOL_FIXTURE") else { return };
        let disk = File::open(path).unwrap();
        let capacity = disk.metadata().unwrap().len();
        let table = gpt::inspect(&disk, capacity, 512).unwrap();
        let original = Original { table: table.clone(), manifest: "a".repeat(64) };
        let user = table["partitions"].as_array().unwrap().iter().find(|row| row["label"] == "userdata").unwrap();
        let identity = json!({"disk_guid": table["disk_guid"]});
        let user_index = user["index"].as_u64().unwrap() as u32;
        let mut usage = Use { userdata_mount: Some("/".into()), root_index: Some(user_index), ..Use::default() };
        usage.mounted.insert(user_index);
        let volume_bytes = user["bytes"].as_u64().unwrap();
        let calculate = |filesystem: &str, setup: bool, preserve: bool, fastboot: bool| {
            let live = Filesystem { name: filesystem.into(), uuid: "fixture-uuid".into(), bytes: Some(volume_bytes),
                external_journal: false, encryption: None, ambiguous: false, single_device: true };
            let entries = if setup { json!([{"role": "linux", "filesystem": "ext4", "size": "40", "unit": "GiB"}]) } else { json!([]) };
            let allocation = json!({"schema": 1, "format": "uke-multiboot-request", "action": if setup { "setup" } else { "restore-default" },
                "keep_userdata": true, "advanced": false, "userdata_filesystem": filesystem, "partitions": entries});
            let caps = [json!({"filesystem": "ext4", "available": true})];
            plan(Evidence { disk: &disk, table: &table, identity: &identity, filesystem: &live, usage: &usage, force_shutdown: false },
                Request { allocation: &allocation, original: &original, ownership: None, preserve, fastboot, available: &caps }).unwrap().0
        };
        let no_op = calculate("ext4", false, true, false);
        assert_eq!(no_op["route"], "none");
        assert_eq!(no_op["confirmations_required"], 0);
        let ext4 = calculate("ext4", true, true, true);
        assert_eq!(ext4["route"], "shutdown");
        assert_eq!(ext4["confirmations_required"], 1);
        let f2fs = calculate("f2fs", true, true, true);
        assert_eq!(f2fs["route"], "blocked");
        assert_eq!(f2fs["preserve_userdata"], true);
        assert_eq!(f2fs["data_loss"], false);
        let replace = calculate("ext4", false, false, true);
        assert_eq!(replace["route"], "shutdown");
        assert_eq!(replace["confirmations_required"], 2);
        assert_eq!(calculate("ext4", false, false, false)["route"], "blocked");
        println!("PASS: Rust layout policy preserved userdata confirmation, shutdown and refusal routes");
    }
}
