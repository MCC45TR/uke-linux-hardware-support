// SPDX-License-Identifier: MIT

use crate::{process, state};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const BATTERY: &str = "sys/class/power_supply/qcom-battmgr-bat";
const USB: &str = "sys/class/power_supply/qcom-battmgr-usb";
const COMPATIBLE: &str = "sys/firmware/devicetree/base/compatible";
const UDEVADM: &str = "/usr/bin/udevadm";

fn ready(root: &Path) -> bool {
    if !root.join("run/systemd/system").is_dir() || !root.join(BATTERY).exists() || !root.join(USB).exists() {
        return false;
    }
    let Ok(file) = File::open(root.join(COMPATIBLE)) else { return false };
    let mut data = Vec::new();
    file.take(4097).read_to_end(&mut data).is_ok() && data.len() <= 4096
        && data.split(|&byte| byte == 0).any(|entry| entry == b"xiaomi,uke")
}

fn refresh(mut invoke: impl FnMut(&[&str], Duration) -> bool) -> bool {
    invoke(&["control", "--reload"], Duration::from_secs(30))
        && invoke(&["trigger", "--action=change", "--settle", "/sys/class/power_supply/qcom-battmgr-bat",
            "/sys/class/power_supply/qcom-battmgr-usb"], Duration::from_secs(6))
}

pub(super) fn run() -> Result<(), String> {
    state::require_root()?;
    if ready(Path::new("/")) && !refresh(|arguments, timeout| {
        process::capture(Command::new(UDEVADM).args(arguments), timeout, 4096)
            .is_ok_and(|(status, _)| status.success())
    }) {
        eprintln!("Uke charge protection: power supply device refresh did not complete");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn requires_systemd_both_supplies_and_the_exact_board_name() {
        let path = std::env::temp_dir().join(format!("uke-power-coldplug-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let result = (|| {
            assert!(!ready(&path));
            fs::create_dir_all(path.join("run/systemd/system"))?;
            fs::create_dir_all(path.join(BATTERY))?;
            fs::create_dir_all(path.join(USB))?;
            fs::create_dir_all(path.join(COMPATIBLE).parent().unwrap())?;
            fs::write(path.join(COMPATIBLE), b"xiaomi,uke-unrelated\0qcom,sm7675\0")?;
            assert!(!ready(&path));
            fs::write(path.join(COMPATIBLE), b"xiaomi,uke\0qcom,sm7675\0")?;
            assert!(ready(&path));
            fs::remove_dir(path.join(USB))?;
            assert!(!ready(&path));
            Ok::<(), std::io::Error>(())
        })();
        fs::remove_dir_all(path).unwrap();
        result.unwrap();
    }

    #[test]
    fn reloads_before_triggering_only_the_two_fixed_supply_paths() {
        let mut calls = Vec::new();
        assert!(!refresh(|args, timeout| {
            calls.push((args.join(" "), timeout.as_secs()));
            false
        }));
        assert_eq!(calls, [(String::from("control --reload"), 30)]);
        calls.clear();
        assert!(refresh(|args, timeout| {
            calls.push((args.join(" "), timeout.as_secs()));
            true
        }));
        assert_eq!(calls, [
            (String::from("control --reload"), 30),
            (String::from("trigger --action=change --settle /sys/class/power_supply/qcom-battmgr-bat /sys/class/power_supply/qcom-battmgr-usb"), 6),
        ]);
    }
}
