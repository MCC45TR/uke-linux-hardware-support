// SPDX-License-Identifier: MIT
// Preserve the bounded health checks and critical rollback authority.

use std::ffi::{CStr, CString};
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::boot_notice::{self, valid_boot_id, Outcome};
use crate::bus::Bus;
use crate::install_profile::{self, stored::Directory};

use super::device::text;
use super::guard::{LOGIN, MANAGER, PATH as LOGIN_PATH};
use super::health_view::{self, Touch};
use super::policy::Rollback;
use super::policy_store;
use super::record::{digest, Observation};
use super::transaction::release_token;

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Failure {
    Ordinary(String),
    Critical(&'static str),
}

impl Failure {
    fn ordinary(reason: impl Into<String>) -> Self {
        Self::Ordinary(reason.into())
    }

    pub(super) fn reason(&self) -> &str {
        match self {
            Self::Ordinary(reason) => reason,
            Self::Critical(reason) => reason,
        }
    }

    pub(super) fn critical(&self) -> bool {
        matches!(self, Self::Critical(_))
    }
}

pub(super) fn may_fallback(mode: Rollback, critical: bool) -> bool {
    mode == Rollback::Enforced || mode == Rollback::Permissive && critical
}

pub(super) fn adsp_crash_event(subsystem: &str, name: &str, event: &str) -> bool {
    subsystem == "remoteproc" && name == "adsp" && event == "crash"
}

pub(super) fn state_event(name: &str, waiting: bool) -> bool {
    matches!(name, "userdata.state" | "rollback.conf") || waiting && name == "lock"
}

fn sysfs_value(path: &Path) -> Option<String> {
    let value = text(path, 129).ok()?;
    let value = value.strip_suffix('\n').unwrap_or(&value);
    (value.len() <= 128 && !value.contains('\n')).then(|| value.to_owned())
}

fn crash_count(path: &Path) -> Result<Option<u32>, Failure> {
    match path.try_exists() {
        Ok(false) => return Ok(None),
        Err(_) => return Err(Failure::ordinary("Cannot inspect ADSP crash history")),
        Ok(true) => (),
    }
    let value = text(path, 11).map_err(|_| Failure::ordinary("Invalid or unreadable ADSP crash history"))?;
    let digits = value.strip_suffix('\n').filter(|digits| !digits.is_empty() && digits.len() <= 10
        && (digits.len() == 1 || !digits.starts_with('0')) && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or_else(|| Failure::ordinary("Invalid ADSP crash count"))?;
    digits.parse::<u32>().map(Some).map_err(|_| Failure::ordinary("Invalid ADSP crash count"))
}

pub(super) fn platform(root: &Path, latched: &mut bool) -> Result<(), Failure> {
    if *latched {
        return Err(Failure::Critical("critical: ADSP crash observed in this boot"));
    }
    let unavailable = || Failure::ordinary("ADSP remote processor unavailable");
    let mut found = false;
    for processor in fs::read_dir(root.join("sys/class/remoteproc")).map_err(|_| unavailable())? {
        let processor = processor.map_err(|_| unavailable())?.path();
        if sysfs_value(&processor.join("name")).as_deref() != Some("adsp") {
            continue;
        }
        found = true;
        let state = sysfs_value(&processor.join("state")).unwrap_or_default();
        if state == "crashed" {
            *latched = true;
            return Err(Failure::Critical("critical: ADSP remote processor crashed; audio and battery telemetry may be unavailable"));
        }
        if crash_count(&processor.join("crash_count"))?.is_some_and(|count| count > 0) {
            *latched = true;
            return Err(Failure::Critical("critical: ADSP crash recorded before or during health monitoring"));
        }
        if state != "running" {
            return Err(Failure::ordinary(format!("ADSP is not running: {state}")));
        }
    }
    found.then_some(()).ok_or_else(unavailable)
}

pub(super) fn rejection(release: &str, boot: &str, state_hash: &str) -> Option<String> {
    if !release_token(release) || !valid_boot_id(boot) || !digest(state_hash) {
        return None;
    }
    Some(format!("format=1\nkernel={release}\nboot={boot}\nstate_sha256={state_hash}\ncritical=adsp-crashed\n"))
}

fn native_touch(root: &Path, wait: bool) -> Result<bool, Failure> {
    const PENDING: &str = "Native touchscreen input or firmware is not ready";
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut waiting = false;
    loop {
        match health_view::touch(root).map_err(Failure::ordinary)? {
            Touch::Native => {
                if waiting { eprintln!("Native touchscreen readiness recovered during startup polling"); }
                return Ok(true);
            }
            Touch::Legacy if waiting =>
                return Err(Failure::ordinary("Native touchscreen disappeared during startup polling")),
            Touch::Legacy => return Ok(false),
            Touch::Pending if !wait || Instant::now() >= deadline => return Err(Failure::ordinary(PENDING)),
            Touch::Pending => {
                if !waiting { eprintln!("Waiting up to two seconds for native touchscreen readiness"); }
                waiting = true;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn require_units(native: bool, mut active: impl FnMut(&CStr) -> Option<bool>) -> Result<(), Failure> {
    for unit in [c"display-manager.service", c"uke-touchscreen.service", c"uke-adaptive-display.target",
        c"iio-sensor-proxy.service", c"NetworkManager.service"]
    {
        if native && unit == c"uke-touchscreen.service" { continue }
        if active(unit) != Some(true) {
            return Err(Failure::ordinary(format!("Boot health unit is not active: {}", unit.to_string_lossy())));
        }
    }
    Ok(())
}

pub(super) fn check(wait_for_touch: bool, timeout: Duration) -> Result<(), Failure> {
    const SYSTEMD: &CStr = c"org.freedesktop.systemd1";
    let root = Path::new("/");
    platform(root, &mut false)?;
    let native = native_touch(root, wait_for_touch)?;
    let bus = Bus::open(false).ok_or_else(|| Failure::ordinary("Health check requires the system bus"))?;
    require_units(native, |unit| {
        let mut request = bus.request(SYSTEMD, c"/org/freedesktop/systemd1",
            c"org.freedesktop.systemd1.Manager", c"GetUnit")?;
        request.append_string(unit)?;
        let mut reply = bus.send(&request, timeout).filter(|reply| reply.signature_is(c"o"))?;
        let path = CString::new(reply.string_up_to(b'o', 4096)?).ok()?;
        if !reply.at_end() { return None; }
        let value = bus.property(SYSTEMD, &path, c"org.freedesktop.systemd1.Unit", c"ActiveState", b's', timeout)?;
        value.as_str().map(|state| state == "active")
    })?;
    if !health_view::display_healthy(Path::new("/sys/class/drm"), Path::new("/sys/class/backlight/uke-backlight"), || {
        bus.property(LOGIN, LOGIN_PATH, MANAGER, c"LidClosed", b'b', Duration::from_millis(250))
            .and_then(|value| value.as_bool())
    }) {
        return Err(Failure::ordinary("No enabled DRM output or coherent closed-cover panel state"));
    }
    install_profile::check_rtc_if_requested().map_err(|error| Failure::ordinary(error.to_string()))
}

struct Window {
    start: u64,
    last: u64,
    healthy_since: Option<u64>,
}

impl Window {
    fn new(now: u64) -> Self { Self { start: now, last: now, healthy_since: None } }

    fn check_time(&self, now: u64) -> Result<(), Failure> {
        if now < self.last {
            return Err(Failure::ordinary("Trial health clock moved backwards"));
        }
        if now - self.start >= 90_000 {
            return Err(Failure::ordinary("Trial did not sustain 30 seconds of health within 90 seconds"));
        }
        Ok(())
    }

    fn observe(&mut self, now: u64, healthy: bool) -> Result<bool, Failure> {
        self.check_time(now)?;
        if !healthy {
            self.healthy_since = None;
        } else if self.healthy_since.is_none() || now - self.last > 5_000 {
            self.healthy_since = Some(now);
        }
        self.last = now;
        Ok(self.healthy_since.is_some_and(|start| now - start >= 30_000))
    }
}

fn log_text(value: &str) -> String {
    let max = value.floor_char_boundary(512);
    value[..max].chars().map(|c| if c.is_ascii_control() { '?' } else { c }).collect()
}

pub(super) struct Report<'a> {
    pub(super) verdict: &'static str,
    pub(super) kernel: &'a str,
    pub(super) mode: Rollback,
    pub(super) detail: &'a str,
    pub(super) observation: bool,
    pub(super) critical: bool,
}

impl Report<'_> {
    pub(super) fn line(&self) -> String {
        fn quote(value: &str) -> String {
            format!("\"{}\"", log_text(value).replace('\\', "\\\\").replace('"', "\\\""))
        }
        let priority = if self.verdict == "observing" { 6 } else { 4 };
        let observation = if self.observation { "yes" } else { "no" };
        let severity = if self.critical { "critical" } else { "ordinary" };
        format!("<{priority}>UKE_KERNEL_HEALTH schema=1 verdict={} kernel={} rollback=\"{}\" approval=pending observation_only={observation} severity={severity} detail={}\n",
            self.verdict, quote(self.kernel), self.mode.name(), quote(self.detail))
    }
}

pub(super) fn observe(
    release: &str,
    acceptance: bool,
    mut policy: impl FnMut() -> io::Result<Rollback>,
    mut probe: impl FnMut() -> Result<(), Failure>,
    mut clock: impl FnMut() -> Result<u64, Failure>,
    mut pause: impl FnMut(),
    mut emit: impl FnMut(Report<'_>),
) -> Result<bool, Failure> {
    let mut report = |verdict, detail: &str, critical| -> Result<Rollback, Failure> {
        let mode = policy().map_err(|error| Failure::ordinary(error.to_string()))?;
        emit(Report { verdict, kernel: release, mode, detail, observation: !acceptance, critical });
        Ok(mode)
    };
    report("observing", "30 continuous seconds within 90 seconds; approval remains pending", false)?;
    let mut last_failure = String::new();
    let qualified = (|| {
        let mut window = Window::new(clock()?);
        for _ in 0..91 {
            window.check_time(clock()?)?;
            let healthy = match probe() {
                Ok(()) => true,
                Err(failure @ Failure::Critical(_)) => return Err(failure),
                Err(Failure::Ordinary(reason)) => {
                    last_failure = log_text(&reason);
                    false
                }
            };
            if window.observe(clock()?, healthy)? {
                return Ok(());
            }
            pause();
        }
        Err(Failure::ordinary("Trial health clock failed to establish a bounded observation window"))
    })();
    if let Err(failure) = qualified {
        let detail = if failure.critical() || last_failure.is_empty() {
            failure.reason().into()
        } else {
            format!("{}; last failed check: {last_failure}", failure.reason())
        };
        let mode = report("rejected", &detail, failure.critical())?;
        return if acceptance && may_fallback(mode, failure.critical()) { Err(failure) } else { Ok(false) };
    }
    report("healthy-unapproved", "Health window passed; kernel approval and slot selection remain separate", false)?;
    Ok(true)
}

pub(super) fn trial(
    config: &Directory, state: &Directory, current: Observation<'_>, acceptance: bool, notify: bool,
) -> Result<bool, Failure> {
    let observed = observe(current.release, acceptance, || policy_store::read_rollback(config),
        || check(false, Duration::from_secs(1)),
        || crate::monotonic_ns(libc::CLOCK_BOOTTIME).map(|value| value / 1_000_000).map_err(Failure::ordinary),
        || std::thread::sleep(Duration::from_secs(1)),
        |report| {
            eprint!("{}", report.line());
            if notify && report.verdict == "rejected" {
                let outcome = if report.critical { Outcome::Critical }
                    else if report.mode == Rollback::Enforced { Outcome::RollbackPending }
                    else { Outcome::Rejected };
                boot_notice::publish(current.boot, current.release, ['a', 'b'][current.slot.index()], outcome);
            }
        });
    if observed.as_ref().is_err_and(|failure| failure.critical()) && acceptance
        && policy_store::read_rollback(config).map_err(|error| Failure::ordinary(error.to_string()))? != Rollback::Off
    {
        policy_store::record_critical(state, current.release, current.boot)
            .map_err(|error| Failure::ordinary(error.to_string()))?;
    }
    observed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::cell::Cell;

    #[test]
    fn checks_all_service_units_and_skips_legacy_touch_only_for_admitted_native_touch() {
        let mut legacy = Vec::new();
        require_units(false, |unit| { legacy.push(unit.to_owned()); Some(true) }).unwrap();
        let mut native = Vec::new();
        require_units(true, |unit| { native.push(unit.to_owned()); Some(true) }).unwrap();
        assert_eq!(legacy.len(), 5);
        assert_eq!(native.len(), 4);
        assert!(legacy.iter().any(|unit| unit.as_c_str() == c"uke-touchscreen.service"));
        assert!(!native.iter().any(|unit| unit.as_c_str() == c"uke-touchscreen.service"));
        assert!(require_units(true, |unit| (unit != c"NetworkManager.service").then_some(true)).is_err());
    }

    #[test]
    fn never_counts_a_sampling_gap_or_failure_as_continuous_health() {
        let mut window = Window::new(10_000);
        for step in 0..=6 {
            assert!(!window.observe(10_000 + step * 4_000, true).unwrap());
        }
        assert!(!window.observe(40_000, true).unwrap());
        assert!(!window.observe(41_000, false).unwrap());
        for step in 0..6 {
            assert!(!window.observe(42_000 + step * 5_000, true).unwrap());
        }
        assert!(window.observe(72_000, true).unwrap());
        assert!(window.observe(71_999, true).is_err());
        assert!(window.observe(100_000, true).is_err());
    }

    #[test]
    fn distinguishes_unavailable_adsp_from_a_latched_crash() {
        let scratch = Scratch::new();
        let adsp = scratch.0.join("sys/class/remoteproc/remoteproc1");
        fs::create_dir_all(&adsp).unwrap();
        fs::write(adsp.join("name"), "adsp\n").unwrap();
        fs::write(adsp.join("state"), "running\n").unwrap();
        let mut latched = false;
        assert_eq!(platform(&scratch.0, &mut latched), Ok(()));
        fs::write(adsp.join("crash_count"), "01\n").unwrap();
        assert!(matches!(platform(&scratch.0, &mut latched), Err(Failure::Ordinary(_))));
        assert!(!latched);
        fs::write(adsp.join("crash_count"), "1\n").unwrap();
        assert!(matches!(platform(&scratch.0, &mut latched), Err(Failure::Critical(_))));
        fs::write(adsp.join("crash_count"), "0\n").unwrap();
        assert!(platform(&scratch.0, &mut latched).unwrap_err().critical());
        assert!(adsp_crash_event("remoteproc", "adsp", "crash"));
        assert!(!adsp_crash_event("remoteproc", "cdsp", "crash"));
        assert!(state_event("lock", true) && !state_event("lock", false));
    }

    #[test]
    fn rereads_policy_and_keeps_observation_only_failures_without_authority() {
        let time = Cell::new(0);
        for (acceptance, mode, expected) in [
            (false, Rollback::Enforced, Ok(false)),
            (true, Rollback::Off, Ok(false)),
            (true, Rollback::Permissive, Err(Failure::Critical("bad\n\"crash\""))),
        ] {
            let mut log = Vec::new();
            let rollback = Cell::new(Rollback::Enforced);
            let result = observe("7.3.6-48-unstable", acceptance, || Ok(rollback.get()),
                || { rollback.set(mode); Err(Failure::Critical("bad\n\"crash\"")) },
                || Ok(time.get()), || time.set(time.get() + 1_000), |report| log.push(report.line()));
            assert_eq!(result, expected);
            assert!(log[0].starts_with("<6>UKE_KERNEL_HEALTH schema=1 verdict=observing"));
            assert!(log[1].contains(&format!("rollback=\"{}\"", mode.name())));
            assert!(log[1].ends_with("severity=critical detail=\"bad?\\\"crash\\\"\"\n"));
        }
    }
}
