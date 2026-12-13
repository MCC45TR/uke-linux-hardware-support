// SPDX-License-Identifier: MIT
// Pure QTI slot transitions from the retained slot-control.hpp.

use std::collections::BTreeMap;

use super::transaction::{require, Slot};

pub(crate) const ACTIVE: u64 = 1 << 50;
pub(crate) const SUCCESS: u64 = 1 << 54;
pub(crate) const UNBOOTABLE: u64 = 1 << 55;
pub(crate) const PRIORITY: u64 = 3 << 48;
pub(crate) const RETRIES: u64 = 7 << 51;
const FLAGS: u64 = 255 << 48;
const TRIAL: u64 = PRIORITY | ACTIVE | (3 << 51);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Partition {
    pub(crate) number: usize,
    pub(crate) type_guid: String,
    pub(crate) uuid: String,
    pub(crate) start: u64,
    pub(crate) size: u64,
    pub(crate) attrs: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Change {
    pub(crate) type_guid: String,
    pub(crate) attrs: u64,
}

pub(crate) type Parts = BTreeMap<String, Partition>;
pub(crate) type Changes = BTreeMap<String, Change>;

pub(super) fn boot(slot: Slot) -> &'static str {
    match slot {
        Slot::A => "boot_a",
        Slot::B => "boot_b",
    }
}

fn paired_b(a: &str) -> String {
    format!("{}b", &a[..a.len() - 1])
}

fn put(changes: &mut Changes, name: &str, source: &Partition, attrs: u64) {
    changes.insert(name.into(), Change { type_guid: source.type_guid.clone(), attrs });
}

pub(crate) fn require_selected(parts: &Parts, selected: Slot) -> Result<(), &'static str> {
    for (name, a) in parts.iter().filter(|(name, _)| name.ends_with("_a")) {
        let b = parts.get(&paired_b(name)).ok_or("Unpaired selected GPT partition")?;
        require((a.attrs & ACTIVE != 0) == (selected == Slot::A) && (b.attrs & ACTIVE != 0) == (selected == Slot::B),
            "GPT and UFS boot LUN selection differ")?;
    }
    Ok(())
}

pub(crate) fn block_inactive(parts: &Parts, running: Slot, retain_checkpoint: bool) -> Result<Changes, &'static str> {
    require_selected(parts, running)?;
    let mut changes = Changes::new();
    let good = boot(running);
    let next = boot(running.opposite());
    let (held, staged) = match (parts.get(good), parts.get(next)) {
        (Some(held), Some(staged)) => (held, staged),
        (None, None) => return Ok(changes),
        _ => return Err("Unpaired boot slot"),
    };
    require((held.attrs & SUCCESS != 0 || (retain_checkpoint && held.attrs & PRIORITY != 0))
        && held.attrs & UNBOOTABLE == 0, "Running boot must be retained before writing the inactive slot")?;
    if retain_checkpoint && held.attrs & SUCCESS == 0 {
        put(&mut changes, good, held, held.attrs | SUCCESS);
    }
    let attrs = (staged.attrs & !(SUCCESS | RETRIES | PRIORITY)) | UNBOOTABLE;
    if attrs != staged.attrs {
        put(&mut changes, next, staged, attrs);
    }
    Ok(changes)
}

pub(crate) fn development_trial(parts: &Parts, rearm: bool) -> Result<Changes, &'static str> {
    require_selected(parts, Slot::A)?;
    let mut changes = Changes::new();
    let (a, b) = match (parts.get("boot_a"), parts.get("boot_b")) {
        (Some(a), Some(b)) => (a, b),
        (None, None) => return Ok(changes),
        _ => return Err("Unpaired development boot slots"),
    };
    require(b.attrs & SUCCESS != 0 && b.attrs & UNBOOTABLE == 0, "Retained B must remain successful and bootable")?;
    let admissible = if rearm {
        a.attrs & UNBOOTABLE != 0 && a.attrs & (PRIORITY | RETRIES) == 0
    } else {
        a.attrs & UNBOOTABLE == 0 && a.attrs & PRIORITY != 0
    };
    require(a.attrs & SUCCESS == 0 && admissible, "Current A is not the expected unaccepted development trial")?;
    let attrs = if rearm { (a.attrs & !FLAGS) | TRIAL } else { (a.attrs & !(PRIORITY | RETRIES | SUCCESS)) | UNBOOTABLE };
    put(&mut changes, "boot_a", a, attrs);
    Ok(changes)
}

pub(crate) fn prepare(parts: &Parts, running: Slot, retain_checkpoint: bool) -> Result<Changes, String> {
    let mut changes = Changes::new();
    for (name_a, a) in parts.iter().filter(|(name, _)| name.ends_with("_a")) {
        let name_b = paired_b(name_a);
        let b = parts.get(&name_b).ok_or_else(|| format!("Unpaired GPT slot partition: {name_a}"))?;
        let ((name_old, old), (name_next, next)) = match running {
            Slot::A => ((name_a.as_str(), a), (name_b.as_str(), b)),
            Slot::B => ((name_b.as_str(), b), (name_a.as_str(), a)),
        };
        if a.size != b.size || old.attrs & ACTIVE == 0 || next.attrs & ACTIVE != 0 {
            return Err(format!("Incoherent QTI partition pair: {name_a}"));
        }
        let is_boot = name_a == "boot_a";
        if is_boot && old.attrs & PRIORITY == 0 {
            return Err("Current boot slot has no priority".into());
        }
        let retained = if retain_checkpoint { SUCCESS } else { 0 };
        let old_attrs = if is_boot { (old.attrs & !(PRIORITY | ACTIVE)) | (2 << 48) | retained } else { old.attrs & !ACTIVE };
        let next_attrs = if is_boot { (next.attrs & !FLAGS) | TRIAL } else { next.attrs | ACTIVE };
        put(&mut changes, name_next, old, next_attrs);
        put(&mut changes, name_old, next, old_attrs);
    }
    Ok(changes)
}

pub(crate) fn success(parts: &Parts, current: Slot) -> Result<Changes, &'static str> {
    let name = boot(current);
    let part = parts.get(name).ok_or("Current boot partition missing")?;
    require(part.attrs & ACTIVE != 0 && part.attrs & UNBOOTABLE == 0, "Cannot accept an inactive or unbootable slot")?;
    let mut changes = Changes::new();
    put(&mut changes, name, part, part.attrs | SUCCESS);
    Ok(changes)
}

pub(crate) fn fallback(parts: &Parts, running: Slot) -> Result<Changes, String> {
    let accepted = boot(running.opposite());
    let failed = boot(running);
    if parts.get(accepted).is_some_and(|part| part.attrs & SUCCESS == 0 || part.attrs & UNBOOTABLE != 0) {
        return Err("Fallback slot was not marked successful".into());
    }
    let mut changes = prepare(parts, running, false)?;
    for name in [accepted, failed] {
        if parts.contains_key(name) {
            let entry = changes.get_mut(name).ok_or("Unpaired fallback boot slot")?;
            if name == accepted {
                entry.attrs |= SUCCESS;
            } else {
                entry.attrs = (entry.attrs & !(SUCCESS | RETRIES)) | UNBOOTABLE;
            }
        }
    }
    Ok(changes)
}

pub(super) fn quarantine_trial(parts: &Parts, running: Slot) -> Result<Changes, String> {
    require_selected(parts, running)?;
    let good = running.opposite();
    match (parts.get(boot(good)), parts.get(boot(running))) {
        (Some(accepted), Some(trial)) => {
            require(accepted.attrs & SUCCESS != 0 && accepted.attrs & PRIORITY != 0
                && accepted.attrs & UNBOOTABLE == 0, "Ordinary handoff requires a bootable approved fallback")?;
            // ABL may consume the final retry before handing off to Linux.
            require(trial.attrs & PRIORITY != 0 && trial.attrs & (SUCCESS | UNBOOTABLE) == 0,
                "Ordinary handoff requires the selected unaccepted trial")?;
        }
        (None, None) => (),
        _ => return Err("Unpaired ordinary handoff boot partitions".into()),
    }
    fallback(parts, running)
}

pub(crate) fn require_fallback(parts: &Parts, good: Slot) -> Result<(), &'static str> {
    require_selected(parts, good)?;
    match (parts.get(boot(good)), parts.get(boot(good.opposite()))) {
        (Some(accepted), Some(rejected)) => require(
            accepted.attrs & SUCCESS != 0 && accepted.attrs & PRIORITY != 0 && accepted.attrs & UNBOOTABLE == 0
                && rejected.attrs & UNBOOTABLE != 0 && rejected.attrs & (SUCCESS | RETRIES | ACTIVE) == 0,
            "Fallback slot flags differ from the accepted return",
        ),
        (None, None) => Ok(()),
        _ => Err("Unpaired fallback boot slot"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(values: &[(&str, u64)]) -> Parts {
        values.iter().enumerate().map(|(index, (name, attrs))| {
            (name.to_string(), Partition {
                number: index, type_guid: format!("type{index}"), uuid: format!("id{index}"), start: 10 + index as u64, size: 1, attrs: *attrs,
            })
        }).collect()
    }

    fn apply(parts: &mut Parts, changes: Changes) {
        for (name, change) in changes {
            let entry = parts.get_mut(&name).unwrap();
            entry.attrs = change.attrs;
            entry.type_guid = change.type_guid;
        }
    }

    #[test]
    fn keeps_accepted_slot_while_staging_and_restores_the_original_boot_roles_on_fallback() {
        const OEM_BIT: u64 = 1 << 60;
        let mut parts = parts(&[
            ("boot_a", TRIAL | SUCCESS | OEM_BIT), ("boot_b", 0),
            ("firmware_a", ACTIVE | OEM_BIT), ("firmware_b", OEM_BIT), ("userdata", OEM_BIT),
        ]);
        let original = parts.clone();
        let quarantine = block_inactive(&parts, Slot::A, false).unwrap();
        assert_eq!(quarantine.len(), 1);
        assert_eq!(quarantine["boot_b"].attrs, UNBOOTABLE);
        apply(&mut parts, quarantine);
        let plan = prepare(&parts, Slot::A, false).unwrap();
        assert_ne!(plan["boot_b"].attrs & ACTIVE, 0);
        assert_eq!(plan["boot_b"].type_guid, parts["boot_a"].type_guid);
        assert!(!plan.contains_key("userdata"));
        apply(&mut parts, plan);
        assert!(success(&parts, Slot::A).is_err());
        assert!(success(&parts, Slot::B).is_ok());
        let return_plan = fallback(&parts, Slot::B).unwrap();
        apply(&mut parts, return_plan);
        require_fallback(&parts, Slot::A).unwrap();
        for name in ["boot_a", "boot_b", "firmware_a", "firmware_b", "userdata"] {
            assert_eq!(parts[name].type_guid, original[name].type_guid);
            assert_eq!(parts[name].attrs & OEM_BIT, original[name].attrs & OEM_BIT);
        }
    }

    #[test]
    fn refuses_unproven_checkpoints_and_keeps_development_rollbacks_local_to_boot_a() {
        let mut parts = parts(&[("boot_a", TRIAL), ("boot_b", SUCCESS), ("firmware_a", ACTIVE), ("firmware_b", 0)]);
        assert!(block_inactive(&parts, Slot::A, false).is_err());
        assert!(block_inactive(&parts, Slot::A, true).unwrap()["boot_a"].attrs & SUCCESS != 0);
        let quarantine = development_trial(&parts, false).unwrap();
        assert_eq!(quarantine.len(), 1);
        assert_ne!(quarantine["boot_a"].attrs & UNBOOTABLE, 0);
        apply(&mut parts, quarantine);
        let rearm = development_trial(&parts, true).unwrap();
        assert_eq!(rearm["boot_a"].attrs, TRIAL);
        parts.remove("firmware_b");
        assert!(prepare(&parts, Slot::A, false).is_err());
    }

    #[test]
    fn ordinary_handoff_quarantine_requires_a_bootable_fallback_and_unaccepted_trial() {
        for running in [Slot::A, Slot::B] {
            let good = running.opposite();
            let mut disk = parts(&[
                (boot(running), ACTIVE | PRIORITY), (boot(good), SUCCESS | (2 << 48)),
                ("firmware_a", if running == Slot::A { ACTIVE } else { 0 }),
                ("firmware_b", if running == Slot::B { ACTIVE } else { 0 }),
            ]);
            let original = disk.clone();
            let changes = quarantine_trial(&disk, running).unwrap();
            apply(&mut disk, changes);
            require_fallback(&disk, good).unwrap();
            assert_eq!(disk[boot(good)].attrs & SUCCESS, SUCCESS);
            assert_eq!(disk[boot(running)].attrs & (UNBOOTABLE | ACTIVE | RETRIES | SUCCESS), UNBOOTABLE);

            for (slot, attrs) in [
                (good, SUCCESS),
                (good, SUCCESS | PRIORITY | UNBOOTABLE),
                (good, PRIORITY),
                (running, ACTIVE | PRIORITY | SUCCESS),
                (running, ACTIVE | PRIORITY | UNBOOTABLE),
            ] {
                let mut invalid = original.clone();
                invalid.get_mut(boot(slot)).unwrap().attrs = attrs;
                assert!(quarantine_trial(&invalid, running).is_err());
            }
            let mut unpaired = original;
            unpaired.remove(boot(good));
            assert!(quarantine_trial(&unpaired, running).is_err());
        }
    }
}
