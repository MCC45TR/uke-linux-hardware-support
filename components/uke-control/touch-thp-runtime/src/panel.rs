// SPDX-License-Identifier: GPL-3.0-or-later
// O82 reset notification and recovery admission from the legacy NT36532 daemon.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::uapi::compatible;

const RESET_STATE: &str = "touch_reset_state";
const PANEL_COMPATIBLE: &[u8] = b"xiaomi,o82-42-02-0b";
const RETRY_LIMIT: u8 = 3;
const RETRY_DELAY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct State {
    pub generation: u64,
    pub ready: bool,
}

fn invalid_state() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid O82 panel reset state")
}

fn parse(bytes: &[u8]) -> io::Result<State> {
    let separator = bytes.iter().position(|&byte| byte == b' ').ok_or_else(invalid_state)?;
    let generation = &bytes[..separator];
    let ready = &bytes[separator + 1..];
    if generation.is_empty() || generation.len() > 20 || !generation.iter().all(u8::is_ascii_digit) {
        return Err(invalid_state());
    }
    let generation = std::str::from_utf8(generation).ok()
        .and_then(|digits| digits.parse::<u64>().ok())
        .filter(|value| *value <= u64::MAX / 2)
        .ok_or_else(invalid_state)?;
    let ready = match ready {
        b"0\n" => false,
        b"1\n" => true,
        _ => return Err(invalid_state()),
    };
    Ok(State { generation, ready })
}

pub fn find_provider(root: &Path) -> io::Result<Option<PathBuf>> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut selected = None;
    for entry in entries {
        let path = entry?.path();
        let state = path.join(RESET_STATE);
        if state.try_exists()? && compatible(&path.join("of_node/compatible"), PANEL_COMPATIBLE) {
            if selected.is_some() {
                return Err(io::Error::other("Ambiguous O82 panel reset provider"));
            }
            selected = Some(state);
        }
    }
    Ok(selected)
}

pub struct Panel(File);

impl Panel {
    pub fn open(path: &Path) -> io::Result<Self> {
        File::open(path).map(Self)
    }

    pub fn file(&self) -> &File {
        &self.0
    }

    pub fn state(&self) -> io::Result<State> {
        let mut bytes = [0; 64];
        let size = loop {
            match self.0.read_at(&mut bytes, 0) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => break result?,
            }
        };
        if size == 0 || size == bytes.len() {
            return Err(io::Error::other("O82 panel event read failed"));
        }
        parse(&bytes[..size])
    }

    pub fn guard(&self, expected: State) -> Result<Guard<'_>, TransferError> {
        let guard = Guard { panel: self, expected };
        guard.check()?;
        Ok(guard)
    }
}

#[derive(Debug)]
pub enum TransferError {
    Changed,
    Io(io::Error),
}

impl From<io::Error> for TransferError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for TransferError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed => formatter.write_str("Panel reset changed during touch initialization"),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for TransferError {}

pub struct Guard<'a> {
    panel: &'a Panel,
    expected: State,
}

impl Guard<'_> {
    pub fn check(&self) -> Result<(), TransferError> {
        if !self.expected.ready || self.panel.state()? != self.expected {
            return Err(TransferError::Changed);
        }
        Ok(())
    }

    /// Admission is rechecked immediately before a single SPI transfer.
    pub fn transfer<T>(&self, operation: impl FnOnce() -> io::Result<T>) -> Result<T, TransferError> {
        self.check()?;
        Ok(operation()?)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchdogFault {
    Reset,
    IdleReset,
}

pub struct Recovery {
    admitted: State,
    generation: u64,
    failures: u8,
    next_attempt: Option<Instant>,
    watchdog: Option<WatchdogFault>,
}

#[derive(Debug)]
pub enum Outcome {
    Ready,
    Recovered { generation: u64, watchdog: Option<WatchdogFault> },
    Waiting { retry: Option<Duration>, failure: Option<io::Error> },
}

pub trait RecoveryOps {
    fn release_contacts(&mut self) -> io::Result<()>;
    fn reset_tracker(&mut self);
    fn drain_interrupts(&mut self) -> io::Result<()>;
    fn reload(&mut self, guard: &Guard<'_>, idle: bool) -> Result<(), TransferError>;
}

impl Recovery {
    pub fn new(admitted: State) -> Self {
        Self { generation: admitted.generation, admitted, failures: 0, next_attempt: None, watchdog: None }
    }

    pub fn admitted(&self) -> State {
        self.admitted
    }

    pub fn watchdog(&mut self, fault: WatchdogFault) {
        self.watchdog = Some(fault);
        self.failures = 0;
        self.next_attempt = None;
    }

    pub fn step(&mut self, panel: &Panel, operations: &mut impl RecoveryOps, now: Instant) -> io::Result<Outcome> {
        let observed = panel.state()?;
        if observed.ready && observed == self.admitted && self.watchdog.is_none() {
            return Ok(Outcome::Ready);
        }
        operations.release_contacts()?;
        if observed.generation != self.generation {
            self.generation = observed.generation;
            self.failures = 0;
            self.next_attempt = None;
            self.watchdog = None;
            operations.reset_tracker();
        }
        operations.drain_interrupts()?;
        if !observed.ready || (observed.generation == self.admitted.generation && self.watchdog.is_none())
            || self.failures >= RETRY_LIMIT
        {
            return Ok(Outcome::Waiting { retry: None, failure: None });
        }
        if let Some(until) = self.next_attempt.filter(|until| *until > now) {
            return Ok(Outcome::Waiting { retry: Some(until.duration_since(now)), failure: None });
        }
        let reload = (|| -> Result<(), TransferError> {
            let guard = panel.guard(observed)?;
            operations.reload(&guard, self.watchdog == Some(WatchdogFault::IdleReset))?;
            guard.check()?;
            operations.drain_interrupts()?;
            Ok(())
        })();
        match reload {
            Ok(()) => {
                self.admitted = observed;
                self.failures = 0;
                self.next_attempt = None;
                Ok(Outcome::Recovered { generation: observed.generation, watchdog: self.watchdog.take() })
            }
            Err(TransferError::Changed) => Ok(Outcome::Waiting { retry: None, failure: None }),
            Err(TransferError::Io(error)) => {
                self.failures += 1;
                self.next_attempt = Some(now + RETRY_DELAY);
                if self.watchdog.is_some() && self.failures >= RETRY_LIMIT {
                    return Err(io::Error::other(format!(
                        "Touch firmware watchdog recovery exhausted; restarting service: {error}"
                    )));
                }
                let retry = (self.failures < RETRY_LIMIT).then_some(RETRY_DELAY);
                Ok(Outcome::Waiting { retry, failure: Some(error) })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
            let path = std::env::temp_dir().join(format!("uke-panel-{}-{time}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn attach(&self, name: &str, ready: bool) -> PathBuf {
            let root = self.0.join(name);
            fs::create_dir_all(root.join("of_node")).unwrap();
            let state = root.join(RESET_STATE);
            fs::write(root.join("of_node/compatible"), b"xiaomi,o82-42-02-0b\0").unwrap();
            fs::write(&state, if ready { b"7 1\n" } else { b"7 0\n" }).unwrap();
            state
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn respects_the_exact_provider_and_reads_without_moving_its_offset() {
        let fixture = Fixture::new();
        assert_eq!(find_provider(&fixture.0).unwrap(), None);
        let state = fixture.attach("primary", true);
        assert_eq!(find_provider(&fixture.0).unwrap(), Some(state.clone()));
        let panel = Panel::open(&state).unwrap();
        let mut descriptor = panel.file();
        descriptor.seek(SeekFrom::Start(1)).unwrap();
        assert_eq!(panel.state().unwrap(), State { generation: 7, ready: true });
        assert_eq!(descriptor.stream_position().unwrap(), 1);
        for malformed in [b"-1 1\n".as_slice(), b"7 2\n", b"18446744073709551615 1\n", b"7 1\nextra", b""] {
            fs::write(&state, malformed).unwrap();
            assert!(panel.state().is_err());
        }
        let other = fixture.attach("also-fitted", false);
        assert!(find_provider(&fixture.0).is_err());
        fs::write(other.parent().unwrap().join("of_node/compatible"), b"xiaomi,other\0").unwrap();
        assert_eq!(find_provider(&fixture.0).unwrap(), Some(state));
    }

    struct Operations<'a> {
        file: &'a Path,
        events: Vec<&'static str>,
        reset_during_load: bool,
        refuse_load: bool,
    }

    impl RecoveryOps for Operations<'_> {
        fn release_contacts(&mut self) -> io::Result<()> { self.events.push("release"); Ok(()) }
        fn reset_tracker(&mut self) { self.events.push("reset"); }
        fn drain_interrupts(&mut self) -> io::Result<()> { self.events.push("drain"); Ok(()) }
        fn reload(&mut self, guard: &Guard<'_>, idle: bool) -> Result<(), TransferError> {
            self.events.push(if idle { "idle-load" } else { "load" });
            if self.reset_during_load {
                fs::write(self.file, "9 0\n")?;
            }
            guard.transfer(|| {
                if self.refuse_load { return Err(io::Error::other("injected loader failure")); }
                self.events.push("transfer");
                Ok(())
            })
        }
    }

    #[test]
    fn gates_panel_and_watchdog_recovery_and_limits_failed_transfers() {
        let fixture = Fixture::new();
        let path = fixture.attach("primary", true);
        let panel = Panel::open(&path).unwrap();
        let mut recovery = Recovery::new(panel.state().unwrap());
        let mut operations = Operations { file: &path, events: Vec::new(), reset_during_load: false, refuse_load: false };
        let now = Instant::now();
        assert!(matches!(recovery.step(&panel, &mut operations, now).unwrap(), Outcome::Ready));
        assert!(operations.events.is_empty());
        fs::write(&path, "7 0\n").unwrap();
        assert!(matches!(recovery.step(&panel, &mut operations, now).unwrap(), Outcome::Waiting { retry: None, .. }));
        assert_eq!(operations.events, ["release", "drain"]);
        operations.events.clear();
        fs::write(&path, "8 1\n").unwrap();
        operations.reset_during_load = true;
        assert!(matches!(recovery.step(&panel, &mut operations, now).unwrap(), Outcome::Waiting { retry: None, failure: None }));
        assert_eq!(operations.events, ["release", "reset", "drain", "load"]);
        assert_eq!(recovery.admitted().generation, 7);
        operations.events.clear();
        operations.reset_during_load = false;
        fs::write(&path, "9 1\n").unwrap();
        assert!(matches!(recovery.step(&panel, &mut operations, now).unwrap(), Outcome::Recovered { generation: 9, watchdog: None }));
        assert_eq!(operations.events, ["release", "reset", "drain", "load", "transfer", "drain"]);

        recovery.watchdog(WatchdogFault::IdleReset);
        operations.events.clear();
        fs::write(&path, "9 0\n").unwrap();
        assert!(matches!(recovery.step(&panel, &mut operations, now).unwrap(), Outcome::Waiting { retry: None, .. }));
        assert_eq!(operations.events, ["release", "drain"]);
        operations.events.clear();
        fs::write(&path, "9 1\n").unwrap();
        assert!(matches!(
            recovery.step(&panel, &mut operations, now).unwrap(),
            Outcome::Recovered { generation: 9, watchdog: Some(WatchdogFault::IdleReset) }
        ));
        assert!(operations.events.contains(&"idle-load"));

        recovery.watchdog(WatchdogFault::Reset);
        operations.refuse_load = true;
        for (offset, failure) in [(0, true), (500, false), (1000, true)] {
            let outcome = recovery.step(&panel, &mut operations, now + Duration::from_millis(offset)).unwrap();
            let Outcome::Waiting { retry: Some(delay), failure: error } = outcome else {
                panic!("Expected backoff after watchdog failure, got {outcome:?}");
            };
            assert_eq!(delay, Duration::from_millis(if offset == 500 { 500 } else { 1000 }));
            assert_eq!(error.is_some(), failure);
        }
        assert!(recovery.step(&panel, &mut operations, now + Duration::from_secs(2)).is_err());
    }
}
