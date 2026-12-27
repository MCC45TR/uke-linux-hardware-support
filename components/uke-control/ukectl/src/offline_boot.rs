// SPDX-License-Identifier: MIT

use std::fs::{File, OpenOptions};
use std::io::Read;
#[cfg(feature = "backend")]
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Normal,
    Charger,
    Invalid,
}

mod pon;

const DEVICE_TREE: &str = "sys/firmware/devicetree/base";
pub const INITRD_CONTINUE: &str = "run/uke-early-charge-continue";
const CONTINUE_CONTENTS: &[u8] = b"format=1\naction=normal-boot\n";

pub fn trusted_continue(root: &Path, owner: u32) -> bool {
    let file = OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join(INITRD_CONTINUE));
    let Ok(file) = file else { return false; };
    if !file.metadata().is_ok_and(|stat| {
        stat.is_file() && stat.uid() == owner && stat.mode() & 0o777 == 0o600
            && stat.len() == CONTINUE_CONTENTS.len() as u64
    }) {
        return false;
    }
    let mut contents = Vec::new();
    file.take(CONTINUE_CONTENTS.len() as u64).read_to_end(&mut contents).is_ok()
        && contents == CONTINUE_CONTENTS
}

#[cfg(feature = "backend")]
pub(crate) fn mark_initrd_continue(root: &Path) -> io::Result<()> {
    let path = root.join(INITRD_CONTINUE);
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(&path)?;
    if let Err(error) = file.write_all(CONTINUE_CONTENTS) {
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

pub fn admit_initrd_charger(root: &Path, owner: u32) -> Result<bool, &'static str> {
    if !root.join("etc/initrd-release").is_file() || trusted_continue(root, owner) {
        return Ok(false);
    }

    for path in ["proc/cmdline", "sys/firmware/devicetree/base/chosen/bootargs"] {
        let boot = read_source(&root.join(path))?;
        for token in boot.split(|byte| byte.is_ascii_whitespace() || *byte == 0) {
            if token == b"--" {
                break;
            }
            let mut argument = token.splitn(2, |byte| *byte == b'=');
            if explicit_initrd_override(argument.next().unwrap_or_default(), argument.next().unwrap_or_default()) {
                return Ok(false);
            }
        }
    }
    let bootconfig = read_source(&root.join("proc/bootconfig"))?;
    for line in bootconfig.split(|byte| *byte == b'\n') {
        let mut argument = line.splitn(2, |byte| *byte == b'=');
        let name = trim_ascii_space(argument.next().unwrap_or_default());
        let value = trim_ascii_space(argument.next().unwrap_or_default());
        let value = value.strip_prefix(b"\"").and_then(|value| value.strip_suffix(b"\"")).unwrap_or(value);
        if explicit_initrd_override(name, value) {
            return Ok(false);
        }
    }

    // The selector and the service both require a real mount table and an
    // untouched root. Mountinfo uses a plain path for the fixed /sysroot name.
    let mounts = read_source(&root.join("proc/self/mountinfo"))?;
    if mounts.is_empty() {
        return Err("initrd_mount_table_unavailable");
    }
    if mounts.split(|byte| *byte == b'\n').any(|line| {
        line.split(|byte| *byte == b' ').nth(4).is_some_and(|mount| {
            mount == b"/sysroot" || mount.starts_with(b"/sysroot/")
        })
    }) { return Ok(false); }
    Ok(detect_mode(root, true)? == Mode::Charger)
}

fn explicit_initrd_override(name: &[u8], value: &[u8]) -> bool {
    match name {
        b"rdinit" => value != b"/usr/lib/systemd/systemd",
        b"rd.break" | b"init" | b"rd.systemd.unit" | b"systemd.unit"
        | b"single" | b"rescue" | b"emergency" => true,
        _ => false,
    }
}

#[cfg(feature = "backend")]
pub(crate) fn initrd_language(root: &Path) -> &'static str {
    const LANGUAGES: &[&str] = &[
        "ar", "bn", "cs", "de", "el", "en", "es", "fa", "fi", "fr", "he", "hi", "id", "it",
        "ja", "ko", "nl", "pl", "pt", "pt_BR", "ru", "sv", "th", "tr", "uk", "vi", "zh_CN", "zh_TW",
    ];
    let mut selected: Option<&str> = None;
    for path in ["proc/cmdline", "sys/firmware/devicetree/base/chosen/bootargs"] {
        let Ok(boot) = read_source(&root.join(path)) else { return "en"; };
        for token in boot.split(|byte| byte.is_ascii_whitespace() || *byte == 0) {
            if token == b"--" { break; }
            let Some(value) = token.strip_prefix(b"uke.charger_locale=") else { continue; };
            let requested = value.split(|byte| *byte == b'.').next().unwrap_or_default();
            let normalized: &[u8] = match requested {
                b"zh" | b"zh_SG" => b"zh_CN",
                b"zh_HK" | b"zh_MO" => b"zh_TW",
                other => other,
            };
            let Some(language) = LANGUAGES.iter().copied().find(|lang| lang.as_bytes() == normalized)
                .or_else(|| {
                    let base = normalized.split(|byte| *byte == b'_').next()?;
                    LANGUAGES.iter().copied().find(|lang| lang.as_bytes() == base)
                }) else { return "en"; };
            if selected.is_some_and(|previous| previous != language) {
                return "en";
            }
            selected = Some(language);
        }
    }
    selected.unwrap_or("en")
}

fn read_source(path: &Path) -> Result<Vec<u8>, &'static str> {
    const LIMIT: u64 = 65536;
    let Ok(file) = File::open(path) else { return Ok(Vec::new()) };
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|_| "input_unavailable")?;
    if bytes.len() > LIMIT as usize {
        return Err("input_size_limit");
    }
    Ok(bytes)
}

pub(crate) fn trim_ascii_space(mut bytes: &[u8]) -> &[u8] {
    let space = |byte: &u8| byte.is_ascii_whitespace() || *byte == b'\x0b';
    while bytes.first().is_some_and(space) {
        bytes = &bytes[1..];
    }
    while bytes.last().is_some_and(space) {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

#[derive(Default)]
struct BootSignal<'a> {
    value: Option<&'a [u8]>,
    invalid: bool,
}

impl<'a> BootSignal<'a> {
    fn add(&mut self, value: &'a [u8]) {
        if value.is_empty() || value.len() > 32
            || !value.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-'))
            || self.value.is_some_and(|previous| previous != value)
        {
            self.invalid = true;
        }
        self.value = Some(value);
    }

    fn command_line(&mut self, mut bytes: &'a [u8]) {
        if bytes.len() > 16384 {
            self.invalid = true;
            return;
        }
        loop {
            bytes = trim_ascii_space(bytes);
            if bytes.is_empty() {
                return;
            }
            let end = bytes.iter().position(|byte| b" \t\r\n\0".contains(byte));
            let token = &bytes[..end.unwrap_or(bytes.len())];
            if token == b"--" {
                return;
            }
            if let Some(value) = token.strip_prefix(b"androidboot.mode=") {
                self.add(value);
            }
            let Some(end) = end else { return };
            bytes = &bytes[end + 1..];
        }
    }

    fn bootconfig(&mut self, bytes: &'a [u8]) {
        for line in bytes.split(|byte| *byte == b'\n') {
            let Some(equal) = line.iter().position(|byte| *byte == b'=') else { continue };
            if trim_ascii_space(&line[..equal]) != b"androidboot.mode" {
                continue;
            }
            let value = trim_ascii_space(&line[equal + 1..]);
            let unquoted = value.strip_prefix(b"\"").and_then(|value| value.strip_suffix(b"\""));
            self.add(unquoted.unwrap_or(value));
        }
    }

    fn mode(&self) -> Mode {
        if self.invalid {
            Mode::Invalid
        } else if self.value == Some(b"charger") {
            Mode::Charger
        } else {
            Mode::Normal
        }
    }
}

pub fn mode(root: &Path) -> Result<Mode, &'static str> {
    detect_mode(root, false)
}

fn detect_mode(root: &Path, allow_pon: bool) -> Result<Mode, &'static str> {
    let dt = root.join(DEVICE_TREE);
    let compatible = read_source(&dt.join("compatible"))?;
    let names = || compatible.split(|byte| *byte == 0);
    if !names().any(|name| name == b"xiaomi,uke") || !names().any(|name| name == b"qcom,sm7675") {
        return Ok(Mode::Normal);
    }
    let cmdline = read_source(&root.join("proc/cmdline"))?;
    let bootargs = read_source(&dt.join("chosen/bootargs"))?;
    let bootconfig = read_source(&root.join("proc/bootconfig"))?;
    let mut signal = BootSignal::default();
    signal.command_line(&cmdline);
    signal.command_line(&bootargs);
    signal.bootconfig(&bootconfig);
    if allow_pon && !signal.invalid && signal.value.is_none() && !cmdline.is_empty()
        && !bootargs.is_empty() && !bootconfig.is_empty() && pon::usb_start(root) == Some(true)
    {
        return Ok(Mode::Charger);
    }
    Ok(signal.mode())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_an_unambiguous_charger_boot_request() {
        let mut boot = BootSignal::default();
        assert_eq!(boot.mode(), Mode::Normal);
        boot.command_line(b"androidboot.mode=charger -- androidboot.mode=normal");
        boot.bootconfig(b"  androidboot.mode  =  \"charger\"\n");
        assert_eq!(boot.mode(), Mode::Charger);
        boot.command_line(b"androidboot.mode=normal");
        assert_eq!(boot.mode(), Mode::Invalid);
    }

    #[test]
    fn rejects_empty_invalid_and_overlong_boot_signal_values() {
        for input in [b"androidboot.mode=".as_slice(), b"androidboot.mode=charge!r"] {
            let mut boot = BootSignal::default();
            boot.command_line(input);
            assert_eq!(boot.mode(), Mode::Invalid);
        }
        let oversized = vec![0; 16385];
        let mut boot = BootSignal::default();
        boot.command_line(&oversized);
        assert_eq!(boot.mode(), Mode::Invalid);
    }
}
