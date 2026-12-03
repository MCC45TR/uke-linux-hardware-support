// SPDX-License-Identifier: MIT

use super::{Monitor, SamplePlan};
use std::ffi::{c_char, CStr};

const SESSION_LIMIT_MS: i32 = 600_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Sensors,
    System(SamplePlan),
}

impl Page {
    fn parse(name: &CStr) -> Option<Self> {
        if name == c"sensors" {
            return Some(Self::Sensors);
        }
        SamplePlan::for_mode(name.to_bytes()).map(Self::System)
    }

    fn name(self) -> &'static CStr {
        match self {
            Self::Sensors => c"sensors",
            Self::System(plan) => plan.mode,
        }
    }
}

pub(super) struct Session {
    page: Option<Page>,
    interval: i32,
    generation: u32,
    reading: Option<u32>,
    active: bool,
    follow_up: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self { page: None, interval: 2, generation: 0, reading: None, active: false, follow_up: false }
    }
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PageChange {
    Unsupported,
    Retained,
    Changed,
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Sample {
    Idle,
    SimulatedSystem,
    SimulatedSensors,
    System,
    Sensors,
}

#[repr(C)]
pub struct State {
    page: *const c_char,
    interval_seconds: i32,
    generation: u32,
    reading: bool,
    active: bool,
    follow_up: bool,
}

#[repr(C)]
pub struct Schedule {
    interval_ms: i32,
    limit_ms: i32,
}

#[repr(C)]
pub struct Completion {
    accept: bool,
    close_reader: bool,
}

impl Session {
    fn open(&mut self, name: &CStr) -> PageChange {
        let Some(page) = Page::parse(name) else { return PageChange::Unsupported };
        let change = if self.page == Some(page) {
            PageChange::Retained
        } else {
            self.pause();
            self.page = Some(page);
            self.interval = if page == Page::Sensors { 5 } else { 2 };
            self.generation = self.generation.wrapping_add(1);
            PageChange::Changed
        };
        self.follow_up = true;
        change
    }

    fn start(&mut self, writing: bool) -> Schedule {
        if self.page.is_none() || writing {
            return Schedule { interval_ms: 0, limit_ms: 0 };
        }
        self.active = true;
        Schedule { interval_ms: self.interval * 1000, limit_ms: SESSION_LIMIT_MS }
    }

    fn pause(&mut self) {
        self.active = false;
        self.follow_up = false;
    }

    fn close(&mut self, native_reader_removed: bool) {
        self.pause();
        self.page = None;
        self.generation = self.generation.wrapping_add(1);
        if native_reader_removed {
            self.reading = None;
        }
    }

    fn sample(&mut self, simulation: bool, other_job_running: bool) -> Sample {
        let Some(page) = self.page else { return Sample::Idle };
        if self.reading.is_some() || other_job_running {
            return Sample::Idle;
        }
        self.follow_up = false;
        match (page, simulation) {
            (Page::Sensors, true) => Sample::SimulatedSensors,
            (Page::Sensors, false) => Sample::Sensors,
            (Page::System(_), true) => Sample::SimulatedSystem,
            (Page::System(_), false) => {
                self.reading = Some(self.generation);
                Sample::System
            }
        }
    }

    fn finish(&mut self) -> Completion {
        Completion { accept: self.reading.take() == Some(self.generation), close_reader: !self.active }
    }

    fn set_interval(&mut self, seconds: i32) -> bool {
        if !matches!(seconds, 1 | 2 | 5) {
            return false;
        }
        self.interval = seconds;
        true
    }
}

/// # Safety
/// A non-null page points to a readable NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_session_open(monitor: &mut Monitor, page: *const c_char) -> PageChange {
    if page.is_null() {
        return PageChange::Unsupported;
    }
    monitor.session.open(unsafe { CStr::from_ptr(page) })
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_state(monitor: &Monitor) -> State {
    let session = &monitor.session;
    State {
        page: session.page.map_or(c"", Page::name).as_ptr(),
        interval_seconds: session.interval,
        generation: session.generation,
        reading: session.reading.is_some(),
        active: session.active,
        follow_up: session.follow_up,
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_start(monitor: &mut Monitor, writing: bool) -> Schedule {
    monitor.session.start(writing)
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_pause(monitor: &mut Monitor) {
    monitor.session.pause();
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_close(monitor: &mut Monitor, native_reader_removed: bool) {
    monitor.session.close(native_reader_removed);
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_interval(monitor: &mut Monitor, seconds: i32) -> bool {
    monitor.session.set_interval(seconds)
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_sample(monitor: &mut Monitor, simulation: bool, other_job_running: bool) -> Sample {
    monitor.session.sample(simulation, other_job_running)
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_session_finish(monitor: &mut Monitor) -> Completion {
    monitor.session.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defers_the_new_page_until_the_old_worker_finishes_and_rejects_the_old_sample() {
        let mut session = Session::default();
        assert_eq!(session.open(c"cpu"), PageChange::Changed);
        assert_eq!(session.sample(false, false), Sample::System);
        assert_eq!(session.open(c"sensors"), PageChange::Changed);
        assert_eq!(session.sample(false, false), Sample::Idle);
        let completion = session.finish();
        assert!(!completion.accept && completion.close_reader);
        assert!(session.follow_up);
        assert_eq!(session.sample(true, false), Sample::SimulatedSensors);
        assert!(!session.follow_up);
    }

    #[test]
    fn preserves_the_pause_sample_and_cancels_the_closed_native_reader() {
        let mut session = Session::default();
        assert_eq!(session.open(c"unknown"), PageChange::Unsupported);
        assert_eq!(session.start(false).interval_ms, 0);
        assert_eq!(session.open(c"memory"), PageChange::Changed);
        assert_eq!(session.start(true).interval_ms, 0);
        assert!(!session.set_interval(3));
        assert!(session.set_interval(1));
        let schedule = session.start(false);
        assert_eq!((schedule.interval_ms, schedule.limit_ms), (1_000, 600_000));
        assert_eq!(session.open(c"memory"), PageChange::Retained);
        assert_eq!(session.sample(false, true), Sample::Idle);
        assert_eq!(session.sample(false, false), Sample::System);
        session.pause();
        let completion = session.finish();
        assert!(completion.accept && completion.close_reader);
        assert_eq!(session.sample(false, false), Sample::System);
        session.close(true);
        assert!(session.reading.is_none());
        assert_eq!(session.open(c"storage"), PageChange::Changed);
        assert_eq!(session.sample(false, false), Sample::System);
    }
}
