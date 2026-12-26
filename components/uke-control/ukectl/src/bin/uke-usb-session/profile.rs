// SPDX-License-Identifier: MIT
use super::*;

pub const MODES: &[(&str, &str)] = &[
    ("mtp", "ffs.mtp"),
    ("ptp", "ffs.mtp"),
    ("ethernet", "ncm.usb0"),
    ("tether", "ncm.usb0"),
    ("midi", "midi.usb0"),
    ("audio", "uac2.usb0"),
    ("webcam", "uvc.usb0"),
    ("hid", "hid.usb0"),
    ("disk", "mass_storage.usb0"),
    ("serial", "acm.gs0"),
    ("adb", "ffs.adb"),
];
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Profile(pub Vec<&'static str>);

impl Profile {
    pub fn parse(text: &str) -> Result<Self> {
        if text == "charge" {
            return Ok(Self::default());
        }
        let parts: Vec<_> = text.split('+').collect();
        let names: Vec<_> = MODES
            .iter()
            .map(|v| v.0)
            .filter(|m| parts.contains(m))
            .collect();
        ensure(
            names.len() == parts.len() && names.len() <= 4,
            "Unknown, repeated or excessive USB functions",
        )?;
        let p = Self(names);
        ensure(
            !(p.has("mtp") && p.has("ptp")
                || p.has("ethernet") && p.has("tether")
                || p.has("disk") && p.0.len() != 1),
            "Conflicting USB functions",
        )?;
        Ok(p)
    }
    pub fn name(&self) -> String {
        if self.0.is_empty() {
            "charge".into()
        } else {
            self.0.join("+")
        }
    }
    pub fn has(&self, s: &str) -> bool {
        self.0.contains(&s)
    }
    pub fn functions(&self) -> impl Iterator<Item = &'static str> + '_ {
        MODES.iter().filter(|(m, _)| self.has(m)).map(|v| v.1)
    }
    pub fn files(&self) -> bool {
        self.has("mtp") || self.has("ptp") || self.has("disk")
    }
    pub fn toggle(&self, name: &str, state: &str) -> Result<Self> {
        ensure(
            matches!(name, "adb" | "serial") && matches!(state, "on" | "off"),
            "Expected adb or serial on|off",
        )?;
        let mut parts: Vec<_> = self.0.iter().copied().filter(|s| *s != name).collect();
        if state == "on" {
            parts.push(name)
        }
        if parts.is_empty() {
            Ok(Self::default())
        } else {
            Self::parse(&parts.join("+"))
        }
    }
}
pub fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combinations() {
        for name in [
            "mtp+adb",
            "serial+mtp",
            "adb+serial",
            "mtp+serial+adb",
            "ethernet+adb",
            "ethernet+serial",
            "ethernet+mtp+adb",
            "midi+audio",
            "webcam+audio",
            "hid+adb",
            "charge",
            "disk",
            "tether",
            "ptp",
        ] {
            let p = Profile::parse(name).unwrap();
            assert_eq!(Profile::parse(&p.name()).unwrap(), p);
            assert_eq!(p.functions().count(), p.0.len());
        }
        for name in [
            "",
            "adb+",
            "adb+adb",
            "mtp+ptp",
            "ethernet+tether",
            "adb+disk",
            "charge+mtp",
            "wifi",
            "adb-tcp",
            "../serial",
            "mtp+adb+ethernet+serial+midi",
        ] {
            assert!(Profile::parse(name).is_err())
        }
    }
    #[test]
    fn developer_switches() {
        let p = Profile::parse("mtp").unwrap();
        let a = p.toggle("adb", "on").unwrap();
        assert_eq!(a.name(), "mtp+adb");
        assert_eq!(a.toggle("adb", "off").unwrap(), p);
        assert!(p.toggle("shell", "on").is_err());
        assert!(!label("../secret"));
    }
}
