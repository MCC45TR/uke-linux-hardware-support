// SPDX-License-Identifier: MIT

use crate::{charge, output, process, state, swap};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub fn require_board() -> Result<(), String> {
    let path = Path::new("/sys/firmware/devicetree/base/compatible");
    let compatibility = state::read_bounded(path, 4096).unwrap_or_default();
    let names = || compatibility.split_inclusive(|byte| *byte == 0);
    if names().any(|name| name == b"xiaomi,uke\0")
        && names().any(|name| name == b"qcom,sm7675\0")
    {
        return Ok(());
    }
    Err("This operation requires the Uke / SM7675 device tree".into())
}

pub fn run() -> Result<(), String> {
    state::require_root()?;
    require_board()?;
    let directory = Path::new(state::DIRECTORY);
    state::private_directory(directory)?;

    let results = [
        ("inventory", inventory(true).map(|_| "recorded")),
        ("swap", swap::apply().map(|()| "applied_or_noop")),
        ("legacy_charge", charge::restore_startup(directory)),
    ];
    let (receipt, outcome) = startup_receipt(results);
    let _lock = state::lock(directory, false)?;
    state::atomic_write(&directory.join("startup.json"), receipt.as_bytes())?;
    outcome
}

pub fn inventory(save: bool) -> Result<Vec<u8>, String> {
    if save {
        state::require_root()?;
    }
    let mut command = Command::new("/usr/bin/lsblk");
    command.args([
        "--json", "--bytes", "--output",
        "NAME,PATH,TYPE,SIZE,FSTYPE,LABEL,PARTLABEL,MOUNTPOINTS",
    ]);
    let (status, inventory) = process::capture(&mut command, Duration::from_secs(20), 16 << 20)
        .map_err(|_| "Partition inventory failed")?;
    if !status.success() {
        return Err("Partition inventory failed".into());
    }
    if !save {
        return Ok(inventory);
    }

    let directory = Path::new(state::DIRECTORY);
    let _lock = state::lock(directory, false)?;
    let first = directory.join("partitions-first-boot.json");
    if !first.try_exists().map_err(|error| error.to_string())? {
        state::atomic_write(&first, &inventory)?;
    }
    let current = directory.join("partitions-current.json");
    if !state::partition_snapshot_matches(&current, &inventory) {
        state::atomic_write(&current, &inventory)?;
    }
    Ok(inventory)
}

fn startup_receipt<const N: usize>(
    results: [(&str, Result<&str, String>); N],
) -> (String, Result<(), String>) {
    let mut receipt = String::from("{\"schema\":\"org.uke.control.startup.v1\",\"tasks\":{");
    let mut failures = String::new();
    for (index, (name, result)) in results.into_iter().enumerate() {
        if index != 0 {
            receipt.push(',');
        }
        output::quote(&mut receipt, name);
        match result {
            Ok(status) => {
                receipt.push_str(":{\"completed\":true,\"state\":");
                output::quote(&mut receipt, status);
            }
            Err(error) => {
                receipt.push_str(":{\"completed\":false,\"error\":");
                output::quote(&mut receipt, &error);
                write!(failures, "{name}: {error}; ").unwrap();
            }
        }
        receipt.push('}');
    }
    receipt.push_str("}}\n");
    let outcome = if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("Startup policies incomplete; inspect startup.json: {failures}"))
    };
    (receipt, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_each_startup_task_outcome_in_order() {
        for mask in 0..8 {
            let names = ["inventory", "swap", "legacy_charge"];
            let tasks = std::array::from_fn::<_, 3, _>(|index| {
                let result = if mask & (1 << index) == 0 {
                    Ok("ok")
                } else {
                    Err("failed \"task\"\n".into())
                };
                (names[index], result)
            });
            let (receipt, outcome) = startup_receipt(tasks);
            assert_eq!(outcome.is_ok(), mask == 0);
            assert!(receipt.ends_with("}}\n"));
            for (index, name) in names.iter().enumerate() {
                let completed = mask & (1 << index) == 0;
                assert!(receipt.contains(&format!("\"{name}\":{{\"completed\":{completed}")));
            }
            if mask != 0 {
                assert!(receipt.contains("failed \\\"task\\\"\\u000a"));
            }
        }
    }
}
