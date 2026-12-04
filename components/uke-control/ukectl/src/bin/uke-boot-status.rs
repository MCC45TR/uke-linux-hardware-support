// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, FileType, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const COMPATIBLE: &str = "sys/firmware/devicetree/base/compatible";
const USB_PROFILE: &str = "sys/firmware/devicetree/base/chosen/senemos,usb-profile";
const INPUT_LIMIT: u64 = 65_536;
const USAGE: &str = "Usage: uke-boot-status [--root EXTRACTED_ROOT] [--identity | --cdc] [--require-tty] [--wait SECONDS]\n\
    Read-only Uke EFI/kernel/root command-line inspection.\n\
    Exit 0: all prerequisites observed; 2: prerequisites missing; 1: input error.";

enum Inspection {
    Environment,
    Identity,
    Cdc { require_tty: bool, wait: Duration },
}

fn arguments(args: impl IntoIterator<Item = OsString>) -> Option<(PathBuf, Inspection)> {
    let mut root = PathBuf::from("/");
    let (mut cdc, mut identity, mut require_tty, mut wait) = (false, false, false, 0);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str()? {
            "--root" => root = args.next()?.into(),
            "--identity" => identity = true,
            "--cdc" => cdc = true,
            "--require-tty" => require_tty = true,
            "--wait" => {
                let value = args.next()?;
                let value = value.to_str()?;
                if value.len() > 2 || !value.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
                wait = value.parse().ok()?;
                if wait > 30 { return None; }
            }
            _ => return None,
        }
    }
    let mode = match (cdc, identity) {
        (true, false) => Inspection::Cdc { require_tty, wait: Duration::from_secs(wait) },
        (false, _) if require_tty || wait != 0 => return None,
        (false, true) => Inspection::Identity,
        (false, false) => Inspection::Environment,
        (true, true) => return None,
    };
    Some((root, mode))
}

fn read(root: &Path, suffix: &str) -> io::Result<Vec<u8>> {
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(root.join(suffix)) else {
        return Ok(Vec::new());
    };
    let mut bytes = Vec::new();
    file.take(INPUT_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > INPUT_LIMIT {
        return Err(io::Error::other("Inspection input exceeds its size limit"));
    }
    Ok(bytes)
}

fn path_type(path: &Path) -> io::Result<Option<FileType>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_directory(path: &Path) -> io::Result<bool> {
    Ok(path_type(path)?.is_some_and(|kind| kind.is_dir()))
}

fn compatible(bytes: &[u8], name: &[u8]) -> bool {
    bytes.split_inclusive(|byte| *byte == 0).any(|entry| entry.strip_suffix(b"\0") == Some(name))
}

fn positive_legacy_number(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('0') && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn version_number(value: &str) -> Option<u32> {
    if (value.len() > 1 && value.starts_with('0')) || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn version_revision(release: &str) -> Option<[u32; 3]> {
    let (version, revision) = release.split_once('-')?;
    if version_number(revision)? == 0 { return None; }
    let mut parts = version.split('.');
    let result = [version_number(parts.next()?)?, version_number(parts.next()?)?, version_number(parts.next()?)?];
    parts.next().is_none().then_some(result)
}

fn selected_kernel(release: &str) -> bool {
    if release.len() >= 128 { return false; }
    if let Some(unstable) = release.strip_suffix("-unstable") {
        return version_revision(unstable).is_some_and(|parts| parts >= [7, 3, 1]);
    }
    if version_revision(release).is_some_and(|parts| parts >= [7, 3, 5]) || matches!(release,
        "7.4.5-senemos" | "7.4.6-senemos" | "7.4.7-senemos" | "7.4.8-senemos" |
        "7.4.9-senemos" | "7.4.10-senemos" | "7.4.11-senemos" | "7.2.9-senemos-uke" | "7.2.10-senemos-uke")
    {
        return true;
    }
    if let Some((patch, revision)) = release.strip_prefix("7.2.").and_then(|rest| rest.split_once('-')) {
        if positive_legacy_number(patch) && positive_legacy_number(revision) { return true; }
    }
    ["7.2.9-senemos.", "7.2.10-senemos."].into_iter().any(|prefix| {
        release.strip_prefix(prefix).is_some_and(|version| {
            version.split('.').all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
    })
}

fn root_argument(cmdline: &[u8]) -> bool {
    cmdline.split(|byte| b" \t\r\n".contains(byte)).rev()
        .find(|argument| argument.starts_with(b"root=")).is_some_and(|argument| matches!(argument,
            b"root=LABEL=UKE_LINUX" | b"root=PARTLABEL=linux" | b"root=PARTLABEL=uke_linux" | b"root=PARTLABEL=userdata"))
}

fn controllers(path: &Path) -> io::Result<usize> {
    if !is_directory(path)? { return Ok(0); }
    let mut count = 0;
    for entry in fs::read_dir(path)? {
        count += usize::from(is_directory(&entry?.path())?);
        if count > 16 { return Err(io::Error::other("UDC limit exceeded")); }
    }
    Ok(count)
}

fn cdc_prerequisites(root: &Path, uke: bool, kernel: bool, require_tty: bool, wait: Duration)
    -> io::Result<(Value, bool)>
{
    let typec = compatible(&read(root, USB_PROFILE)?, b"typec-v1");
    let opted_in = read(root, "etc/senemos/usb-sharing")? == b"auto-debug\n";
    let deadline = Instant::now() + wait;
    let (single, tty) = loop {
        let single = controllers(&root.join("sys/class/udc"))? == 1;
        let tty = path_type(&root.join("dev/ttyGS0"))?.is_some_and(|kind| kind.is_char_device());
        if !uke || !kernel || (single && (!require_tty || tty)) || Instant::now() >= deadline {
            break (single, tty);
        }
        std::thread::sleep(Duration::from_millis(200).min(deadline.saturating_duration_since(Instant::now())));
    };
    Ok((json!({
        "schema_version": 1, "scope": "read-only-cdc-prerequisites", "uke_compatible": uke,
        "selected_kernel_release": kernel, "single_udc_present": single, "tty_gs0_present": tty,
        "full_typec_profile": typec, "manual_cdc_opt_in": opted_in,
        "usb_enumeration_tested": false, "hardware_acceptance_granted": false,
    }), uke && kernel && single && (!require_tty || tty)))
}

fn inspect(root: &Path, mode: Inspection) -> io::Result<(Value, bool)> {
    if !is_directory(root)? { return Err(io::Error::other("Inspection root is missing")); }
    let compatible_bytes = read(root, COMPATIBLE)?;
    let release = read(root, "proc/sys/kernel/osrelease")?;
    let release = release.strip_suffix(b"\n").unwrap_or(&release);
    let cmdline = read(root, "proc/cmdline")?;
    let efi = is_directory(&root.join("sys/firmware/efi"))?;
    let uke = compatible(&compatible_bytes, b"xiaomi,uke") && compatible(&compatible_bytes, b"qcom,sm7675");
    let kernel = std::str::from_utf8(release).is_ok_and(selected_kernel);
    match mode {
        Inspection::Identity => Ok((json!({
            "schema_version": 1, "scope": "read-only-kernel-device-identity", "uke_compatible": uke,
            "selected_kernel_release": kernel, "hardware_acceptance_granted": false,
        }), uke && kernel)),
        Inspection::Cdc { require_tty, wait } => cdc_prerequisites(root, uke, kernel, require_tty, wait),
        Inspection::Environment => {
            let root_selected = root_argument(&cmdline);
            Ok((json!({
                "schema_version": 1, "scope": "read-only-current-environment", "efi_present": efi,
                "uke_compatible": uke, "selected_kernel_release": kernel, "uke_root_command_line": root_selected,
                "storage_verified": false, "hardware_acceptance_granted": false,
            }), efi && uke && kernel && root_selected))
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [help] if help == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if let Some((root, mode)) = arguments(args) {
        if let Ok((value, observed)) = inspect(&root, mode) {
            if writeln!(io::stdout().lock(), "{value}").is_ok() {
                return ExitCode::from(if observed { 0 } else { 2 });
            }
        }
    }
    eprintln!("Uke boot inspection failed; check the input root and --help");
    ExitCode::FAILURE
}
