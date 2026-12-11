// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::battery_collector::Epoch;
use crate::battery_provider::verified_provider;
use crate::offline_boot::trim_ascii_space;

use super::policy::{valid_full_seconds, Observation};
use super::{ChargeLimits, ChargeSource, Snapshot, SourceStamp};

fn read(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let Ok(file) = File::open(path) else { return Ok(Vec::new()); };
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("input_size_limit"));
    }
    Ok(bytes)
}

fn number(path: &Path) -> io::Result<Option<i32>> {
    let bytes = read(path, 64)?;
    Ok(std::str::from_utf8(trim_ascii_space(&bytes)).ok()
        .filter(|text| !text.starts_with('+')).and_then(|text| text.parse().ok()))
}

// Estimates such as time to full report ENODATA while the gauge has none; that
// leaves only the estimate unknown instead of the whole sample.
fn optional(path: &Path) -> Option<i32> {
    number(path).ok().flatten()
}

fn epoch(path: &Path) -> io::Result<Option<Epoch>> {
    Ok(Epoch::parse(&read(path, 512)?).filter(|epoch| {
        epoch.up && epoch.instance != 0 && !epoch.desynced && !epoch.suspended && !epoch.removing
    }))
}

pub(super) fn sample(root: &Path) -> io::Result<Snapshot> {
    let battery = root.join("class/power_supply/qcom-battmgr-bat");
    let usb = root.join("class/power_supply/qcom-battmgr-usb");
    let Some(provider) = verified_provider(&battery, root) else { return Ok(Snapshot::default()); };
    if verified_provider(&usb, root).as_ref() != Some(&provider) {
        return Ok(Snapshot::default());
    }
    let state = provider.join("uke_battmgr_state");
    let Some(first) = epoch(&state)? else { return Ok(Snapshot::default()); };
    let mut readings = Observation {
        percent: number(&battery.join("capacity"))?, present: number(&battery.join("present"))?,
        online: number(&usb.join("online"))?,
        status: trim_ascii_space(&read(&battery.join("status"), 64)?).to_vec(),
        health: trim_ascii_space(&read(&battery.join("health"), 64)?).to_vec(),
        power_uw: optional(&battery.join("power_now")),
        ..Observation::default()
    };
    if readings.power_uw.is_none() {
        readings.voltage_uv = optional(&battery.join("voltage_now"));
        readings.current_ua = optional(&battery.join("current_now"));
    }
    readings.temperature_decic = optional(&battery.join("temp"));
    readings.full_seconds = optional(&battery.join("time_to_full_avg")).filter(|seconds| valid_full_seconds(*seconds));
    if readings.full_seconds.is_none() {
        readings.charge_full_uah = optional(&battery.join("charge_full"));
        readings.voltage_uv = readings.voltage_uv.or_else(|| optional(&battery.join("voltage_now")));
    }
    if epoch(&state)? != Some(first) || verified_provider(&battery, root).as_ref() != Some(&provider)
        || verified_provider(&usb, root).as_ref() != Some(&provider)
    {
        return Ok(Snapshot::default());
    }
    Ok(Snapshot { stamp: first.into(), ..readings.snapshot() })
}

pub(super) fn details(root: &Path, stamp: SourceStamp) -> io::Result<Snapshot> {
    let battery = root.join("class/power_supply/qcom-battmgr-bat");
    let usb = root.join("class/power_supply/qcom-battmgr-usb");
    let Some(provider) = verified_provider(&battery, root) else { return Ok(Snapshot::default()); };
    let state = provider.join("uke_battmgr_state");
    let Some(first) = epoch(&state)? else { return Ok(Snapshot::default()); };
    if SourceStamp::from(first) != stamp || verified_provider(&usb, root).as_ref() != Some(&provider) {
        return Ok(Snapshot::default());
    }
    let standard = read(&usb.join("usb_type"), 256).ok().and_then(|text| ChargeSource::from_usb_type(&text));
    let percent = |name| optional(&battery.join(name)).filter(|value| (1..=100).contains(value)).map(|value| value as u8);
    let lower = percent("charge_control_start_threshold");
    let upper = percent("charge_control_end_threshold");
    let limits = if let Some((lower, upper)) = read(&provider.join("uke_charge_settings"), 256).ok()
        .and_then(|text| crate::charge_backend::offline_charge_limits(&text, first))
    {
        ChargeLimits { lower: Some(lower), upper: Some(upper) }
    } else if !matches!((lower, upper), (Some(lower), Some(upper)) if lower >= upper) {
        ChargeLimits { lower, upper }
    } else {
        ChargeLimits::default()
    };
    let source = if matches!(standard, None | Some(ChargeSource::Dcp)) {
        read(&provider.join("uke_charge_protocols"), 256).ok()
            .and_then(|text| crate::charge_backend::offline_charge_source(&text, first))
            .and_then(|name| ChargeSource::from_usb_type(name.as_bytes())).or(standard)
    } else {
        standard
    };
    if epoch(&state)? != Some(first) || verified_provider(&battery, root).as_ref() != Some(&provider)
        || verified_provider(&usb, root).as_ref() != Some(&provider)
    {
        return Ok(Snapshot::default());
    }
    Ok(Snapshot { stamp, source, limits, ..Snapshot::default() })
}

#[repr(C)]
struct Wire {
    flags: [u8; 8],
    percent: i32,
    source: u8,
    limit_lower: u8,
    limit_upper: u8,
    reserved: u8,
    power_uw: i64,
    temperature_decic: i64,
    full_seconds: i64,
    stamp: SourceStamp,
    status: [u8; 32],
    health: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<Wire>() < 4096);

impl Wire {
    fn empty() -> Self {
        Self {
            flags: [0; 8], percent: 0, source: 0, limit_lower: 0, limit_upper: 0, reserved: 0,
            power_uw: 0, temperature_decic: 0, full_seconds: 0, stamp: SourceStamp::default(),
            status: [0; 32], health: [0; 32],
        }
    }

    fn from_sample(sample: Snapshot) -> Option<Self> {
        let mut wire = Self::empty();
        if sample.status.len() >= wire.status.len() || sample.health.len() >= wire.health.len() {
            return None;
        }
        wire.flags = [sample.valid.into(), sample.input_known.into(), sample.online.into(), sample.power_estimated.into(),
            sample.power_uw.is_some().into(), sample.temperature_decic.is_some().into(), sample.full_seconds.is_some().into(), 0];
        wire.percent = sample.percent;
        wire.power_uw = sample.power_uw.unwrap_or_default();
        wire.temperature_decic = sample.temperature_decic.unwrap_or_default();
        wire.full_seconds = sample.full_seconds.unwrap_or_default();
        wire.stamp = sample.stamp;
        wire.source = sample.source.map_or(0, |source| source as u8);
        wire.limit_lower = sample.limits.lower.unwrap_or(0);
        wire.limit_upper = sample.limits.upper.unwrap_or(0);
        wire.status[..sample.status.len()].copy_from_slice(&sample.status);
        wire.health[..sample.health.len()].copy_from_slice(&sample.health);
        Some(wire)
    }

    fn snapshot(self) -> Snapshot {
        let text = |bytes: &[u8]| bytes.split(|byte| *byte == 0).next().unwrap_or_default().to_vec();
        Snapshot {
            valid: self.flags[0] != 0, input_known: self.flags[1] != 0, online: self.flags[2] != 0,
            power_estimated: self.flags[3] != 0, percent: self.percent, status: text(&self.status), health: text(&self.health),
            power_uw: (self.flags[4] != 0).then_some(self.power_uw),
            temperature_decic: (self.flags[5] != 0).then_some(self.temperature_decic),
            full_seconds: (self.flags[6] != 0).then_some(self.full_seconds),
            stamp: self.stamp,
            source: ChargeSource::from_id(self.source),
            limits: ChargeLimits {
                lower: (self.limit_lower != 0).then_some(self.limit_lower),
                upper: (self.limit_upper != 0).then_some(self.limit_upper),
            },
        }
    }
}

struct Child {
    pid: libc::pid_t,
    pipe: Option<OwnedFd>,
    deadline: Instant,
    reported: bool,
}

impl Child {
    fn start(now: Instant, produce: impl FnOnce() -> io::Result<Snapshot>) -> io::Result<Self> {
        let mut pipe = [0; 2];
        if unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let read = unsafe { OwnedFd::from_raw_fd(pipe[0]) };
        let write = unsafe { OwnedFd::from_raw_fd(pipe[1]) };
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            drop(read);
            let result = produce().ok().and_then(Wire::from_sample);
            let status = match result {
                Some(wire) => {
                    let size = std::mem::size_of::<Wire>();
                    let written = unsafe { libc::write(write.as_raw_fd(), std::ptr::from_ref(&wire).cast(), size) };
                    i32::from(written != size as libc::ssize_t)
                }
                None => 1,
            };
            unsafe { libc::_exit(status) };
        }
        if pid < 0 {
            return Err(io::Error::last_os_error());
        }
        drop(write);
        Ok(Self { pid, pipe: Some(read), deadline: now + Duration::from_secs(2), reported: false })
    }

    fn stop(&self) {
        unsafe { libc::kill(self.pid, libc::SIGKILL); }
    }

    fn result(&mut self, now: Instant) -> Option<Snapshot> {
        let pipe = self.pipe.as_ref()?;
        let mut wire = Wire::empty();
        let size = std::mem::size_of::<Wire>();
        let read = unsafe { libc::read(pipe.as_raw_fd(), std::ptr::from_mut(&mut wire).cast(), size) };
        let sample = if read == size as libc::ssize_t {
            wire.snapshot()
        } else {
            let try_again = read < 0 && matches!(
                io::Error::last_os_error().raw_os_error(), Some(libc::EINTR | libc::EAGAIN)
            );
            if try_again && now < self.deadline {
                return None;
            }
            self.stop();
            Snapshot::default()
        };
        self.reported = true;
        self.pipe = None;
        Some(sample)
    }

    fn reaped(&self) -> bool {
        let observed = unsafe { libc::waitpid(self.pid, std::ptr::null_mut(), libc::WNOHANG) };
        observed == self.pid || (observed < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD))
    }
}

pub(super) struct Sampler {
    child: Option<Child>,
    next: Instant,
}

impl Sampler {
    pub(super) fn new(now: Instant) -> Self { Self { child: None, next: now } }

    pub(super) fn descriptor(&self) -> Option<libc::c_int> {
        self.child.as_ref()?.pipe.as_ref().map(AsRawFd::as_raw_fd)
    }

    pub(super) fn update(&mut self, now: Instant, produce: impl FnOnce() -> io::Result<Snapshot>) -> Option<Snapshot> {
        self.update_when(now, true, produce)
    }

    pub(super) fn update_when(&mut self, now: Instant, enabled: bool, produce: impl FnOnce() -> io::Result<Snapshot>) -> Option<Snapshot> {
        if enabled && self.child.is_none() && now >= self.next {
            self.next = now + Duration::from_secs(3);
            let Ok(child) = Child::start(now, produce) else { return Some(Snapshot::default()); };
            self.child = Some(child);
        }
        let child = self.child.as_mut()?;
        let sample = child.result(now);
        if child.reaped() {
            let reported = child.reported;
            self.child = None;
            if !reported {
                return Some(Snapshot::default());
            }
        }
        sample
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        if let Some(child) = &self.child {
            child.stop();
            child.reaped();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery_model::checkpoint::tests::Scratch;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn admits_only_a_stable_bound_provider_and_qualified_sample_values() {
        let scratch = Scratch::new();
        let root = scratch.0.join("sys");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let provider = root.join("devices/power");
        let battery = root.join("class/power_supply/qcom-battmgr-bat");
        let usb = root.join("class/power_supply/qcom-battmgr-usb");
        for path in [&driver, &provider, &battery, &usb] { fs::create_dir_all(path).unwrap(); }
        symlink(driver, provider.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        let state = provider.join("uke_battmgr_state");
        fs::write(&state, b"1 1 2 3 1 0 0 0 0 0 1 4\n").unwrap();
        for (name, value) in [
            ("capacity", " 80 \n"), ("present", "1"), ("status", "Charging\n"),
            ("health", "Good\n"), ("voltage_now", "8000000"), ("current_now", "500000"),
            ("time_to_full_avg", "600"),
        ] {
            fs::write(battery.join(name), value).unwrap();
        }
        fs::write(usb.join("online"), "1").unwrap();
        let current = sample(&root).unwrap();
        assert!(current.valid && current.online && current.power_estimated);
        assert_eq!(current.percent, 80);
        assert_eq!(current.power_uw, Some(4_000_000));
        assert_eq!(current.full_seconds, Some(600));
        fs::write(&state, b"1 1 2 3 1 0 1 0 0 0 1 4\n").unwrap();
        assert_eq!(sample(&root).unwrap(), Snapshot::default());
    }

    #[test]
    fn keeps_the_sample_valid_when_an_estimate_cannot_be_read() {
        let scratch = Scratch::new();
        let root = scratch.0.join("sys");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let provider = root.join("devices/power");
        let battery = root.join("class/power_supply/qcom-battmgr-bat");
        let usb = root.join("class/power_supply/qcom-battmgr-usb");
        for path in [&driver, &provider, &battery, &usb] { fs::create_dir_all(path).unwrap(); }
        symlink(driver, provider.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        fs::write(provider.join("uke_battmgr_state"), b"1 1 2 3 1 0 0 0 0 0 1 4\n").unwrap();
        for (name, value) in [
            ("capacity", "100\n"), ("present", "1"), ("status", "Charging\n"),
            ("health", "Good\n"), ("power_now", "2292090"), ("temp", "320"),
        ] {
            fs::write(battery.join(name), value).unwrap();
        }
        // A full pack reports ENODATA for time_to_full_avg; a directory gives the same read error.
        fs::create_dir(battery.join("time_to_full_avg")).unwrap();
        fs::write(usb.join("online"), "1").unwrap();
        let current = sample(&root).unwrap();
        assert!(current.valid && current.online);
        assert_eq!(current.percent, 100);
        assert_eq!(current.power_uw, Some(2_292_090));
        assert_eq!(current.full_seconds, None);
    }

    #[test]
    fn reads_the_capacity_and_voltage_for_an_estimate_when_time_to_full_is_missing() {
        let scratch = Scratch::new();
        let root = scratch.0.join("sys");
        let driver = root.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply");
        let provider = root.join("devices/power");
        let battery = root.join("class/power_supply/qcom-battmgr-bat");
        let usb = root.join("class/power_supply/qcom-battmgr-usb");
        for path in [&driver, &provider, &battery, &usb] { fs::create_dir_all(path).unwrap(); }
        symlink(driver, provider.join("driver")).unwrap();
        symlink(&provider, battery.join("device")).unwrap();
        symlink(&provider, usb.join("device")).unwrap();
        fs::write(provider.join("uke_battmgr_state"), b"1 1 2 3 1 0 0 0 0 0 1 4\n").unwrap();
        for (name, value) in [
            ("capacity", "84\n"), ("present", "1"), ("status", "Charging\n"), ("health", "Good\n"),
            ("power_now", "7786130"), ("voltage_now", "4292791"), ("charge_full", "8240000"),
        ] {
            fs::write(battery.join(name), value).unwrap();
        }
        fs::create_dir(battery.join("time_to_full_avg")).unwrap();
        fs::write(usb.join("online"), "1").unwrap();
        let current = sample(&root).unwrap();
        assert!(current.valid && current.online);
        assert_eq!(current.power_uw, Some(7_786_130));
        assert_eq!(current.full_seconds, Some(2616));
        fs::remove_dir(battery.join("time_to_full_avg")).unwrap();
        fs::write(battery.join("time_to_full_avg"), "-1\n").unwrap();
        assert_eq!(sample(&root).unwrap().full_seconds, Some(2616));

        fs::write(usb.join("usb_type"), "Unknown SDP PD [PD_PPS]\n").unwrap();
        fs::write(battery.join("charge_control_start_threshold"), "70\n").unwrap();
        fs::write(battery.join("charge_control_end_threshold"), "90\n").unwrap();
        let extra = details(&root, current.stamp).unwrap();
        assert_eq!(extra.limits, ChargeLimits { lower: Some(70), upper: Some(90) });
        assert_eq!(extra.source, Some(ChargeSource::Pps));
        assert_eq!(Wire::from_sample(extra.clone()).unwrap().snapshot(), extra);
        assert_eq!(details(&root, SourceStamp::default()).unwrap(), Snapshot::default());
    }

    #[test]
    fn retains_a_single_bounded_sampler_until_the_child_is_reaped() {
        let now = Instant::now();
        let mut sampler = Sampler::new(now);
        let first = sampler.update(now, || {
            // Wait for the parent to exercise the existing deadline.
            loop { unsafe { libc::pause(); } }
        });
        assert!(first.is_none() && sampler.descriptor().is_some());
        assert_eq!(sampler.update(now + Duration::from_secs(2), || unreachable!()), Some(Snapshot::default()));
        assert!(sampler.descriptor().is_none());
        for _ in 0..50 {
            assert!(sampler.update(now + Duration::from_millis(2500), || unreachable!()).is_none());
            if sampler.child.is_none() { return; }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("sampler child was not reaped after the deadline");
    }
}
