// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Normal,
    Charger,
    Invalid,
}

const DEVICE_TREE: &str = "sys/firmware/devicetree/base";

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
