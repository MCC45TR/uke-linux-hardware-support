// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

const SLICE: &str = "uke-background.slice";
const LIMITS: [(&str, &str, &str); 4] = [
    ("rbps", "IOReadBandwidthMax", "64000000"),
    ("wbps", "IOWriteBandwidthMax", "32000000"),
    ("riops", "IOReadIOPSMax", "2048"),
    ("wiops", "IOWriteIOPSMax", "1024"),
];
const MAX_DEVICES: usize = 8;
pub const USAGE: &str = "Usage: ukectl io-budget run [--device /dev/DEVICE] [--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS] -- COMMAND [ARGUMENTS...]\n       ukectl io-budget run --device-limits /dev/DEVICE READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS [--device-limits ...] -- COMMAND [ARGUMENTS...]";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Budget([u64; 4]);

impl Budget {
    fn parse(words: [&OsString; 4]) -> Option<Self> {
        let [Some(read), Some(write), Some(read_iops), Some(write_iops)] = words.map(|word|
            word.to_str().and_then(|value| value.parse::<u64>().ok()).filter(|&value| value > 0)
        ) else { return None };
        // The block layer reserves UINT_MAX for an unlimited IOPS setting.
        if read_iops >= u64::from(u32::MAX) || write_iops >= u64::from(u32::MAX) {
            return None;
        }
        Some(Self([read.checked_mul(1_000_000)?, write.checked_mul(1_000_000)?, read_iops, write_iops]))
    }

    fn arguments(self) -> [String; 4] {
        let Self([read, write, read_iops, write_iops]) = self;
        [(read / 1_000_000).to_string(), (write / 1_000_000).to_string(), read_iops.to_string(), write_iops.to_string()]
    }
}

pub struct Invocation<'a> {
    device: Option<&'a OsStr>,
    budget: Option<Budget>,
    device_limits: Vec<(&'a OsStr, Budget)>,
    program: &'a OsStr,
    args: &'a [OsString],
}

impl<'a> Invocation<'a> {
    fn selected_devices(&self) -> impl Iterator<Item = (&'a OsStr, Option<Budget>)> + '_ {
        self.device.into_iter().map(|path| (path, self.budget))
            .chain(self.device_limits.iter().map(|&(path, budget)| (path, Some(budget))))
    }
}

pub fn invocation(words: &[OsString]) -> Option<Invocation<'_>> {
    let mut options = words;
    let mut device = None;
    let mut budget = None;
    let mut device_limits = Vec::new();
    loop {
        match options {
            [separator, program, args @ ..] if separator == "--" => {
                return Some(Invocation { device, budget, device_limits, program, args });
            }
            [flag, path, rest @ ..] if flag == "--device" && device.is_none() && device_limits.is_empty() => {
                device = Some(path.as_os_str());
                options = rest;
            }
            [flag, read, write, read_iops, write_iops, rest @ ..]
                if flag == "--limits" && budget.is_none() && device_limits.is_empty() => {
                budget = Some(Budget::parse([read, write, read_iops, write_iops])?);
                options = rest;
            }
            [flag, path, read, write, read_iops, write_iops, rest @ ..]
                if flag == "--device-limits" && device.is_none() && budget.is_none() && device_limits.len() < MAX_DEVICES => {
                device_limits.push((path.as_os_str(), Budget::parse([read, write, read_iops, write_iops])?));
                options = rest;
            }
            _ => return None,
        }
    }
}

pub fn run(invocation: Invocation<'_>) -> Result<u8, String> {
    let mut devices = Vec::new();
    for (path, budget) in invocation.selected_devices() {
        let (number, sequence) = physical_device(Path::new(path))?;
        if devices.iter().any(|(disk, _, _)| disk == &number) {
            return Err("Choose each physical block device only once".into());
        }
        devices.push((number, sequence, budget));
    }
    let launcher = env::current_exe().map_err(|error| format!("Cannot locate ukectl: {error}"))?;
    let mut scope = Command::new("/usr/bin/systemd-run");
    // Reading the effective UID is safe and does not change process state.
    if unsafe { libc::geteuid() } != 0 {
        scope.arg("--user");
    }
    scope.args(["--scope", "--quiet", "--collect", "--no-ask-password", "--expand-environment=no"])
        .arg(format!("--slice={SLICE}"));
    let root_budget = invocation.budget.filter(|_| devices.is_empty());
    if root_budget.is_some() {
        add_limits(&mut scope, "/", root_budget);
    }
    for (number, _, budget) in &devices {
        add_limits(&mut scope, &format!("/dev/block/{number}"), *budget);
    }
    scope.arg("--").arg(launcher).args(["io-budget", "exec-in-scope"]);
    for (number, sequence, budget) in devices {
        if let Some(budget) = budget {
            scope.arg("--device-limits").arg(format!("{number}/{sequence}")).args(budget.arguments());
        } else {
            scope.arg("--device").arg(format!("{number}/{sequence}"));
        }
    }
    if let Some(budget) = root_budget {
        scope.arg("--limits").args(budget.arguments());
    }
    let error = scope.arg("--").arg(invocation.program).args(invocation.args).exec();
    Err(format!("Cannot start the background I/O scope: {error}"))
}

fn add_limits(scope: &mut Command, target: &str, budget: Option<Budget>) {
    for (index, (_, property, default)) in LIMITS.into_iter().enumerate() {
        let value = budget.map_or_else(|| default.to_owned(), |budget| budget.0[index].to_string());
        scope.arg(format!("--property={property}={target} {value}"));
    }
}

pub fn exec_in_scope(invocation: Invocation<'_>) -> Result<u8, String> {
    let membership = fs::read_to_string("/proc/self/cgroup")
        .map_err(|error| format!("Cannot read cgroup membership: {error}"))?;
    let scope = scope_path(&membership).ok_or("The command is outside the Uke background slice")?;
    let cgroups = Path::new("/sys/fs/cgroup");
    let slice = scope.parent().ok_or("The Uke background slice is unavailable")?;
    let limits = fs::read_to_string(cgroups.join(slice).join("io.max"))
        .map_err(|error| format!("Cannot verify the background I/O budget: {error}"))?;
    let mut parent_devices = devices_with_budget(&limits, None);
    let root_disk = parent_devices.next().ok_or("The kernel did not apply the Uke background I/O budget")?;
    let mut selected = invocation.selected_devices().peekable();
    if selected.peek().is_some() {
        let limits = fs::read_to_string(cgroups.join(scope).join("io.max"))
            .map_err(|error| format!("Cannot verify the selected device I/O budget: {error}"))?;
        for (device, budget) in selected {
            let (number, sequence) = device.to_str().and_then(|device| device.split_once('/'))
                .ok_or("The background I/O device identity is invalid")?;
            if sequence.parse::<u64>().ok() != Some(device_sequence(number)?) {
                return Err("The selected I/O device changed or its budget was not applied".into());
            }
            if !devices_with_budget(&limits, budget).any(|disk| disk == number) {
                return Err("The kernel did not apply the requested limits to all selected I/O devices".into());
            }
        }
    } else if invocation.budget.is_some() {
        if parent_devices.next().is_some() {
            return Err("Cannot identify the root disk within the background I/O slice".into());
        }
        let limits = fs::read_to_string(cgroups.join(scope).join("io.max"))
            .map_err(|error| format!("Cannot verify the root device I/O budget: {error}"))?;
        if !devices_with_budget(&limits, invocation.budget).any(|disk| disk == root_disk) {
            return Err("The kernel did not apply the requested limits to the root I/O device".into());
        }
    }
    let error = Command::new(invocation.program).args(invocation.args).exec();
    Err(format!("Cannot start the background command: {error}"))
}

fn physical_device(path: &Path) -> Result<(String, u64), String> {
    if !path.starts_with("/dev") {
        return Err("Choose a whole physical block device under /dev".into());
    }
    let path = path.canonicalize().map_err(|error| format!("Cannot resolve the selected I/O device: {error}"))?;
    let info = fs::metadata(&path).map_err(|error| format!("Cannot inspect the selected I/O device: {error}"))?;
    if !path.starts_with("/dev") || !info.file_type().is_block_device() {
        return Err("Choose a whole physical block device under /dev".into());
    }
    let number = format!("{}:{}", libc::major(info.rdev()), libc::minor(info.rdev()));
    let sequence = device_sequence(&number)?;
    Ok((number, sequence))
}

fn device_number(value: &str) -> Option<(u32, u32)> {
    let (major, minor) = value.split_once(':')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

fn device_sequence(number: &str) -> Result<u64, String> {
    let (major, minor) = device_number(number).ok_or("The background I/O device identity is invalid")?;
    let path = Path::new("/sys/dev/block").join(format!("{major}:{minor}")).canonicalize()
        .map_err(|error| format!("Cannot read the selected I/O device topology: {error}"))?;
    if !path.starts_with("/sys/devices") || path.starts_with("/sys/devices/virtual") || path.join("partition").exists() {
        return Err("Choose a whole physical block device under /dev".into());
    }
    fs::read_to_string(path.join("diskseq")).ok().and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|&sequence| sequence > 0).ok_or_else(|| "Cannot verify the selected I/O device sequence".into())
}

fn scope_path(membership: &str) -> Option<&Path> {
    let group = membership.lines().find_map(|line| line.strip_prefix("0::/"))?;
    if group.split('/').any(|segment| matches!(segment, "" | "." | "..")) {
        return None;
    }
    let path = Path::new(group);
    let slice = path.parent()?;
    (path.file_name()?.to_str()?.ends_with(".scope")
        && slice.file_name()?.to_str()? == SLICE
        && slice.parent()?.file_name()?.to_str()? == "uke.slice")
        .then_some(path)
}

fn devices_with_budget(input: &str, budget: Option<Budget>) -> impl Iterator<Item = &str> {
    input.lines().filter_map(move |line| {
        let mut fields = line.split_ascii_whitespace();
        let device = fields.next()?;
        device_number(device)?;
        LIMITS.iter().enumerate().all(|(index, &(key, _, default))| {
            fields.clone().filter_map(|setting| setting.split_once('=')).any(|(name, value)| {
                name == key && budget.map_or(value == default, |budget| value.parse::<u64>().ok() == Some(budget.0[index]))
            })
        }).then_some(device)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_system_and_user_scope_membership() {
        let system = "0::/uke.slice/uke-background.slice/run-p123.scope\n";
        let user = "0::/user.slice/user-1000.slice/user@1000.service/uke.slice/uke-background.slice/run-p123.scope\n";
        assert_eq!(scope_path(system), Some(Path::new("uke.slice/uke-background.slice/run-p123.scope")));
        assert!(scope_path(user).unwrap().ends_with("uke.slice/uke-background.slice/run-p123.scope"));
        for unrelated in [
            "0::/user.slice/session.scope",
            "0::/uke.slice/uke-background.slice",
            "0::/uke.slice/uke-background.slice/../run-p123.scope",
            "0::/uke-background.slice/run-p123.scope",
            "3:blkio:/uke.slice/uke-background.slice/run-p123.scope",
        ] {
            assert_eq!(scope_path(unrelated), None, "{unrelated}");
        }
    }

    #[test]
    fn requires_all_four_limits_on_one_device() {
        let has_budget = |input: &str, expected: Option<&str>| devices_with_budget(input, None)
            .any(|device| expected.is_none_or(|expected| device == expected));
        let good = "8:0 wbps=32000000 rbps=64000000 wiops=1024 riops=2048\n";
        assert!(has_budget(good, None));
        assert!(has_budget(good, Some("8:0")));
        assert!(!has_budget(good, Some("8:16")));
        assert!(!has_budget(&good.replace("wbps=32000000", "wbps=max"), None));
        assert!(!has_budget(&good.replace("8:0", "unknown"), None));
        assert!(!has_budget("8:0 rbps=64000000 wbps=32000000\n8:1 riops=2048 wiops=1024\n", None));
        assert!(!has_budget("", None));
    }

    #[test]
    fn preserves_opaque_background_command_arguments() {
        let words = |args: &[&str]| args.iter().copied().map(OsString::from).collect::<Vec<_>>();
        let plain = words(&["--", "cp", "a b", "--device", "$literal"]);
        let call = invocation(&plain).unwrap();
        assert_eq!(call.device, None);
        assert_eq!(call.program, "cp");
        assert_eq!(call.args, &plain[2..]);
        let explicit = words(&["--device", "/dev/disk/by-id/drive", "--", "cp", "a b", "--json"]);
        let call = invocation(&explicit).unwrap();
        assert_eq!(call.device, Some(OsStr::new("/dev/disk/by-id/drive")));
        assert_eq!(call.program, "cp");
        assert_eq!(call.args, &explicit[4..]);
        assert!(invocation(&words(&["--device", "/dev/sdb", "--"])).is_none());
        assert!(invocation(&words(&["--device", "/dev/sdb", "cp"])).is_none());
        assert!(invocation(&words(&["--device", "/dev/sdb", "--device", "/dev/sdc", "--", "cp"])).is_none());
        let custom = words(&["--limits", "8", "4", "160", "80", "--device", "/dev/vda", "--", "dd"]);
        let call = invocation(&custom).unwrap();
        assert_eq!(call.device, Some(OsStr::new("/dev/vda")));
        assert_eq!(call.budget, Some(Budget([8_000_000, 4_000_000, 160, 80])));
        let actual = "8:0 rbps=8000000 wbps=4000000 riops=160 wiops=80\n";
        assert_eq!(devices_with_budget(actual, call.budget).collect::<Vec<_>>(), vec!["8:0"]);
        assert!(devices_with_budget(&actual.replace("wiops=80", "wiops=81"), call.budget).next().is_none());
        assert!(invocation(&words(&["--limits", "0", "4", "160", "80", "--", "dd"])).is_none());
        assert!(invocation(&words(&["--limits", "8", "4", "4294967295", "80", "--", "dd"])).is_none());
        assert!(invocation(&words(&["--limits", "18446744073709551615", "4", "160", "80", "--", "dd"])).is_none());
    }

    #[test]
    fn separate_device_budgets_do_not_mix_with_the_single_device_options() {
        let words = |args: &[&str]| args.iter().copied().map(OsString::from).collect::<Vec<_>>();
        let command = words(&["--device-limits", "/dev/vda", "2", "1", "512", "256",
            "--device-limits", "/dev/vdb", "3", "2", "768", "512", "--", "cp", "--device-limits"]);
        let call = invocation(&command).unwrap();
        assert_eq!(call.selected_devices().collect::<Vec<_>>(), vec![
            (OsStr::new("/dev/vda"), Some(Budget([2_000_000, 1_000_000, 512, 256]))),
            (OsStr::new("/dev/vdb"), Some(Budget([3_000_000, 2_000_000, 768, 512]))),
        ]);
        assert_eq!(call.args, &[OsString::from("--device-limits")]);
        let mut mixed = words(&["--device", "/dev/vdc"]);
        mixed.extend_from_slice(&command);
        assert!(invocation(&mixed).is_none());
        let mut too_many: Vec<_> = (0..=MAX_DEVICES).flat_map(|_| command[..6].iter().cloned()).collect();
        too_many.extend_from_slice(&command[12..]);
        assert!(invocation(&too_many).is_none());
    }
}
