// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

const ROOT: &str = "/sys/kernel/mm/transparent_hugepage";
// Linux UAPI include/uapi/linux/prctl.h. Older libc releases omit this flag.
const PR_THP_DISABLE_EXCEPT_ADVISED: libc::c_ulong = 1 << 1;
pub const USAGE: &str = "Usage: ukectl thp status | thp set-size SIZE_KIB madvise|never | thp run advised|off -- COMMAND [ARGUMENTS...]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessMode {
    Advised,
    Off,
}

pub fn invocation(args: &[OsString]) -> Option<(ProcessMode, &OsStr, &[OsString])> {
    let [mode, separator, program, arguments @ ..] = args else { return None };
    let mode = match mode.to_str()? {
        "advised" => ProcessMode::Advised,
        "off" => ProcessMode::Off,
        _ => return None,
    };
    (separator == "--" && !program.is_empty()).then_some((mode, program, arguments))
}

pub fn exec(mode: ProcessMode, program: &OsStr, args: &[OsString]) -> Result<u8, String> {
    let (flag, expected) = match mode {
        ProcessMode::Advised => (PR_THP_DISABLE_EXCEPT_ADVISED, 3),
        ProcessMode::Off => (0, 1),
    };
    let enable: libc::c_ulong = 1;
    let zero: libc::c_ulong = 0;
    // Set the policy in the launcher so it survives exec and applies to children.
    // All five arguments are kernel integer values with no borrowed storage.
    let result = unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, enable, flag, zero, zero) };
    if result < 0 {
        return Err(format!("Cannot set the requested application THP policy: {}", io::Error::last_os_error()));
    }
    let actual = unsafe { libc::prctl(libc::PR_GET_THP_DISABLE, zero, zero, zero, zero) };
    if actual < 0 {
        return Err(format!("Cannot read the application THP policy: {}", io::Error::last_os_error()));
    }
    if actual != expected {
        return Err("The kernel did not confirm the requested application THP policy".into());
    }
    Err(format!("Cannot start the application: {}", Command::new(program).args(args).exec()))
}

fn kernel_policy(path: &Path) -> Result<String, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("Cannot read THP policy at {}: {err}", path.display()))?;
    let mut selected = text.split_whitespace().filter_map(|word| {
        word.strip_prefix('[').and_then(|word| word.strip_suffix(']'))
    });
    let policy = selected.next().filter(|policy| matches!(*policy, "always" | "inherit" | "madvise" | "never"));
    match (policy, selected.next()) {
        (Some(policy), None) => Ok(policy.to_owned()),
        _ => Err(format!("Cannot identify the active THP policy at {}", path.display())),
    }
}

fn pmd_kib(root: &Path) -> Result<u64, String> {
    let pmd = fs::read_to_string(root.join("hpage_pmd_size"))
        .map_err(|err| format!("Cannot read the kernel PMD size: {err}"))?;
    let bytes: u64 = pmd.trim().parse().map_err(|_| "Invalid kernel PMD size")?;
    if !bytes.is_power_of_two() || bytes < 1024 {
        return Err("Invalid kernel PMD size".into());
    }
    Ok(bytes / 1024)
}

pub fn status() -> Result<Value, String> {
    let root = Path::new(ROOT);
    let pmd = pmd_kib(root)?;
    let mut sizes = Vec::new();
    for entry in fs::read_dir(root).map_err(|err| format!("Cannot list anonymous THP sizes: {err}"))? {
        let entry = entry.map_err(|err| format!("Cannot list anonymous THP sizes: {err}"))?;
        let name = entry.file_name();
        let size = name.to_str().and_then(|name| name.strip_prefix("hugepages-"))
            .and_then(|name| name.strip_suffix("kB")).and_then(|name| name.parse::<u64>().ok());
        if let Some(size) = size.filter(|&size| size.is_power_of_two() && size <= pmd) {
            let path = entry.path().join("enabled");
            match path.try_exists() {
                Ok(true) => sizes.push((size, kernel_policy(&path)?)),
                Ok(false) => continue,
                Err(err) => return Err(format!("Cannot locate THP policy at {}: {err}", path.display())),
            }
        }
    }
    sizes.sort_unstable_by_key(|(size, _)| *size);
    let sizes: Vec<_> = sizes.into_iter().map(|(size, policy)| json!({"size_kib": size, "policy": policy})).collect();
    Ok(json!({"global_policy": kernel_policy(&root.join("enabled"))?, "pmd_size_kib": pmd, "anonymous_sizes": sizes}))
}

fn selected_size(root: &Path, size: u64) -> Result<std::path::PathBuf, String> {
    if !size.is_power_of_two() || size >= pmd_kib(root)? {
        return Err("Select a kernel-supported anonymous THP size below the PMD size".into());
    }
    Ok(root.join(format!("hugepages-{size}kB/enabled")))
}

pub fn set_size(size: u64, policy: &str) -> Result<Value, String> {
    if !matches!(policy, "madvise" | "never") {
        return Err("Select madvise or never for the anonymous THP size".into());
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err("Changing a system THP size requires root".into());
    }
    let path = selected_size(Path::new(ROOT), size)?;
    let before = kernel_policy(&path)?;
    if !matches!(before.as_str(), "madvise" | "never") {
        return Err(format!("The selected THP size already has a system policy of {before}"));
    }
    if before != policy {
        fs::OpenOptions::new().write(true).open(&path)
            .and_then(|mut file| file.write_all(policy.as_bytes()))
            .map_err(|err| format!("Cannot write the selected THP size policy: {err}"))?;
        if kernel_policy(&path)? != policy {
            return Err("The kernel did not confirm the selected THP size policy".into());
        }
    }
    Ok(json!({"size_kib": size, "previous_policy": before, "policy": policy}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn launcher_requires_a_separator_and_preserves_application_arguments() {
        let payload = OsString::from_vec(vec![0xf5, b'a']);
        let args = ["advised", "--", "application", "--json"].map(OsString::from);
        let args: Vec<_> = args.into_iter().chain([payload]).collect();
        assert_eq!(invocation(&args), Some((ProcessMode::Advised, OsStr::new("application"), &args[3..])));
        for invalid in [["off", "application", "--"], ["advised", "--", ""], ["always", "--", "application"]] {
            assert_eq!(invocation(&invalid.map(OsString::from)), None);
        }
    }
}
