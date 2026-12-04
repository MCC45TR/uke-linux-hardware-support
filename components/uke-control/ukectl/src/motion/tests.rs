// SPDX-License-Identifier: MIT

use std::collections::BTreeMap;
use std::ffi::{CString, OsString};
use std::fs::{self, Permissions};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;

use super::journal::{Journal, Record};
use super::ownership::{self, Setting, Store};
use super::sample::{Channel, Layout, Mount, Packet, Samples, ScanType, CHANNEL_NAMES, MAXIMUM_AGE_USEC};

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        let template = std::env::temp_dir().join("uke-motion-test.XXXXXX");
        let mut name = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
        assert!(!unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) }.is_null());
        name.pop();
        Self(PathBuf::from(OsString::from_vec(name)))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn identity() -> Mount {
    Mount::parse("1,0,0;0,1,0;0,0,1\n").unwrap()
}

fn tilt(degrees: f64, timestamp_usec: u64, yaw: f64) -> Packet {
    let tilt = degrees.to_radians();
    let yaw = yaw.to_radians();
    Packet { gravity: [9.81 * tilt.sin() * yaw.cos(), 9.81 * tilt.sin() * yaw.sin(), 9.81 * tilt.cos()], timestamp_usec }
}

#[test]
fn requires_an_orthonormal_mount_and_a_current_sample_generation() {
    for text in ["", "1,0,0;0,1,0;0,0,NaN", "2,0,0;0,1,0;0,0,1", "1,0,0;1,0,0;0,0,1",
        "1,0,0;0,1,0", "1,0,0;0,1,0;0,0,1;0", "1,0,0;0,1,0;0,0,1;", "+1,0,0;0,1,0;0,0,1"]
    {
        assert!(Mount::parse(text).is_none(), "{text}");
    }
    let rotated = Mount::parse("0,1,0;0,0,1;1,0,0").unwrap();
    let mut samples = Samples::default();
    assert!(!samples.begin(None, 100));
    assert!(!samples.observe(tilt(0.0, 101, 0.0), 101));
    assert!(samples.current(101).is_none());
    assert!(samples.begin(Some(rotated), 200));
    assert!(!samples.observe(tilt(0.0, 199, 0.0), 200));
    assert!(samples.observe(tilt(0.0, 201, 0.0), 201));
    assert_eq!(samples.current(201).unwrap().inclination, 90.0);
    assert!(samples.begin(Some(identity()), 300));
    assert!(!samples.observe(tilt(0.0, 201, 0.0), 300));
}

#[test]
fn parses_aligned_iio_scalar_frames_and_rejects_unsupported_channels() {
    let channels: Vec<_> = CHANNEL_NAMES.into_iter().enumerate().map(|(index, name)| Channel {
        name: name.into(), index: index as u32, scan: ScanType::parse("le:s64/64>>0").unwrap(),
    }).collect();
    let layout = Layout::make(channels.clone()).unwrap();
    assert_eq!(layout.bytes, 56);
    let mut data = [0; 56];
    data[16..24].copy_from_slice(&9_810_000_i64.to_le_bytes());
    data[24..32].copy_from_slice(&5_000_000_i64.to_le_bytes());
    data[48..56].copy_from_slice(&1_001_000_i64.to_le_bytes());
    let sample = layout.read(&data, [0.000001; 3]).unwrap();
    assert!((sample.gravity[2] - 9.81).abs() < 1e-9);
    assert_eq!(sample.gravity[..2], [0.0; 2]);
    assert_eq!(sample.timestamp_usec, 1001);
    assert!(layout.read(&data[..55], [1.0; 3]).is_none());
    assert!(layout.read(&data, [1.0, 1.0, 0.0]).is_none());
    data[48..56].copy_from_slice(&(-1_i64).to_le_bytes());
    assert!(layout.read(&data, [1.0; 3]).is_none());

    let compact = vec![
        Channel { name: "in_timestamp".into(), index: 31, scan: ScanType::parse("le:s64/64").unwrap() },
        Channel { name: "in_gravity_z".into(), index: 3, scan: ScanType::parse("le:s32/32").unwrap() },
        Channel { name: "in_gravity_x".into(), index: 1, scan: ScanType::parse("be:s12/16>>4").unwrap() },
        Channel { name: "in_gravity_y".into(), index: 2, scan: ScanType::parse("be:u12/16>>4").unwrap() },
    ];
    let layout = Layout::make(compact).unwrap();
    assert_eq!(layout.bytes, 16);
    let mut data = [0; 16];
    data[..4].copy_from_slice(&[0xff, 0xf0, 0xff, 0xf0]);
    data[4..8].copy_from_slice(&(-20_i32).to_le_bytes());
    data[8..16].copy_from_slice(&2_000_i64.to_le_bytes());
    assert_eq!(layout.read(&data, [1.0; 3]).unwrap().gravity, [-1.0, 4095.0, -20.0]);

    for invalid in ["le:s0/64>>0", "le:s64/64>>1", "le:s32/32X3>>0", "le:f32/32>>0",
        "le:s64/63>>0", "le:s64/64>>999999999999999999999"]
    {
        assert!(ScanType::parse(invalid).is_none());
    }
    let mut invalid = channels.clone();
    invalid[1].index = 0;
    assert!(Layout::make(invalid).is_none());
    let mut invalid = channels.clone();
    invalid[1].name = CHANNEL_NAMES[0].into();
    assert!(Layout::make(invalid).is_none());
    let mut invalid = channels.clone();
    invalid[3].name = "in_temperature".into();
    assert!(Layout::make(invalid).is_none());
    let mut invalid = channels.clone();
    invalid[6].scan = ScanType::parse("le:s32/32").unwrap();
    assert!(Layout::make(invalid).is_none());
    assert!(Layout::make(channels[..6].to_vec()).is_none());
}

#[test]
fn publishes_only_fresh_posture_changes_and_expiration_edges() {
    let mut samples = Samples::default();
    assert!(samples.begin(Some(identity()), 100));
    for (time, degrees, changed) in [(101, 0.0, true), (102, 30.0, false), (103, 41.0, true),
        (104, 44.0, false), (105, 46.0, true), (106, 43.0, true), (107, 39.0, true), (108, 180.0, true)]
    {
        assert_eq!(samples.observe(tilt(degrees, time, 90.0), time), changed);
        let sample = samples.current(time).unwrap();
        assert_eq!(sample.timestamp_usec, time);
        assert!((sample.inclination - degrees).abs() < 1e-7);
    }
    assert!(!samples.expire(108 + MAXIMUM_AGE_USEC - 1));
    assert!(samples.expire(108 + MAXIMUM_AGE_USEC));
    assert!(!samples.expire(108 + MAXIMUM_AGE_USEC + 1));
    assert!(samples.observe(tilt(1.0, 2_000_100, 0.0), 2_000_100));
    assert!(samples.observe(tilt(2.0, 2_000_200, 0.0), 2_000_199));
    assert!(!samples.observe(tilt(1.0, 2_000_100, 0.0), 2_000_200));
    assert!(samples.current(2_000_200).is_none());
    assert!(samples.observe(tilt(2.0, 2_000_101, 0.0), 2_000_201));
    assert!(samples.observe(Packet { gravity: [f64::NAN, 0.0, 0.0], timestamp_usec: 2_000_102 }, 2_000_202));
    assert!(samples.current(2_000_202).is_none());
}

fn settings() -> Vec<Setting> {
    [("current_timestamp_clock", "monotonic", "boottime"), ("buffer/length", "2", "4"),
     ("scan_elements/in_timestamp_en", "0", "1"), ("buffer/enable", "0", "1")]
        .map(|(key, before, after)| Setting(key.into(), before.into(), after.into())).to_vec()
}

#[derive(Default)]
struct Fake {
    values: BTreeMap<String, String>,
    journal: Vec<Setting>,
    writes: Vec<String>,
    fail_at: Option<usize>,
    fail_save: bool,
    fail_clear: bool,
}

impl Fake {
    fn fresh(settings: &[Setting]) -> Self {
        Self { values: settings.iter().map(|setting| (setting.0.clone(), setting.1.clone())).collect(), ..Self::default() }
    }
}

impl Store for Fake {
    fn read(&mut self, path: &str) -> Option<String> { self.values.get(path).cloned() }

    fn write(&mut self, path: &str, text: &str) -> bool {
        assert!(!self.journal.is_empty());
        self.writes.push(path.into());
        if self.fail_at == Some(self.writes.len()) { return false; }
        self.values.insert(path.into(), text.into());
        true
    }

    fn save(&mut self, settings: &[Setting]) -> bool {
        if self.fail_save { return false; }
        self.journal = settings.to_vec();
        true
    }

    fn clear(&mut self) -> bool {
        if self.fail_clear { return false; }
        self.journal.clear();
        true
    }
}

#[test]
fn enables_last_then_recovers_each_partial_configuration_in_reverse() {
    let settings = settings();
    let original = Fake::fresh(&settings).values;
    let mut store = Fake::fresh(&settings);
    assert!(ownership::configure(&mut store, &settings));
    assert_eq!(store.writes.last().unwrap(), "buffer/enable");
    store.writes.clear();
    assert!(ownership::restore(&mut store, &settings));
    assert_eq!(store.writes.first().unwrap(), "buffer/enable");
    assert!(store.journal.is_empty());
    for failed_write in 1..=settings.len() {
        let mut store = Fake::fresh(&settings);
        store.fail_at = Some(failed_write);
        assert!(!ownership::configure(&mut store, &settings));
        assert_eq!(store.values, original);
        assert!(store.journal.is_empty());
    }
    for crash in 0..=settings.len() {
        let mut store = Fake::fresh(&settings);
        assert!(store.save(&settings));
        for Setting(key, _, after) in &settings[..crash] { store.values.insert(key.clone(), after.clone()); }
        assert!(ownership::restore(&mut store, &settings));
        assert_eq!(store.values, original);
    }
}

#[test]
fn preserves_foreign_settings_and_retains_the_journal_until_restore_succeeds() {
    let settings = settings();
    for name in ["/buffer/enable", "../buffer/enable", "scan_elements/../enable_en", "scan_elements/in_temp_en", "sampling_frequency"] {
        assert!(!ownership::setting_path(name));
    }
    let mut store = Fake::fresh(&settings);
    store.fail_save = true;
    assert!(!ownership::configure(&mut store, &settings));
    assert!(store.writes.is_empty());
    let mut store = Fake::fresh(&settings);
    assert!(ownership::configure(&mut store, &settings));
    store.values.insert("buffer/length".into(), "99".into());
    store.writes.clear();
    assert!(!ownership::restore(&mut store, &settings));
    assert!(store.writes.is_empty());
    assert_eq!(store.journal, settings);
    store.values.insert("buffer/length".into(), "4".into());
    store.fail_at = Some(1);
    assert!(!ownership::restore(&mut store, &settings));
    assert_eq!(store.values["buffer/enable"], "1");
    store.fail_clear = true;
    assert!(!ownership::restore(&mut store, &settings));
    assert_eq!(store.journal, settings);
    store.fail_clear = false;
    assert!(ownership::restore(&mut store, &settings));
    assert!(store.journal.is_empty());
}

#[test]
fn preserves_legacy_journal_schema_rejects_duplicates_and_invalid_values() {
    let text = br#"{"device":42,"inode":18446744073709551615,"major":240,"minor":0,"path":"/sys/devices/platform/iio:device0","settings":[["buffer/length","2","4"],["buffer/enable","0","1"]],"version":1}"#;
    let record = Record::decode(text).unwrap();
    assert_eq!(record.inode, u64::MAX);
    assert_eq!(record.settings[0], Setting("buffer/length".into(), "2".into(), "4".into()));
    assert_eq!(Record::decode(&serde_json::to_vec(&record).unwrap()).unwrap(), record);
    let source = std::str::from_utf8(text).unwrap();
    for invalid in [source.replace("\"version\":1", "\"version\":2"),
        source.replace("\"version\":1", "\"version\":1,\"version\":1"),
        source.replace("\"version\":1", "\"version\":1,\"extension\":1,\"extension\":2"),
        source.replace("\"minor\":0", "\"minor\":4294967296"),
        source.replace("\"buffer/length\",\"2\",\"4\"", "\"buffer/length\",\"-1\",\"4\""),
        source.replace("\"buffer/enable\",\"0\",\"1\"", "\"buffer/enable\",\"1\",\"1\""),
        format!("{source} false")]
    {
        assert!(Record::decode(invalid.as_bytes()).is_err(), "{invalid}");
    }
}

#[test]
fn atomically_preserves_existing_journals_and_refuses_unsafe_paths() {
    let scratch = Scratch::new();
    let owner = unsafe { libc::geteuid() };
    let journal = Journal::open(&scratch.0, owner).unwrap();
    let file = scratch.0.join("ownership.json");
    let pending = scratch.0.join("ownership.json.new");
    assert_eq!(journal.load().unwrap(), None);
    journal.discard_pending().unwrap();
    journal.save(b"first").unwrap();
    assert!(journal.save(b"second").is_err());
    assert_eq!(journal.load().unwrap().unwrap(), b"first");
    assert!(!pending.exists());
    journal.clear().unwrap();
    fs::write(&pending, b"partially written").unwrap();
    fs::set_permissions(&pending, Permissions::from_mode(0o600)).unwrap();
    assert!(journal.save(b"blocked").is_err());
    journal.discard_pending().unwrap();
    journal.save(b"recovered").unwrap();
    fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
    assert!(journal.load().is_err() && journal.clear().is_err());
    fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
    let hardlink = scratch.0.join("hardlink");
    fs::hard_link(&file, &hardlink).unwrap();
    assert!(journal.load().is_err() && journal.clear().is_err());
    fs::remove_file(&hardlink).unwrap();
    journal.clear().unwrap();
    fs::write(&hardlink, b"external").unwrap();
    symlink(&hardlink, &file).unwrap();
    assert!(journal.load().is_err() && journal.clear().is_err() && journal.save(b"new").is_err());
    fs::remove_file(&file).unwrap();
    symlink(&hardlink, &pending).unwrap();
    assert!(journal.discard_pending().is_err() && journal.save(b"new").is_err());
    fs::remove_file(pending).unwrap();
    assert_eq!(fs::read(hardlink).unwrap(), b"external");
    assert!(journal.save(b"").is_err() && journal.save(&vec![b'x'; 16_385]).is_err());
    journal.save(&vec![b'x'; 16_384]).unwrap();
    assert_eq!(journal.load().unwrap().unwrap().len(), 16_384);
    assert!(Journal::open(&scratch.0, owner ^ 1).is_err());
    fs::set_permissions(&scratch.0, Permissions::from_mode(0o755)).unwrap();
    assert!(Journal::open(&scratch.0, owner).is_err());
}
