// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::{CString, OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const SLICE: &str = "uke-background.slice";
const LIMITS: [(&str, &str, &str); 4] = [
    ("rbps", "IOReadBandwidthMax", "64000000"),
    ("wbps", "IOWriteBandwidthMax", "32000000"),
    ("riops", "IOReadIOPSMax", "2048"),
    ("wiops", "IOWriteIOPSMax", "1024"),
];
const MAX_DEVICES: usize = 8;
pub const USAGE: &str = "Usage: ukectl io-budget run [--device /dev/DEVICE | --path FILE_OR_DIRECTORY] [--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS] -- COMMAND [ARGUMENTS...]\n       ukectl io-budget run --device-limits /dev/DEVICE READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS [--device-limits ...] -- COMMAND [ARGUMENTS...]\n       ukectl io-budget run --path-limits FILE_OR_DIRECTORY READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS [--path-limits ... | --device-limits ...] -- COMMAND [ARGUMENTS...]\n       ukectl io-budget copy [--limits READ_MB_S WRITE_MB_S READ_IOPS WRITE_IOPS] -- SOURCE NEW-FILE";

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Target<'a> {
    Device(&'a OsStr),
    FilesystemPath(&'a OsStr),
}

impl<'a> Target<'a> {
    fn resolve(self) -> Result<(String, u64), String> {
        match self {
            Self::Device(value) => physical_device(Path::new(value)),
            Self::FilesystemPath(value) => backing_device(Path::new(value)),
        }
    }
}

pub struct Invocation<'a> {
    device: Option<Target<'a>>,
    budget: Option<Budget>,
    device_limits: Vec<(Target<'a>, Budget)>,
    program: &'a OsStr,
    args: &'a [OsString],
}

impl<'a> Invocation<'a> {
    fn selected_devices(&self) -> impl Iterator<Item = (Target<'a>, Option<Budget>)> + '_ {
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
            [flag, path, rest @ ..] if (flag == "--device" || flag == "--path")
                && device.is_none() && device_limits.is_empty() => {
                device = Some(if flag == "--device" {
                    Target::Device(path)
                } else {
                    Target::FilesystemPath(path)
                });
                options = rest;
            }
            [flag, read, write, read_iops, write_iops, rest @ ..]
                if flag == "--limits" && budget.is_none() && device_limits.is_empty() => {
                budget = Some(Budget::parse([read, write, read_iops, write_iops])?);
                options = rest;
            }
            [flag, path, read, write, read_iops, write_iops, rest @ ..]
                if (flag == "--device-limits" || flag == "--path-limits") && device.is_none()
                    && budget.is_none() && device_limits.len() < MAX_DEVICES => {
                let target = if flag == "--device-limits" {
                    Target::Device(path)
                } else {
                    Target::FilesystemPath(path)
                };
                device_limits.push((target, Budget::parse([read, write, read_iops, write_iops])?));
                options = rest;
            }
            _ => return None,
        }
    }
}

type Disk = (String, u64);

pub fn run(invocation: Invocation<'_>) -> Result<u8, String> {
    let mut devices = Vec::new();
    for (target, budget) in invocation.selected_devices() {
        let (number, sequence) = target.resolve()?;
        if devices.iter().any(|((disk, _), _)| disk == &number) {
            return Err("Choose each physical block device only once".into());
        }
        devices.push(((number, sequence), budget));
    }
    let root_budget = invocation.budget.filter(|_| devices.is_empty());
    launch_scope(
        devices, root_budget, "exec-in-scope",
        std::iter::once(invocation.program).chain(invocation.args.iter().map(OsString::as_os_str)),
    )
}

fn launch_scope<'a>(
    devices: Vec<(Disk, Option<Budget>)>,
    root_budget: Option<Budget>,
    operation: &str,
    args: impl IntoIterator<Item = &'a OsStr>,
) -> Result<u8, String> {
    let launcher = env::current_exe().map_err(|error| format!("Cannot locate ukectl: {error}"))?;
    let mut scope = Command::new("/usr/bin/systemd-run");
    // Reading the effective UID is safe and does not change process state.
    if unsafe { libc::geteuid() } != 0 {
        scope.arg("--user");
    }
    scope.args(["--scope", "--quiet", "--collect", "--no-ask-password", "--expand-environment=no"])
        .arg(format!("--slice={SLICE}"));
    if root_budget.is_some() {
        add_limits(&mut scope, "/", root_budget);
    }
    for ((number, _), budget) in &devices {
        add_limits(&mut scope, &format!("/dev/block/{number}"), *budget);
    }
    scope.arg("--").arg(launcher).args(["io-budget", operation]);
    for ((number, sequence), budget) in devices {
        if let Some(budget) = budget {
            scope.arg("--device-limits").arg(format!("{number}/{sequence}")).args(budget.arguments());
        } else {
            scope.arg("--device").arg(format!("{number}/{sequence}"));
        }
    }
    if let Some(budget) = root_budget {
        scope.arg("--limits").args(budget.arguments());
    }
    let error = scope.arg("--").args(args).exec();
    Err(format!("Cannot start the background I/O scope: {error}"))
}

fn add_limits(scope: &mut Command, target: &str, budget: Option<Budget>) {
    for (index, (_, property, default)) in LIMITS.into_iter().enumerate() {
        let value = budget.map_or_else(|| default.to_owned(), |budget| budget.0[index].to_string());
        scope.arg(format!("--property={property}={target} {value}"));
    }
}

pub fn exec_in_scope(invocation: Invocation<'_>) -> Result<u8, String> {
    verify_scope(&invocation)?;
    let error = Command::new(invocation.program).args(invocation.args).exec();
    Err(format!("Cannot start the background command: {error}"))
}

fn verify_scope(invocation: &Invocation<'_>) -> Result<Vec<Disk>, String> {
    let membership = fs::read_to_string("/proc/self/cgroup")
        .map_err(|error| format!("Cannot read cgroup membership: {error}"))?;
    let scope = scope_path(&membership).ok_or("The command is outside the Uke background slice")?;
    let cgroups = Path::new("/sys/fs/cgroup");
    let slice = scope.parent().ok_or("The Uke background slice is unavailable")?;
    let limits = fs::read_to_string(cgroups.join(slice).join("io.max"))
        .map_err(|error| format!("Cannot verify the background I/O budget: {error}"))?;
    let mut parent_devices = devices_with_budget(&limits, None);
    let root_disk = parent_devices.next().ok_or("The kernel did not apply the Uke background I/O budget")?;
    let mut verified = Vec::new();
    let mut selected = invocation.selected_devices().peekable();
    if selected.peek().is_some() {
        let limits = fs::read_to_string(cgroups.join(scope).join("io.max"))
            .map_err(|error| format!("Cannot verify the selected device I/O budget: {error}"))?;
        for (target, budget) in selected {
            let Target::Device(device) = target else {
                return Err("The background I/O device identity is invalid".into());
            };
            let (number, sequence) = device.to_str().and_then(|device| device.split_once('/'))
                .ok_or("The background I/O device identity is invalid")?;
            let current_sequence = device_sequence(number)?;
            if sequence.parse::<u64>().ok() != Some(current_sequence) {
                return Err("The selected I/O device changed or its budget was not applied".into());
            }
            if !devices_with_budget(&limits, budget).any(|disk| disk == number) {
                return Err("The kernel did not apply the requested limits to all selected I/O devices".into());
            }
            verified.push((number.to_owned(), current_sequence));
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
    Ok(verified)
}

pub fn copy(words: &[OsString]) -> Option<Result<u8, String>> {
    let (args, budget) = match words {
        [flag, read, write, read_iops, write_iops, args @ ..] if flag == "--limits" =>
            (args, Some(Budget::parse([read, write, read_iops, write_iops])?)),
        _ => (words, None),
    };
    let [separator, source, destination] = args else { return None; };
    (separator == "--").then(|| {
        let (parent, _) = destination_parts(Path::new(destination))?;
        require_new_file(Path::new(destination))?;
        let devices = copy_disks(Path::new(source), parent)?.into_iter()
            .map(|disk| (disk, budget)).collect();
        launch_scope(devices, None, "copy-in-scope", [source.as_os_str(), destination.as_os_str()])
    })
}

pub fn copy_in_scope(invocation: Invocation<'_>) -> Result<u8, String> {
    let [destination] = invocation.args else { return Err("Choose one new destination file".into()); };
    let verified = verify_scope(&invocation)?;
    let (parent, name) = destination_parts(Path::new(destination))?;
    let source = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(invocation.program).map_err(|error| format!("Cannot open the source file: {error}"))?;
    let info = source.metadata().map_err(|error| format!("Cannot inspect the source file: {error}"))?;
    if !info.is_file() {
        return Err("Choose a regular source file".into());
    }
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_PATH | libc::O_DIRECTORY)
        .open(parent).map_err(|error| format!("Cannot open the destination directory: {error}"))?;
    let actual = copy_disks(&descriptor_path(&source), &descriptor_path(&directory))?;
    if actual.len() != verified.len() || !actual.iter().all(|disk| verified.contains(disk)) {
        return Err("The opened source or destination is outside the verified I/O budget".into());
    }

    copy_file(source, &directory, name, info.mode() & 0o777)?;
    Ok(0)
}

fn destination_parts(path: &Path) -> Result<(&Path, &OsStr), String> {
    let name = path.file_name().filter(|name|
        path.as_os_str().as_encoded_bytes().ends_with(name.as_encoded_bytes())
    ).ok_or("Choose a new filename in an existing directory")?;
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok((parent, name))
}

fn require_new_file(path: &Path) -> Result<(), String> {
    match path.symlink_metadata() {
        Ok(_) => Err("The destination already exists".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot inspect the destination: {error}")),
    }
}

fn copy_disks(source: &Path, destination_parent: &Path) -> Result<Vec<Disk>, String> {
    let source = backing_device(source)?;
    let destination = backing_device(destination_parent)?;
    if source.0 != destination.0 {
        Ok(vec![source, destination])
    } else if source == destination {
        Ok(vec![source])
    } else {
        Err("The I/O device changed while preparing the copy".into())
    }
}

fn descriptor_path(file: &File) -> PathBuf {
    Path::new("/proc/self/fd").join(file.as_raw_fd().to_string())
}

fn copy_file(mut source: File, directory: &File, name: &OsStr, mode: u32) -> Result<(), String> {
    require_new_file(&descriptor_path(directory).join(name))?;
    let name = CString::new(name.as_encoded_bytes()).map_err(|_| "Invalid destination filename")?;
    // The unnamed inode is dropped on any error or interruption before publication.
    let temporary = unsafe {
        libc::openat(directory.as_raw_fd(), c".".as_ptr(),
            libc::O_TMPFILE | libc::O_WRONLY | libc::O_CLOEXEC, mode as libc::mode_t)
    };
    if temporary < 0 {
        return Err(format!("Cannot create an unnamed copy on the destination filesystem: {}", io::Error::last_os_error()));
    }
    // openat returned a unique owned descriptor.
    let mut temporary = unsafe { File::from_raw_fd(temporary) };
    let mut buffer = vec![0; 256 * 1024];
    let transfer = (|| -> io::Result<()> {
        loop {
            let count = match source.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if count == 0 {
                return temporary.sync_all();
            }
            temporary.write_all(&buffer[..count])?;
        }
    })();
    transfer.map_err(|error| format!("Cannot copy the file: {error}"))?;

    let inode = CString::new(descriptor_path(&temporary).into_os_string().into_encoded_bytes())
        .expect("the temporary descriptor path contains only decimal ASCII");
    // linkat follows the proc fd and creates the final name atomically without replacing an entry.
    if unsafe {
        libc::linkat(libc::AT_FDCWD, inode.as_ptr(), directory.as_raw_fd(),
            name.as_ptr(), libc::AT_SYMLINK_FOLLOW)
    } != 0 {
        return Err(format!("Cannot publish the copied file: {}", io::Error::last_os_error()));
    }
    Ok(())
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

fn physical_sysfs_device(number: &str) -> Result<std::path::PathBuf, String> {
    let (major, minor) = device_number(number).ok_or("The background I/O device identity is invalid")?;
    let path = Path::new("/sys/dev/block").join(format!("{major}:{minor}")).canonicalize()
        .map_err(|error| format!("Cannot read the selected I/O device topology: {error}"))?;
    if !path.starts_with("/sys/devices") || path.starts_with("/sys/devices/virtual") {
        return Err("The selected I/O target has no directly addressable physical disk".into());
    }
    Ok(path)
}

fn backing_device(path: &Path) -> Result<(String, u64), String> {
    let info = fs::metadata(path).map_err(|error| format!("Cannot inspect the selected I/O path: {error}"))?;
    if !info.is_file() && !info.is_dir() {
        return Err("Choose an existing regular file or directory for the I/O budget".into());
    }
    let number = format!("{}:{}", libc::major(info.dev()), libc::minor(info.dev()));
    let topology = physical_sysfs_device(&number)
        .map_err(|error| format!("Cannot identify a physical disk for the selected I/O path: {error}"))?;
    let number = if topology.join("partition").exists() {
        let disk = topology.parent().ok_or("Cannot identify the partition's backing disk")?;
        let identity = fs::read_to_string(disk.join("dev"))
            .map_err(|error| format!("Cannot read the partition's backing disk: {error}"))?;
        identity.trim().to_owned()
    } else {
        number
    };
    let sequence = device_sequence(&number)?;
    Ok((number, sequence))
}

fn device_sequence(number: &str) -> Result<u64, String> {
    let path = physical_sysfs_device(number)?;
    if path.join("partition").exists() {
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
    fn publishes_a_complete_copy_and_preserves_existing_entries() {
        let directory = std::env::temp_dir().join(format!("ukectl-copy-test-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        struct RemoveTestDirectory(PathBuf);
        impl Drop for RemoveTestDirectory {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = RemoveTestDirectory(directory.clone());
        let payload = vec![0xa7; 256 * 1024 + 19];
        let source = directory.join("source");
        fs::write(&source, &payload).unwrap();
        let output = Path::new("target");
        let handle = File::open(&directory).unwrap();
        copy_file(File::open(&source).unwrap(), &handle, output.as_os_str(), 0o600).unwrap();
        assert_eq!(fs::read(directory.join(output)).unwrap(), payload);
        assert_eq!(fs::metadata(directory.join(output)).unwrap().mode() & 0o777, 0o600);

        fs::write(&source, b"new data").unwrap();
        assert!(copy_file(File::open(&source).unwrap(), &handle, output.as_os_str(), 0o600).is_err());
        assert_eq!(fs::read(directory.join(output)).unwrap(), payload);
        std::os::unix::fs::symlink("missing", directory.join("alias")).unwrap();
        assert!(copy_file(File::open(&source).unwrap(), &handle, OsStr::new("alias"), 0o600).is_err());
        assert!(!directory.join("missing").exists());
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
    }

    #[test]
    fn requires_an_explicit_destination_filename() {
        assert_eq!(destination_parts(Path::new("file")).unwrap(), (Path::new("."), OsStr::new("file")));
        assert_eq!(destination_parts(Path::new("a/file")).unwrap(), (Path::new("a"), OsStr::new("file")));
        for invalid in ["", ".", "..", "/", "a/", "a/.", "a/.."] {
            assert!(destination_parts(Path::new(invalid)).is_err(), "{invalid:?}");
        }
    }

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
        assert_eq!(call.device, Some(Target::Device(OsStr::new("/dev/disk/by-id/drive"))));
        assert_eq!(call.program, "cp");
        assert_eq!(call.args, &explicit[4..]);
        assert!(invocation(&words(&["--device", "/dev/sdb", "--"])).is_none());
        assert!(invocation(&words(&["--device", "/dev/sdb", "cp"])).is_none());
        assert!(invocation(&words(&["--device", "/dev/sdb", "--device", "/dev/sdc", "--", "cp"])).is_none());
        let custom = words(&["--limits", "8", "4", "160", "80", "--device", "/dev/vda", "--", "dd"]);
        let call = invocation(&custom).unwrap();
        assert_eq!(call.device, Some(Target::Device(OsStr::new("/dev/vda"))));
        assert_eq!(call.budget, Some(Budget([8_000_000, 4_000_000, 160, 80])));
        let actual = "8:0 rbps=8000000 wbps=4000000 riops=160 wiops=80\n";
        assert_eq!(devices_with_budget(actual, call.budget).collect::<Vec<_>>(), vec!["8:0"]);
        assert!(devices_with_budget(&actual.replace("wiops=80", "wiops=81"), call.budget).next().is_none());
        assert!(invocation(&words(&["--limits", "0", "4", "160", "80", "--", "dd"])).is_none());
        assert!(invocation(&words(&["--limits", "8", "4", "4294967295", "80", "--", "dd"])).is_none());
        assert!(invocation(&words(&["--limits", "18446744073709551615", "4", "160", "80", "--", "dd"])).is_none());
    }

    #[test]
    fn accepts_existing_path_targets_as_opaque_arguments() {
        let words = |args: &[&str]| args.iter().copied().map(OsString::from).collect::<Vec<_>>();
        let args = words(&["--path", "cache folder/file", "--limits", "2", "1", "512", "256", "--", "head"]);
        let invocation = invocation(&args).unwrap();
        assert_eq!(invocation.device, Some(Target::FilesystemPath(OsStr::new("cache folder/file"))));
        assert_eq!(invocation.budget, Some(Budget([2_000_000, 1_000_000, 512, 256])));
        assert!(backing_device(Path::new("/dev/null")).is_err());
    }

    #[test]
    fn separate_device_budgets_do_not_mix_with_the_single_device_options() {
        let words = |args: &[&str]| args.iter().copied().map(OsString::from).collect::<Vec<_>>();
        let command = words(&["--device-limits", "/dev/vda", "2", "1", "512", "256",
            "--path-limits", "/mnt/external", "3", "2", "768", "512", "--", "cp", "--device-limits"]);
        let call = invocation(&command).unwrap();
        assert_eq!(call.selected_devices().collect::<Vec<_>>(), vec![
            (Target::Device(OsStr::new("/dev/vda")), Some(Budget([2_000_000, 1_000_000, 512, 256]))),
            (Target::FilesystemPath(OsStr::new("/mnt/external")), Some(Budget([3_000_000, 2_000_000, 768, 512]))),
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
