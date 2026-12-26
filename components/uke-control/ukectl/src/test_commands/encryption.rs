// SPDX-License-Identifier: MIT
//! Inspect the live root and the existing updater's trusted slot inventory.
//! No password, conversion, approval, or raw key material is involved.
use serde_json::{json, Value};
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    process::Command,
};

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn device(path: &Path) -> Option<u64> {
    let m = fs::metadata(path).ok()?;
    m.file_type().is_block_device().then_some(m.rdev())
}

fn command_line(line: &str) -> Option<&str> {
    let mut roots = line
        .split_ascii_whitespace()
        .filter_map(|s| s.strip_prefix("root="));
    let label = roots.next()?.strip_prefix("PARTLABEL=")?;
    (matches!(label, "userdata" | "linux") && roots.next().is_none()).then_some(label)
}

fn luks_mapping(name: &str, uuid: &str) -> bool {
    name == "uke-root"
        && uuid
            .strip_prefix("CRYPT-LUKS2-")
            .and_then(|s| s.strip_suffix("-uke-root"))
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn storage() -> Option<&'static str> {
    let label = command_line(&read("/proc/cmdline"))?.to_owned();
    let disk = fs::canonicalize(format!("/dev/disk/by-partlabel/{label}")).ok()?;
    let raw = device(&disk)?;
    let sys = |n| format!("/sys/dev/block/{}:{}", libc::major(n), libc::minor(n));
    let physical = fs::canonicalize(sys(raw)).ok()?;
    if !physical.to_str()?.contains("/1d84000.ufshc/")
        || !read(physical.join("uevent"))
            .lines()
            .any(|s| s == format!("PARTNAME={label}"))
    {
        return None;
    }
    let live = fs::metadata("/").ok()?.dev();
    let mapper = Path::new("/dev/mapper/uke-root");
    if live == raw {
        return (!mapper.try_exists().ok()?).then_some("plain");
    }
    if device(mapper)? != live {
        return None;
    }
    let dm = sys(live);
    let mut slaves = fs::read_dir(format!("{dm}/slaves")).ok()?;
    let slave = slaves.next()?.ok()?;
    if slaves.next().is_some() || fs::canonicalize(slave.path()).ok()? != physical {
        return None;
    }
    luks_mapping(
        &read(format!("{dm}/dm/name")),
        &read(format!("{dm}/dm/uuid")),
    )
    .then_some("luks2")
}

fn release_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.as_bytes()[0].is_ascii_digit()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
}

fn tools(s: &str) -> bool {
    release_ok(s)
        && [
            "root-setup",
            "root-policy",
            "root-shutdown",
            "root-convert",
            "uke-hwkm-luks",
        ]
        .iter()
        .all(|name| {
            fs::symlink_metadata(format!("/usr/libexec/senemos-uke/{s}/{name}"))
                .is_ok_and(|m| m.is_file() && m.uid() == 0 && m.mode() & 0o122 == 0o100)
        })
}

fn update() -> Option<Value> {
    if unsafe { libc::geteuid() } == 0 {
        return crate::update_status::inspect_locked().ok().map(|(v, _)| v);
    }
    let out = Command::new("/usr/bin/pkexec")
        .args(["/usr/libexec/uke-control/update-status", "--json"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn slots(status: &Value, kernel: &str, check: impl Fn(&str) -> bool) -> ([bool; 2], bool) {
    let items = status["slots"].as_array().map_or(&[][..], |v| v.as_slice());
    let ok = ["a", "b"].map(|id| {
        let mut found = items.iter().filter(|v| v["slot"] == id);
        let Some(s) = found.next() else { return false };
        items.len() == 2
            && found.next().is_none()
            && s["bootable"] == true
            && s["kernel_release"]
                .as_str()
                .is_some_and(|r| check(r) && (status["current_slot"] != id || r == kernel))
    });
    let a = &status["kernel_approval"];
    let approved = status["available"] == true
        && status["complete"] == true
        && status["issues"] == json!([])
        && status["pending_slot_switch"] == false
        && status["running_kernel"] == kernel
        && matches!(status["current_slot"].as_str(), Some("a" | "b"))
        && status["current_slot"] == status["next_boot_slot"]
        && status["current_slot"] == a["accepted_slot"]
        && a["running_kernel_approved"] == true
        && a["accepted_kernel_verified"] == true
        && a["accepted_kernel"] == kernel;
    (ok, approved)
}

fn minimum(kernel: &str, setup: bool) -> Option<u8> {
    if !tools(kernel) {
        return None;
    }
    let policy = format!("/usr/libexec/senemos-uke/{kernel}/root-policy");
    let action = if setup {
        "encrypt-first-setup"
    } else {
        "encrypt"
    };
    let out = Command::new("/usr/bin/bash")
        .env_clear()
        .args([&policy, "--minimum-charge", action])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let n = std::str::from_utf8(&out.stdout)
        .ok()?
        .trim()
        .parse::<u8>()
        .ok()?;
    (1..=100)
        .contains(&n)
        .then_some(if setup && matches!(n, 30 | 35) { 36 } else { n })
}

fn mount_ok(mounts: &str) -> bool {
    mounts.lines().any(|line| {
        let Some((left, right)) = line.split_once(" - ") else {
            return false;
        };
        let fields: Vec<_> = left.split_ascii_whitespace().collect();
        fields.get(3..5) == Some(&["/", "/"][..])
            && fields
                .get(5)
                .is_some_and(|opts| opts.split(',').any(|s| s == "rw"))
            && right.starts_with("ext4 ")
    })
}

fn free_space() -> bool {
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a successful statvfs call initializes the output structure.
    let s = unsafe {
        if libc::statvfs(c"/".as_ptr(), stat.as_mut_ptr()) != 0 {
            return false;
        }
        stat.assume_init()
    };
    s.f_bavail.saturating_mul(s.f_frsize) >= 2 * 1024 * 1024 * 1024
}

pub(super) fn run(as_json: bool) -> u8 {
    let dt = fs::read("/proc/device-tree/compatible").unwrap_or_default();
    let board = ["xiaomi,uke", "qcom,sm7675"]
        .iter()
        .all(|s| dt.split(|b| *b == 0).any(|v| v == s.as_bytes()));
    let kernel = read("/proc/sys/kernel/osrelease");
    let root = if board { storage() } else { None };
    let active = root == Some("luks2");
    let setup = Path::new("/etc/uke-first-encryption").is_file()
        && !Path::new("/etc/plasma-setup-done").exists();
    let status = if board { update() } else { None };
    let ([a, b], approved) = slots(status.as_ref().unwrap_or(&Value::Null), &kernel, tools);
    let battery = read("/sys/class/power_supply/qcom-battmgr-bat/capacity")
        .parse::<u8>()
        .ok()
        .filter(|v| *v <= 100);
    let power = read("/sys/class/power_supply/qcom-battmgr-usb/online") == "1";
    let charge = if board && !active {
        minimum(&kernel, setup)
    } else {
        None
    };
    let mut blockers = Vec::new();
    if !board {
        blockers.push("unsupported_device");
    } else {
        if root.is_none() {
            blockers.push("root_unverified");
        }
        if !mount_ok(&read("/proc/self/mountinfo")) {
            blockers.push("root_not_writable_ext4");
        }
        if !fs::metadata("/dev/uke-hwkm-luks").is_ok_and(|m| m.file_type().is_char_device()) {
            blockers.push("hwkm_device_missing");
        }
        if status.is_none() {
            blockers.push("slot_status_unavailable");
        } else {
            if !a {
                blockers.push("slot_a_unavailable_or_missing_tools");
            }
            if !b {
                blockers.push("slot_b_unavailable_or_missing_tools");
            }
            if !approved {
                blockers.push("kernel_not_approved_or_slot_change_pending");
            }
        }
        if !active {
            if !free_space() {
                blockers.push("need_2_gib_free");
            }
            if !power {
                blockers.push("connect_external_power");
            }
            match (battery, charge) {
                (_, None) => blockers.push("charge_policy_unavailable"),
                (None, _) => blockers.push("battery_unknown"),
                (Some(n), Some(required)) if n < required => blockers.push("battery_low"),
                _ => {}
            }
        }
    }
    let pass = blockers.is_empty();
    let report = json!({"root":root,"active":root.map(|_|active),"passed":pass,"first_setup":setup,
        "slot_a":a,"slot_b":b,"approved":approved,"battery":battery,"minimum":charge,
        "external_power":power,"blockers":blockers,"read_only":true});
    if as_json {
        println!("{report}");
    } else {
        println!(
            "Root encryption: {}",
            match root {
                Some("luks2") => "active (LUKS2)",
                Some(_) => "plain ext4 candidate",
                None => "unknown",
            }
        );
        println!("Slot A: {a}   Slot B: {b}   Approved: {approved}");
        if let Some(n) = charge {
            println!(
                "Power: {power}   Battery: {}   Required: {n}%",
                battery.map_or("unknown".to_owned(), |v| format!("{v}%"))
            );
        }
        for item in blockers {
            println!("  - {item}");
        }
        println!(
            "Read-only checks: {}. No conversion or unlock attempted.",
            if pass { "passed" } else { "blocked" }
        );
    }
    if pass {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_live_uke_luks2_identity() {
        let uuid = "CRYPT-LUKS2-00001111222233334444555566667777-uke-root";
        assert!(luks_mapping("uke-root", uuid));
        assert!(!luks_mapping("other", uuid));
        assert!(!luks_mapping("uke-root", &uuid.replace("LUKS2", "LUKS1")));
        assert!(!luks_mapping("uke-root", &uuid.replace("7777", "x")));
    }
    #[test]
    fn only_one_supported_root() {
        assert_eq!(command_line("rw root=PARTLABEL=userdata"), Some("userdata"));
        assert_eq!(command_line("root=PARTLABEL=linux rw"), Some("linux"));
        assert_eq!(
            command_line("root=PARTLABEL=linux root=PARTLABEL=userdata"),
            None
        );
        assert_eq!(command_line("root=PARTLABEL=super"), None);
        let mount = "31 5 253:0 / / rw,relatime - ext4 /dev/mapper/uke-root rw";
        assert!(mount_ok(mount));
        for bad in [
            mount.replace("rw,", "ro,"),
            mount.replace("ext4", "f2fs"),
            mount.replace("/ / ", "/ /home "),
        ] {
            assert!(!mount_ok(&bad));
        }
    }
    #[test]
    fn paired_slots_must_match_accepted_kernel() {
        let k = "7.4.0-20-senemos-development";
        let mut s = json!({"available":true,"complete":true,"issues":[],"pending_slot_switch":false,
            "current_slot":"b","next_boot_slot":"b","running_kernel":k,
            "kernel_approval":{"running_kernel_approved":true,"accepted_kernel_verified":true,"accepted_slot":"b","accepted_kernel":k},
            "slots":[{"slot":"a","bootable":true,"kernel_release":"7.3.9-64-unstable"},{"slot":"b","bootable":true,"kernel_release":k}]});
        assert_eq!(slots(&s, k, release_ok), ([true, true], true));
        assert_eq!(slots(&s, k, |release| release == k), ([false, true], true));
        s["pending_slot_switch"] = true.into();
        assert!(!slots(&s, k, release_ok).1);
        s["slots"][0]["slot"] = "b".into();
        assert_eq!(slots(&s, k, release_ok).0, [false, false]);
        assert_eq!(slots(&Value::Null, k, release_ok), ([false, false], false));
        assert!(!release_ok("7.4.0/../../tmp"));
    }
    #[test]
    fn rejects_arguments_without_running_a_probe() {
        for json in [false, true] {
            let err =
                super::super::run(&["encryption".into(), "--approve".into()], json).unwrap_err();
            assert_eq!(err.1, 64);
        }
    }
}
