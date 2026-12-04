// SPDX-License-Identifier: MIT
// Demand-driven Adreno counter reads and retained Plasma sensor units.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MAX_COUNTER_BYTES: usize = 128;

fn decimal(bytes: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(bytes).ok()?.trim_matches([' ', '\t', '\r', '\n']);
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn read_counter(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let mut buffer = [0; MAX_COUNTER_BYTES + 1];
    let mut length = 0;
    while length < buffer.len() {
        match file.read(&mut buffer[length..]) {
            Ok(0) => return decimal(&buffer[..length]),
            Ok(count) => length += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
            Err(_) => return None,
        }
    }
    None
}

#[derive(Default)]
struct Activity {
    previous: Option<(u64, u64)>,
}

impl Activity {
    fn sample(&mut self, counter: u64, timestamp: u64) -> Option<f64> {
        let (previous, before) = self.previous.replace((counter, timestamp))?;
        let elapsed = timestamp.checked_sub(before).filter(|value| *value != 0)?;
        let work = counter.checked_sub(previous)?;
        Some((100.0 * work as f64 / elapsed as f64).clamp(0.0, 100.0))
    }
}

struct Device {
    engine_counter: PathBuf,
    frequency_counter: PathBuf,
    activity: Activity,
}

impl Device {
    fn activity(&mut self, subscribed: bool, monotonic_ns: u64) -> Option<f64> {
        if subscribed {
            if let Some(counter) = read_counter(&self.engine_counter) {
                return self.activity.sample(counter, monotonic_ns);
            }
        }
        self.activity.previous = None;
        None
    }

    fn frequency(&self, subscribed: bool) -> Option<f64> {
        if !subscribed {
            return None;
        }
        read_counter(&self.frequency_counter).map(|hz| hz as f64 / 1_000_000.0)
    }
}

fn devices(root: &Path) -> io::Result<Vec<Device>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        let driver = path.join("device/driver").canonicalize().ok();
        if driver.as_deref().and_then(Path::file_name).is_some_and(|name| name == "adreno")
            && path.join("gpu_engine_ns").exists()
        {
            paths.push(path);
        }
    }
    paths.sort_unstable();
    Ok(paths.into_iter().map(|path| Device {
        engine_counter: path.join("gpu_engine_ns"),
        frequency_counter: path.join("cur_freq"),
        activity: Activity::default(),
    }).collect())
}

pub struct Provider {
    devices: Vec<Device>,
    clock: Instant,
}

impl Provider {
    pub fn discover(root: &Path) -> io::Result<Self> {
        let clock = Instant::now();
        let devices = match devices(root) {
            Ok(devices) => devices,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { devices, clock })
    }

    pub fn count(&self) -> usize {
        self.devices.len()
    }

    pub fn sample(&mut self, index: usize, activity: bool, frequency: bool) -> (Option<f64>, Option<f64>) {
        let Some(device) = self.devices.get_mut(index) else { return (None, None); };
        let elapsed = self.clock.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64;
        (device.activity(activity, elapsed), device.frequency(frequency))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_decimal_bounds_and_resets_the_sampling_baseline() {
        assert_eq!(decimal(b" 123\n"), Some(123));
        assert_eq!(decimal(b"18446744073709551615"), Some(u64::MAX));
        for malformed in ["", " \n", "-1", "+1", "12 ns", "18446744073709551616", "1 2", "2\u{b}"] {
            assert_eq!(decimal(malformed.as_bytes()), None);
        }
        let mut rate = Activity::default();
        for (counter, timestamp, result) in [
            (100, 1000, None), (150, 1100, Some(50.0)), (150, 1200, Some(0.0)),
            (400, 1300, Some(100.0)), (1, 1400, None), (11, 1500, Some(10.0)),
            (12, 1500, None), (13, 1505, Some(20.0)),
        ] {
            assert_eq!(rate.sample(counter, timestamp), result);
        }
        rate.previous = None;
        assert_eq!(rate.sample(100, 2000), None);
    }

    #[test]
    fn discovers_the_driver_and_reads_only_bounded_subscribed_sensors() {
        use std::os::unix::fs::symlink;
        use std::time::{SystemTime, UNIX_EPOCH};

        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("uke-adreno-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let cleanup = Cleanup(root);
        let sys = cleanup.0.join("devfreq");
        let driver = cleanup.0.join("adreno");
        let device = sys.join("gpu");
        fs::create_dir(&driver).unwrap();
        fs::create_dir_all(device.join("device")).unwrap();
        fs::create_dir_all(sys.join("foreign")).unwrap();
        symlink(driver, device.join("device/driver")).unwrap();
        fs::write(device.join("gpu_engine_ns"), b"42\n").unwrap();
        fs::write(device.join("cur_freq"), b"800000000\n").unwrap();
        fs::write(sys.join("foreign/gpu_engine_ns"), b"1\n").unwrap();
        let mut provider = Provider::discover(&sys).unwrap();
        assert_eq!(provider.count(), 1);
        assert_eq!(provider.sample(0, false, true), (None, Some(800.0)));
        assert_eq!(provider.sample(0, true, false), (None, None));
        assert_eq!(provider.sample(0, true, false), (Some(0.0), None));
        fs::write(device.join("gpu_engine_ns"), [b'1'; 129]).unwrap();
        assert_eq!(provider.sample(0, true, false), (None, None));
        fs::write(device.join("gpu_engine_ns"), b"50\n").unwrap();
        assert_eq!(provider.sample(0, true, false), (None, None));
        assert_eq!(provider.sample(1, true, true), (None, None));
        if Path::new("/sys/class/net/lo/mtu").exists() {
            assert!(read_counter(Path::new("/sys/class/net/lo/mtu")).is_some());
        }
    }
}
