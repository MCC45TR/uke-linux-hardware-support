// SPDX-License-Identifier: GPL-2.0-or-later
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
pub const CONFIG: &str = "/etc/plymouth/uke.conf";
pub const RESULT: &str = "/var/lib/uke-splash/result";
pub const EVENT: &str = "/run/uke-splash/event";
const SCHEMA: &[(&str, &str)] = &[
    ("profile", "normal simple technical"),
    ("logo", "auto fedora"),
    ("accent", "blue teal violet"),
    ("bar", "line dots"),
    ("motion", "1 0"),
    ("large", "0 1"),
    ("contrast", "0 1"),
    ("battery", "0 1"),
    ("stages", "1 0"),
    ("percent", "1 0"),
    ("kernel", "0 1"),
    ("slot", "0 1"),
    ("errors", "1 0"),
    ("fade", "1 0"),
];
// Fedora x86_64 and AArch64 use different Linux fcntl layouts.
#[cfg(target_arch = "aarch64")]
const NOFOLLOW: i32 = 0o100000;
#[cfg(target_arch = "x86_64")]
const NOFOLLOW: i32 = 0o400000;
const NONBLOCK: i32 = 0o4000;
pub fn read(path: impl AsRef<Path>, limit: u64) -> io::Result<String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW | NONBLOCK)
        .open(path)?; // Linux O_NOFOLLOW | O_NONBLOCK
    let m = f.metadata()?;
    if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    bounded(f, limit)
}
pub fn bounded(f: File, limit: u64) -> io::Result<String> {
    let mut s = String::new();
    f.take(limit + 1).read_to_string(&mut s)?;
    if s.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(s)
}
#[derive(Debug, Clone, PartialEq)]
pub struct Config(BTreeMap<&'static str, &'static str>);
impl Default for Config {
    fn default() -> Self {
        Self(
            SCHEMA
                .iter()
                .map(|&(k, v)| (k, v.split(' ').next().unwrap_or("")))
                .collect(),
        )
    }
}
impl Config {
    pub fn get(&self, k: &str) -> &'static str {
        self.0.get(k).copied().unwrap_or("")
    }
    pub fn on(&self, k: &str) -> bool {
        self.get(k) == "1"
    }
    pub fn apply<'a>(&mut self, lines: impl Iterator<Item = &'a str>) -> Result<(), &'static str> {
        let mut changes = BTreeMap::new();
        for line in lines {
            let (k, v) = line.split_once('=').ok_or("Expected key=value")?;
            let &(name, values) = SCHEMA
                .iter()
                .find(|(n, _)| *n == k)
                .ok_or("Unknown option")?;
            let value = values.split(' ').find(|s| *s == v).ok_or("Invalid value")?;
            if changes.insert(name, value).is_some() {
                return Err("Duplicate option");
            }
        }
        if changes.is_empty() {
            return Err("No settings supplied");
        }
        self.0.extend(changes);
        Ok(())
    }
    pub fn load() -> Self {
        let mut cfg = Self::default();
        if let Ok(data) = read(CONFIG, 1024) {
            let _ = cfg.apply(data.lines());
        }
        cfg
    }
    pub fn encode(&self) -> String {
        self.0.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict() {
        let mut c = Config::default();
        let d = c.clone();
        for s in [
            "motion=1\nslot=2",
            "logo=foo",
            "bar=dots\nbar=line",
            "kernel=1\n",
            "",
        ] {
            assert!(c.apply(s.split('\n')).is_err());
            assert_eq!(c, d)
        }
        c.apply(["profile=technical", "motion=0", "large=1"].into_iter())
            .unwrap();
        assert!(!c.on("motion") && c.on("large"));
        let mut r = Config::default();
        r.apply(c.encode().lines()).unwrap();
        assert_eq!(r, c)
    }
}

#[test]
fn flags_match_native_linux() {
    let link = std::env::temp_dir().join(format!("uke-splash-link-{}", std::process::id()));
    std::os::unix::fs::symlink("/proc/version", &link).unwrap();
    let blocked = read(&link, 4096);
    std::fs::remove_file(link).unwrap();
    assert_eq!(blocked.unwrap_err().raw_os_error(), Some(40));
    assert!(!read("/proc/version", 4096).unwrap().is_empty());
}
