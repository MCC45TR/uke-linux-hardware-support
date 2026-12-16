// SPDX-License-Identifier: MIT

mod clock_floor;
mod configuration;
mod counter_clock;
mod counter_platform;
mod entry;
mod platform;
mod rtc_platform;
mod secure_rtc;
pub(crate) mod stored;
pub(crate) mod unified;

pub use entry::run;
pub(crate) use platform::inspect_root;

pub(crate) const STAGING_CLOCK_DEFERRED_STATUS: u8 = 75;

pub(crate) fn clock_synchronized() -> std::io::Result<bool> {
    Ok(clock_floor::sample()?.synchronized)
}

pub(crate) fn check_rtc() -> std::io::Result<()> {
    let mut rtc = rtc_platform::Device::open(false)?;
    secure_rtc::check(&mut rtc, clock_floor::sample)
}

pub(crate) fn check_rtc_if_requested() -> std::io::Result<()> {
    if rtc_platform::requested()? { check_rtc()?; }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Profile {
    Linux,
    Userdata,
}

impl Profile {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Userdata => "userdata",
        }
    }

    pub(crate) fn parse_state(bytes: &[u8]) -> Result<Self, &'static str> {
        match bytes {
            b"format=1\nroot=linux\n" => Ok(Self::Linux),
            b"format=1\nroot=userdata\n" => Ok(Self::Userdata),
            _ => Err("Malformed installation profile"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Filesystem {
    Ext4,
    Xfs,
    Btrfs,
    F2fs,
}

impl Filesystem {
    fn name(self) -> &'static str {
        match self {
            Self::Ext4 => "ext4",
            Self::Xfs => "xfs",
            Self::Btrfs => "btrfs",
            Self::F2fs => "f2fs",
        }
    }

    fn parse(name: &[u8]) -> Option<Self> {
        match name {
            b"ext4" => Some(Self::Ext4),
            b"xfs" => Some(Self::Xfs),
            b"btrfs" => Some(Self::Btrfs),
            b"f2fs" => Some(Self::F2fs),
            _ => None,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct RootMount {
    pub(crate) device: (u32, u32),
    pub(crate) filesystem: Filesystem,
    pub(crate) writable: bool,
}

fn decimal(value: &[u8]) -> Result<u32, &'static str> {
    const INVALID: &str = "Invalid root device number";
    if value.is_empty() || !value.iter().all(u8::is_ascii_digit) {
        return Err(INVALID);
    }
    std::str::from_utf8(value).map_err(|_| INVALID)?.parse().map_err(|_| INVALID)
}

fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split_inclusive(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

fn words(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(u8::is_ascii_whitespace).filter(|field| !field.is_empty())
}

pub(crate) fn root_mount(
    mountinfo: &[u8],
    mut btrfs_member: impl FnMut((u32, u32)) -> Result<(u32, u32), &'static str>,
) -> Result<RootMount, &'static str> {
    if mountinfo.is_empty() || mountinfo.len() > 1024 * 1024 {
        return Err("Missing or oversized mount table");
    }
    let mut root = None;
    for line in lines(mountinfo) {
        if line.len() > 8192 { return Err("Oversized mount row"); }
        let mut fields = words(line);
        let (Some(device), Some(source_root), Some(target), Some(options)) =
            (fields.nth(2), fields.next(), fields.next(), fields.next())
        else { return Err("Incomplete mount row"); };
        if target != b"/" { continue; }
        if root.is_some() || source_root != b"/" { return Err("Ambiguous or partial root mount"); }
        let writable = options.split(|flag| *flag == b',').any(|flag| flag == b"rw");
        if writable == options.split(|flag| *flag == b',').any(|flag| flag == b"ro") {
            return Err("Invalid root mount access mode");
        }
        let filesystem = fields.find(|field| *field == b"-").and_then(|_| fields.next())
            .and_then(Filesystem::parse).ok_or("Supported physical root filesystem required")?;
        let colon = device.iter().position(|byte| *byte == b':').ok_or("Invalid root device")?;
        let number = (decimal(&device[..colon])?, decimal(&device[colon + 1..])?);
        let device = if filesystem == Filesystem::Btrfs { btrfs_member(number)? } else { number };
        if device.0 == 0 { return Err("Virtual root refused"); }
        root = Some(RootMount { device, filesystem, writable });
    }
    root.ok_or("Root mount not found")
}

pub(crate) fn classify(
    uevent: &[u8],
    cmdline: &[u8],
    physical_ufs: bool,
    filesystem: Filesystem,
) -> Result<Profile, &'static str> {
    if !physical_ufs { return Err("Measured Uke physical UFS root required"); }
    if uevent.len() > 8192 || cmdline.len() > 8192 { return Err("Oversized root observation"); }
    let mut partition = lines(uevent).filter_map(|line| line.strip_prefix(b"PARTNAME="));
    let name = partition.next();
    if partition.next().is_some() { return Err("Duplicate partition name"); }
    let profile = match name {
        Some(b"linux") => Profile::Linux,
        Some(b"userdata") => Profile::Userdata,
        _ => return Err("Unsupported root partition"),
    };
    let mut arguments = words(cmdline).filter_map(|flag| flag.strip_prefix(b"root="));
    let selector = arguments.next().and_then(|argument| argument.strip_prefix(b"PARTLABEL="));
    if arguments.next().is_some() { return Err("Multiple root selectors"); }
    if selector != Some(profile.name().as_bytes()) { return Err("Mounted root and boot selector differ"); }
    if profile == Profile::Linux && filesystem != Filesystem::Ext4 {
        return Err("Root profile and filesystem differ");
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn not_btrfs(_: (u32, u32)) -> Result<(u32, u32), &'static str> {
        panic!("Only Btrfs may resolve an anonymous mount device");
    }

    #[test]
    fn requires_one_complete_native_root_and_distinguishes_access_modes() {
        let linux = "14 1 8:73 / / rw,relatime shared:2 - ext4 /dev/sda73 rw\n";
        let root = root_mount(linux.as_bytes(), not_btrfs).unwrap();
        assert_eq!(root, RootMount { device: (8, 73), filesystem: Filesystem::Ext4, writable: true });
        let readonly = linux.replace("rw,relatime", "ro,relatime");
        assert!(!root_mount(readonly.as_bytes(), not_btrfs).unwrap().writable);
        let other_mnt = b"30 14 0:28 / /home/\xff rw - tmpfs tmpfs rw\n";
        assert_eq!(root_mount(&[linux.as_bytes(), other_mnt].concat(), not_btrfs), Ok(root));
        for invalid in [
            "".into(),
            linux.repeat(2),
            linux.replace(" / / ", " /profile / "),
            linux.replace("rw,relatime", "rw,ro,relatime"),
            linux.replace("8:73", "0:73"),
            linux.replace("8:73", "+8:73"),
            linux.replace("8:73", "8:73:1"),
            linux.replace("ext4", "overlay"),
            format!("{linux}malformed\n"),
        ] {
            assert!(root_mount(invalid.as_bytes(), not_btrfs).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn resolves_single_device_btrfs_before_treating_the_mount_as_physical() {
        let row = b"31 1 0:41 / / rw - btrfs /dev/sda75 rw\n";
        let mount = root_mount(row, |number| {
            assert_eq!(number, (0, 41));
            Ok((8, 75))
        }).unwrap();
        assert_eq!(mount.device, (8, 75));
        assert_eq!(mount.filesystem, Filesystem::Btrfs);
        assert!(root_mount(row, |_| Ok((0, 12))).is_err());
        assert!(root_mount(row, |_| Err("multiple members")).is_err());
    }

    #[test]
    fn corroborates_ufs_partition_boot_selector_filesystem_and_existing_state() {
        let data = b"DEVNAME=sda75\nPARTNAME=userdata\n";
        for fs in [Filesystem::Ext4, Filesystem::Xfs, Filesystem::Btrfs, Filesystem::F2fs] {
            assert_eq!(classify(data, b"quiet root=PARTLABEL=userdata ro", true, fs), Ok(Profile::Userdata));
        }
        assert_eq!(classify(b"PARTNAME=linux", b"root=PARTLABEL=linux", true, Filesystem::Ext4), Ok(Profile::Linux));
        assert!(classify(b"PARTNAME=linux", b"root=PARTLABEL=linux", true, Filesystem::F2fs).is_err());
        assert!(classify(data, b"root=PARTLABEL=userdata", false, Filesystem::Ext4).is_err());
        assert!(classify(data, b"root=PARTLABEL=linux", true, Filesystem::Ext4).is_err());
        assert!(classify(data, b"root=PARTLABEL=userdata root=", true, Filesystem::Ext4).is_err());
        assert!(classify(&data.repeat(2), b"root=PARTLABEL=userdata", true, Filesystem::Ext4).is_err());
        assert_eq!(Profile::parse_state(b"format=1\nroot=linux\n"), Ok(Profile::Linux));
        assert_eq!(Profile::parse_state(b"format=1\nroot=userdata\n"), Ok(Profile::Userdata));
        assert!(Profile::parse_state(b"format=1\nroot=linux\nextra=userdata\n").is_err());
    }
}
