// SPDX-License-Identifier: Apache-2.0
// Ported from recovery-uke-ofox multiboot.cpp and layout.cpp at
// 8395560393f78bcbe2adeaedc44057c0aa7141de for the Fedora userdata-only scope.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
const PRECISION: u64 = 1_000_000;
const ROLES: [&str; 8] = ["userdata", "esp", "linux_boot", "linux", "linux_swap", "windows", "shared", "linux2"];
const FILESYSTEMS: [&str; 9] = ["fat32", "ntfs", "f2fs", "ext4", "btrfs", "zfs", "exfat", "linux-swap", "xfs"];

pub(super) fn known_role(label: &str) -> Option<&str> {
    let role = label.strip_prefix("uke_").unwrap_or(label);
    ROLES.contains(&role).then_some(role)
}

fn require(condition: bool, why: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(why.into()) }
}

fn fields(value: &Value, allowed: &[&str]) -> Result<(), String> {
    let fields = value.as_object().ok_or("Expected multiboot settings")?;
    if let Some(other) = fields.keys().find(|field| !allowed.contains(&field.as_str())) {
        return Err(format!("Unknown multiboot field: {other}"));
    }
    Ok(())
}

fn decimal(text: &str) -> Result<u64, String> {
    require(!text.is_empty() && text.len() <= 24, "Enter a decimal size with at most six decimal places")?;
    let parts = text.split_once(['.', ',']);
    let (whole, fraction) = parts.unwrap_or((text, ""));
    require(!whole.is_empty() && (parts.is_none() || !fraction.is_empty()), "A decimal requires digits on both sides")?;
    require(fraction.len() <= 6, "At most six decimal places are accepted")?;
    require(whole.bytes().chain(fraction.bytes()).all(|byte| byte.is_ascii_digit()),
        "Use decimal digits; signs, grouping, spaces and exponents are not accepted")?;
    let whole = whole.parse::<u64>().ok().and_then(|value| value.checked_mul(PRECISION)).ok_or("Requested size is too large")?;
    let fraction = fraction.parse::<u64>().unwrap_or(0) * 10u64.pow((6 - fraction.len()) as u32);
    whole.checked_add(fraction).ok_or_else(|| "Requested size is too large".into())
}

fn amount(size: &str, unit: &str, pool: u64) -> Result<u64, String> {
    require(pool <= i64::MAX as u64, "Layout pool exceeds supported storage offsets")?;
    let value = decimal(size)?;
    let (multiplier, divisor) = match unit {
        "%" => { require(value <= 100 * PRECISION, "Percentage must be between zero and 100")?; (pool, 100 * PRECISION) }
        "GB" => (1_000_000_000, PRECISION), "GiB" => (GIB, PRECISION),
        "MB" => (1_000_000, PRECISION), "MiB" => (MIB, PRECISION),
        _ => return Err("Select MB, MiB, GB, GiB or %".into()),
    };
    let bytes = u128::from(value) * u128::from(multiplier) / u128::from(divisor);
    require(bytes <= i64::MAX as u128, "Requested byte count exceeds signed storage offsets")?;
    Ok(bytes as u64)
}

fn minimum(role: &str) -> u64 {
    match role {
        "userdata" => 64 * GIB, "esp" | "linux_boot" => 512_000_000, "linux" | "linux2" => 40 * GIB,
        "windows" => 50 * GIB, "linux_swap" => GIB, _ => 32 * MIB,
    }
}

fn label_ok(label: &str, role: &str) -> bool {
    !label.is_empty() && label.len() <= 36 && !label.starts_with('-') && label != "userdata"
        && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
        && (!ROLES.contains(&label) || label == role)
}

#[derive(Debug)]
pub(super) struct Allocation { pub request: Value, pub rows: Vec<Value> }

pub(super) fn normalize(input: &Value, original_bytes: u64) -> Result<Allocation, String> {
    fields(input, &["schema", "format", "action", "advanced", "keep_userdata", "userdata_filesystem", "partitions", "order"])?;
    let restore = input["action"] == "restore-default";
    let advanced = input["advanced"].as_bool().ok_or("Select explicit advanced layout settings")?;
    let filesystem = input["userdata_filesystem"].as_str().filter(|name| matches!(*name, "ext4" | "f2fs" | "btrfs" | "xfs"))
        .ok_or("Choose a reviewed userdata filesystem")?;
    require(input["schema"] == 1 && input["format"] == "uke-multiboot-request" && input["keep_userdata"] == true
        && (restore || input["action"] == "setup"), "Userdata must remain inside its original pool")?;
    let entries = input["partitions"].as_array().filter(|items| items.len() <= 7).ok_or("Select at most seven multiboot partitions")?;
    require(restore == entries.is_empty(), "Restoration creates userdata only; setup requires at least one other partition")?;
    require(input.get("order").is_none() || (advanced && !restore), "Custom order requires advanced setup mode")?;
    let pool = if restore { original_bytes } else { original_bytes / MIB * MIB };
    let mut remaining = pool;
    let mut selected = BTreeMap::new();
    let mut labels = BTreeSet::new();
    for raw in entries {
        fields(raw, &["role", "size", "unit", "filesystem", "label"])?;
        let role = raw["role"].as_str().filter(|role| *role != "userdata" && ROLES.contains(role)).ok_or("Select a supported partition role")?;
        let size = raw["size"].as_str().ok_or("Select a supported partition size")?;
        let unit = raw["unit"].as_str().ok_or("Select a supported partition unit")?;
        let fs = raw["filesystem"].as_str().filter(|name| FILESYSTEMS.contains(name)).ok_or("Select a supported filesystem name")?;
        let fixed = match role { "esp" => Some("fat32"), "windows" => Some("ntfs"), "linux_swap" => Some("linux-swap"), _ => None };
        require(fixed.is_none_or(|expected| expected == fs), "ESP, Windows and Linux swap filesystem types are fixed")?;
        let label = match raw.get("label") {
            Some(value) if advanced => value.as_str().ok_or("Invalid custom GPT name")?,
            Some(_) => return Err("Custom GPT names require advanced mode".into()),
            None => role,
        };
        require(label_ok(label, role) && labels.insert(label), "GPT names must be unique ASCII identifiers of at most 36 characters")?;
        let requested = amount(size, unit, pool)?;
        require(requested >= minimum(role) && requested <= pool, "Requested allocation is outside the selected partition bounds")?;
        let bytes = requested.div_ceil(MIB).checked_mul(MIB).ok_or("Requested allocation overflows storage")?;
        require(role != "esp" || bytes <= 4 * GIB, "ESP cannot exceed 4 GiB")?;
        remaining = remaining.checked_sub(bytes).ok_or("Selected allocations exceed original userdata capacity")?;
        let row = json!({"role": role, "label": label, "size": size, "unit": unit, "filesystem": fs, "bytes": bytes, "requested_bytes": requested});
        require(selected.insert(role, row).is_none(), "Select every multiboot role only once")?;
    }
    require(!selected.contains_key("windows") || selected.contains_key("esp"), "Windows requires an ESP")?;
    require(!selected.contains_key("linux_boot") || selected.contains_key("linux") || selected.contains_key("linux2"),
        "A separate Linux boot partition requires a Linux root")?;
    require(restore || remaining >= minimum("userdata"), "Keep at least 64 GiB for userdata")?;
    selected.insert("userdata", json!({"role": "userdata", "label": "userdata", "filesystem": filesystem,
        "size": "", "unit": "remaining", "bytes": remaining, "requested_bytes": remaining}));
    let order = if let Some(order) = input.get("order") {
        let values = order.as_array().filter(|order| order.len() == selected.len()).ok_or("Order must include every selected partition once")?;
        let mut seen = BTreeSet::new();
        let mut order = Vec::new();
        for value in values {
            let role = value.as_str().filter(|role| selected.contains_key(role) && seen.insert(*role))
                .ok_or("Custom order contains a missing, duplicate or disabled role")?;
            order.push(role);
        }
        require(order.first() == Some(&"userdata"), "Custom layout order must keep userdata first")?;
        order
    } else { ROLES.into_iter().filter(|role| selected.contains_key(role)).collect::<Vec<_>>() };
    let mut request = input.clone();
    request["partitions"] = json!(ROLES.into_iter().skip(1).filter_map(|role| {
        let mut row = selected.get(role)?.as_object()?.clone();
        row.shift_remove("bytes");
        row.shift_remove("requested_bytes");
        if !advanced { row.shift_remove("label"); }
        Some(row)
    }).collect::<Vec<_>>());
    let rows = order.into_iter().map(|role| selected.remove(role).expect("validated role order")).collect();
    Ok(Allocation { request, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_only_from_userdata_and_enforces_fixed_filesystems_and_order() {
        let input = json!({"schema": 1, "format": "uke-multiboot-request", "action": "setup", "advanced": true,
            "keep_userdata": true, "userdata_filesystem": "ext4", "partitions": [
                {"role": "linux", "size": "40", "unit": "GiB", "filesystem": "btrfs"},
                {"role": "esp", "size": "0,6", "unit": "GB", "filesystem": "fat32"}], "order": ["userdata", "esp", "linux"]});
        let allocated = normalize(&input, 256 * GIB).unwrap();
        assert_eq!(allocated.rows[0]["role"], "userdata");
        assert_eq!(allocated.rows[2]["bytes"], 40 * GIB);
        assert_eq!(allocated.request["partitions"][0]["role"], "esp");
        assert_eq!(allocated.rows.iter().map(|row| row["bytes"].as_u64().unwrap()).sum::<u64>(), 256 * GIB);
        assert!(normalize(&input, 80 * GIB).is_err());
        let mut wrong = input.clone();
        wrong["order"] = json!(["esp", "userdata", "linux"]);
        assert!(normalize(&wrong, 256 * GIB).is_err());
        wrong = input.clone();
        wrong["partitions"][1]["filesystem"] = "ext4".into();
        assert!(normalize(&wrong, 256 * GIB).is_err());
    }
}
