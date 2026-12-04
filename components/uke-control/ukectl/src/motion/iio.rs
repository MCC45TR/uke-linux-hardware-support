// SPDX-License-Identifier: MIT

use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use super::journal::{Journal, Record};
use super::ownership::{self, Setting, Store};
use super::sample::{self, Channel, Layout, Mount, Samples, ScanType, Snapshot, Vector,
    CHANNEL_NAMES, MAXIMUM_AGE_USEC};

const JOURNAL_DIRECTORY: &str = "/run/uke-control-motion";
const SYS_DEVICES: &str = "/sys/devices";
const IIO_CLASS: &str = "/sys/bus/iio/devices";

// Preserve the production fence until the fitted gravity frame and kernel
// acquisition interface have been qualified. A driver name cannot admit it.
const KERNEL_ADMITTED: bool = false;

fn now() -> u64 {
    crate::monotonic_ns(libc::CLOCK_BOOTTIME).unwrap_or_default() / 1_000
}

fn direct(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

fn text(file: File) -> Option<String> {
    let mut value = String::new();
    file.take(513).read_to_string(&mut value).ok()?;
    (value.len() <= 512).then(|| sample::trimmed(&value).to_owned())
}

fn open_relative(root: &File, path: &str, flags: libc::c_int) -> io::Result<File> {
    let path = CString::new(path)?;
    // Fixed IIO attribute names are accessed from the matched sysfs directory descriptor.
    let fd = unsafe { libc::openat(root.as_raw_fd(), path.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(fd) })
}

struct Device {
    directory: PathBuf,
    sysfs: File,
    reader: File,
    inode: u64,
    device: u64,
    major: u32,
    minor: u32,
    journal: Rc<Journal>,
}

impl Device {
    fn open(path: &Path, journal: Rc<Journal>) -> Option<Self> {
        let directory = fs::canonicalize(path).ok()?;
        if !directory.starts_with(SYS_DEVICES) { return None; }
        let basename = directory.file_name()?.to_str()?;
        let id = basename.strip_prefix("iio:device")?;
        if !id.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
        sample::unsigned(id)?;
        let sysfs = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&directory).ok()?;
        let identity = text(open_relative(&sysfs, "dev", libc::O_RDONLY).ok()?)?;
        let (major, minor) = identity.split_once(':')?;
        let major = sample::unsigned(major)?;
        let minor = sample::unsigned(minor)?;
        // The kernel allows just one reader of the IIO character device at a time.
        let reader = direct(&Path::new("/dev").join(basename)).ok()?;
        let node = reader.metadata().ok()?;
        if !node.file_type().is_char_device() || node.rdev() != libc::makedev(major, minor) { return None; }
        let info = sysfs.metadata().ok()?;
        Some(Self { directory, sysfs, reader, inode: info.ino(), device: info.dev(), major, minor, journal })
    }

    fn read_attribute(&self, path: &str) -> Option<String> {
        text(open_relative(&self.sysfs, path, libc::O_RDONLY).ok()?)
    }

    fn same_identity(&self, record: &Record) -> bool {
        self.inode == record.inode && self.device == record.device
            && self.major == record.major && self.minor == record.minor
    }
}

impl Store for Device {
    fn read(&mut self, path: &str) -> Option<String> {
        if !ownership::setting_path(path) { return None; }
        self.read_attribute(path)
    }

    fn write(&mut self, path: &str, value: &str) -> bool {
        if !ownership::setting_path(path) { return false; }
        let Ok(mut file) = open_relative(&self.sysfs, path, libc::O_WRONLY) else { return false; };
        let mut format = MaybeUninit::<libc::statfs>::uninit();
        // Only an actual kernel sysfs value can be written by the transaction.
        if !file.metadata().is_ok_and(|info| info.is_file() && info.uid() == 0 && info.mode() & 0o022 == 0)
            || unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
            || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
        {
            return false;
        }
        // Sysfs values are replaced in one write. A short write must trigger rollback.
        file.write(value.as_bytes()).is_ok_and(|count| count == value.len())
    }

    fn save(&mut self, settings: &[Setting]) -> bool {
        let Some(path) = self.directory.to_str() else { return false; };
        let record = Record { version: 1, path: path.into(), inode: self.inode, device: self.device,
            major: self.major, minor: self.minor, settings: settings.to_vec() };
        serde_json::to_vec(&record).is_ok_and(|bytes| self.journal.save(&bytes).is_ok())
    }

    fn clear(&mut self) -> bool { self.journal.clear().is_ok() }
}

fn recover_journal(journal: &Rc<Journal>) -> io::Result<()> {
    journal.discard_pending()?;
    let Some(bytes) = journal.load()? else { return Ok(()); };
    let record = Record::decode(&bytes)?;
    let Some(mut device) = Device::open(Path::new(&record.path), Rc::clone(journal)) else {
        return Err(io::ErrorKind::NotConnected.into());
    };
    if !device.same_identity(&record) || !ownership::restore(&mut device, &record.settings) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

pub(super) fn recover() -> io::Result<()> {
    let journal = Rc::new(Journal::open(Path::new(JOURNAL_DIRECTORY), 0)?);
    recover_journal(&journal)
}

pub(super) struct Plan {
    layout: Layout,
    scale: Vector,
    settings: Vec<Setting>,
}

pub(super) fn prepare(read: impl Fn(&str) -> Option<String>, scan_files: impl IntoIterator<Item = String>) -> Option<Plan> {
    let mut channels = Vec::new();
    let mut settings = Vec::new();
    for name in CHANNEL_NAMES {
        let prefix = format!("scan_elements/{name}");
        let index = sample::unsigned(&read(&format!("{prefix}_index"))?)?;
        let scan = ScanType::parse(&read(&format!("{prefix}_type"))?)?;
        channels.push(Channel { name: name.into(), index, scan });
        let enable = format!("{prefix}_en");
        let before = read(&enable)?;
        if !matches!(before.as_str(), "0" | "1") { return None; }
        settings.push(Setting(enable, before, "1".into()));
    }
    let layout = Layout::make(channels)?;
    if scan_files.into_iter().any(|name| name.ends_with("_en") && !ownership::setting_path(&format!("scan_elements/{name}"))) {
        return None;
    }
    let mut scale = [0.0; 3];
    for (index, axis) in ['x', 'y', 'z'].into_iter().enumerate() {
        let raw = read(&format!("in_gravity_{axis}_scale")).or_else(|| read("in_gravity_scale"))?;
        scale[index] = sample::scalar(&raw).filter(|value| *value > 0.0)?;
    }
    for (path, value) in [("current_timestamp_clock", "boottime"), ("buffer/length", "4"), ("buffer/watermark", "1")] {
        settings.push(Setting(path.into(), read(path)?, value.into()));
    }
    settings.push(Setting("buffer/enable".into(), "0".into(), "1".into()));
    ownership::valid(&settings).then_some(Plan { layout, scale, settings })
}

struct Active {
    device: Device,
    plan: Plan,
    samples: Samples,
    deadline: u64,
}

impl Active {
    fn capture(&mut self, fd_events: u32, changes: &mut Vec<Option<Snapshot>>) -> bool {
        if fd_events & (libc::EPOLLERR | libc::EPOLLHUP) as u32 != 0 { return false; }
        let mut buffer = [0; 56 * 32];
        let stride = self.plan.layout.bytes;
        let capacity = buffer.len() / stride * stride;
        let count = match self.device.reader.read(&mut buffer[..capacity]) {
            Ok(count) if count > 0 && count % stride == 0 => count,
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => return true,
            _ => return false,
        };
        for frame in buffer[..count].chunks_exact(stride) {
            let Some(packet) = self.plan.layout.read(frame, self.plan.scale) else { return false; };
            let clock = now();
            let changed = self.samples.observe(packet, clock);
            let fresh = self.samples.current(clock);
            if changed { changes.push(fresh); }
            if let Some(sample) = fresh { self.deadline = sample.timestamp_usec.saturating_add(MAXIMUM_AGE_USEC); }
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Iio {
    active: Option<Active>,
}

impl Iio {
    pub(super) fn start(&mut self) -> bool {
        if self.active.is_some() { return true; }
        if !KERNEL_ADMITTED { return false; }
        let Ok(journal) = Journal::open(Path::new(JOURNAL_DIRECTORY), 0).map(Rc::new) else { return false; };
        if recover_journal(&journal).is_err() { return false; }
        let Ok(entries) = fs::read_dir(IIO_CLASS) else { return false; };
        for entry in entries {
            let Ok(entry) = entry else { return false; };
            let Some(mount) = direct(&entry.path().join("in_gravity_mount_matrix")).ok()
                .and_then(text).and_then(|value| Mount::parse(&value)) else { continue; };
            if let Some(active) = Self::activate(&entry.path(), mount, Rc::clone(&journal)) {
                self.active = Some(active);
                return true;
            }
            // A failed restore or uncertain journal must block any other IIO consumer attempt.
            if !matches!(journal.load(), Ok(None)) { return false; }
        }
        false
    }

    fn activate(path: &Path, mount: Mount, journal: Rc<Journal>) -> Option<Active> {
        let mut device = Device::open(path, journal)?;
        if device.read("buffer/enable").as_deref() != Some("0") { return None; }
        let scan_entries = fs::read_dir(device.directory.join("scan_elements")).ok()?
            .map(|entry| entry.ok()?.file_name().into_string().ok()).collect::<Option<Vec<_>>>()?;
        let plan = prepare(|attribute| device.read_attribute(attribute), scan_entries)?;
        let epoch = now();
        let mut samples = Samples::default();
        if !samples.begin(Some(mount), epoch) || !ownership::configure(&mut device, &plan.settings) { return None; }
        Some(Active { device, plan, samples, deadline: epoch.saturating_add(MAXIMUM_AGE_USEC) })
    }

    pub(super) fn current(&self) -> Option<Snapshot> {
        self.active.as_ref().and_then(|active| active.samples.current(now()))
    }

    pub(super) fn reader(&self) -> Option<RawFd> {
        self.active.as_ref().map(|active| active.device.reader.as_raw_fd())
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        self.active.as_ref().map(|active| active.deadline)
    }

    pub(super) fn expire(&mut self) -> bool {
        self.active.as_mut().is_some_and(|active| active.samples.expire(now()))
    }

    // On failure the caller removes its readiness sources before closing the device.
    pub(super) fn read_ready(&mut self, events: u32, changes: &mut Vec<Option<Snapshot>>) -> bool {
        self.active.as_mut().is_some_and(|active| active.capture(events, changes))
    }

    pub(super) fn stop(&mut self) {
        if let Some(mut active) = self.active.take() {
            ownership::restore(&mut active.device, &active.plan.settings);
        }
    }
}

impl Drop for Iio {
    fn drop(&mut self) { self.stop(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::Scratch;
    use std::collections::BTreeMap;

    fn attributes() -> BTreeMap<String, String> {
        let mut data = BTreeMap::new();
        for (index, name) in CHANNEL_NAMES.into_iter().enumerate() {
            let prefix = format!("scan_elements/{name}");
            data.insert(format!("{prefix}_index"), index.to_string());
            data.insert(format!("{prefix}_type"), "le:s64/64>>0".into());
            data.insert(format!("{prefix}_en"), "0".into());
        }
        for (key, value) in [("in_gravity_scale", "0.000001"), ("in_gravity_x_scale", "0.000002"),
            ("current_timestamp_clock", "monotonic"), ("buffer/length", "2"), ("buffer/watermark", "2")]
        {
            data.insert(key.into(), value.into());
        }
        data
    }

    #[test]
    fn plans_the_original_seven_channels_and_leaves_buffer_enable_last() {
        let data = attributes();
        let scan = CHANNEL_NAMES.map(|name| format!("{name}_en"));
        let plan = prepare(|key| data.get(key).cloned(), scan).unwrap();
        assert_eq!(plan.settings.len(), 11);
        assert_eq!(plan.settings.last().unwrap(), &Setting("buffer/enable".into(), "0".into(), "1".into()));
        assert_eq!(plan.layout.bytes, 56);
        assert_eq!(plan.scale, [0.000002, 0.000001, 0.000001]);
    }

    #[test]
    fn refuses_unexpected_scan_channels_and_attributes_before_configuring() {
        let read_plan = |map: &BTreeMap<String, String>| prepare(|key| map.get(key).cloned(), Vec::new());
        for (key, value) in [("in_gravity_scale", "NaN"), ("in_gravity_scale", "0"),
            ("scan_elements/in_gravity_y_index", "0"), ("scan_elements/in_timestamp_type", "le:s32/32"),
            ("scan_elements/in_gravity_y_en", "2"), ("buffer/length", "0"), ("current_timestamp_clock", "unknown")]
        {
            let mut data = attributes();
            data.insert(key.into(), value.into());
            assert!(read_plan(&data).is_none(), "{key}");
        }
        let mut data = attributes();
        assert!(prepare(|key| data.get(key).cloned(), vec!["in_temp_en".into()]).is_none());
        data.remove("scan_elements/in_accel_linear_z_en");
        assert!(read_plan(&data).is_none());
    }

    #[test]
    fn keeps_the_admission_gate_closed_and_preserves_unmatched_recovery_state() {
        let mut source = Iio::default();
        assert!(!source.start());
        assert!(source.current().is_none() && source.reader().is_none() && source.deadline().is_none());
        assert!(!source.read_ready(libc::EPOLLIN as u32, &mut Vec::new()));
        assert!(!source.expire());
        let scratch = Scratch::new();
        let owner = unsafe { libc::geteuid() };
        let journal = Rc::new(Journal::open(&scratch.0, owner).unwrap());
        recover_journal(&journal).unwrap();
        let device = scratch.0.join("iio:device0");
        fs::create_dir(&device).unwrap();
        fs::write(device.join("sentinel"), b"unchanged").unwrap();
        let record = Record { version: 1, path: device.to_str().unwrap().into(), inode: 1, device: 1,
            major: 1, minor: 0, settings: vec![Setting("buffer/enable".into(), "0".into(), "1".into())] };
        let bytes = serde_json::to_vec(&record).unwrap();
        journal.save(&bytes).unwrap();
        assert!(recover_journal(&journal).is_err());
        assert_eq!(journal.load().unwrap(), Some(bytes));
        assert_eq!(fs::read(device.join("sentinel")).unwrap(), b"unchanged");
    }
}
