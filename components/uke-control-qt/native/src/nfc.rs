// SPDX-License-Identifier: MIT

use crate::task_io::{exit_status, Worker};
use std::time::Duration;
use tokio::process::Command;

const SCAN_TIMEOUT_MS: i32 = 30_000;
const SERVICE_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(PartialEq, Eq)]
enum Scan {
    Idle,
    Seeking,
    Reading,
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum Probe {
    Busy,
    Simulated,
    Ready,
}

#[repr(u32)]
#[derive(Debug, PartialEq, Eq)]
pub enum ServiceResult {
    Pending,
    Started,
    Failed,
}

#[repr(C)]
pub struct ServiceLaunch {
    fd: i32,
    attempted: bool,
}

pub struct Session {
    simulation: bool,
    restricted: bool,
    scan: Scan,
    service: Option<Worker<bool>>,
}

impl Session {
    fn new(simulation: bool, restricted: bool) -> Self {
        Self { simulation, restricted, scan: Scan::Idle, service: None }
    }

    fn probe(&self) -> Probe {
        if self.simulation {
            Probe::Simulated
        } else if self.scan != Scan::Idle || self.service.is_some() {
            Probe::Busy
        } else {
            Probe::Ready
        }
    }

    fn seek(&mut self, supported: bool) -> bool {
        if !supported || self.probe() != Probe::Ready {
            return false;
        }
        self.scan = Scan::Seeking;
        true
    }

    fn accept_target(&mut self) -> bool {
        if self.scan != Scan::Seeking {
            return false;
        }
        self.scan = Scan::Reading;
        true
    }

    fn start_service(&mut self) -> ServiceLaunch {
        if self.restricted || self.probe() != Probe::Ready {
            return ServiceLaunch { fd: -1, attempted: false };
        }
        self.service = Worker::start("uke-nfc-service", run_service(service_command(), SERVICE_TIMEOUT)).ok();
        ServiceLaunch {
            fd: self.service.as_ref().map_or(-1, Worker::fd),
            attempted: true,
        }
    }

    fn service_result(&self) -> ServiceResult {
        match self.service.as_ref().and_then(Worker::take) {
            Some(true) => ServiceResult::Started,
            Some(false) => ServiceResult::Failed,
            None => ServiceResult::Pending,
        }
    }
}

fn service_command() -> Command {
    let mut command = Command::new("/usr/bin/systemctl");
    command.args(["start", "neard.service"]);
    command
}

async fn run_service(command: Command, deadline: Duration) -> bool {
    exit_status(command, Some(deadline)).await.is_ok_and(|status| status.success())
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_new(simulation: bool, restricted: bool) -> *mut Session {
    Box::into_raw(Box::new(Session::new(simulation, restricted)))
}

/// # Safety
/// Drop once after disconnecting the service notifier and all remaining references.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_nfc_drop(session: *mut Session) {
    if !session.is_null() {
        drop(unsafe { Box::from_raw(session) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_probe(session: &Session) -> Probe {
    session.probe()
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_seek(session: &mut Session, supported: bool) -> bool {
    session.seek(supported)
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_scan_timeout_ms() -> i32 {
    SCAN_TIMEOUT_MS
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_accept_target(session: &mut Session) -> bool {
    session.accept_target()
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_stop_scan(session: &mut Session) {
    session.scan = Scan::Idle;
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_service_start(session: &mut Session) -> ServiceLaunch {
    session.start_service()
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_service_take(session: &Session) -> ServiceResult {
    session.service_result()
}

#[no_mangle]
pub extern "C" fn uke_qt_nfc_service_finish(session: &mut Session) {
    session.service = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn scan_accepts_one_current_target_and_releases_it_on_stop() {
        let mut session = Session::new(false, true);
        assert_eq!(session.probe(), Probe::Ready);
        assert!(!session.seek(false));
        assert!(!session.accept_target());
        assert!(session.seek(true));
        assert_eq!(session.probe(), Probe::Busy);
        assert!(!session.seek(true));
        assert!(session.accept_target());
        assert!(!session.accept_target());
        uke_qt_nfc_stop_scan(&mut session);
        assert!(!session.accept_target());
        assert!(session.seek(true));
    }

    #[test]
    fn simulation_read_only_and_in_flight_requests_preserve_admission() {
        let mut simulation = Session::new(true, false);
        assert_eq!(simulation.probe(), Probe::Simulated);
        assert!(!simulation.seek(true));
        assert!(!simulation.start_service().attempted);
        assert!(!Session::new(false, true).start_service().attempted);
        let mut writable = Session::new(false, false);
        assert!(writable.seek(true));
        assert!(!writable.start_service().attempted);
        uke_qt_nfc_stop_scan(&mut writable);
        writable.service = Some(Worker::start("test-nfc-in-flight", std::future::pending()).unwrap());
        assert!(!writable.start_service().attempted);
        assert!(!writable.seek(true));
        uke_qt_nfc_stop_scan(&mut writable);
        assert_eq!(writable.probe(), Probe::Busy);
        uke_qt_nfc_service_finish(&mut writable);
        assert_eq!(writable.probe(), Probe::Ready);
    }

    #[test]
    fn service_launch_uses_fixed_systemctl_request() {
        let command = service_command();
        assert_eq!(command.as_std().get_program(), "/usr/bin/systemctl");
        assert!(command.as_std().get_args().eq(["start", "neard.service"].map(OsStr::new)));
    }

    #[test]
    fn reports_service_result_once_before_releasing_the_event_descriptor() {
        let mut session = Session::new(false, false);
        let worker = Worker::start("test-nfc-service", run_service(Command::new("/usr/bin/true"), SERVICE_TIMEOUT)).unwrap();
        let mut fd = libc::pollfd { fd: worker.fd(), events: libc::POLLIN, revents: 0 };
        session.service = Some(worker);
        assert_eq!(unsafe { libc::poll(&mut fd, 1, 2000) }, 1);
        assert_eq!(session.service_result(), ServiceResult::Started);
        assert_eq!(unsafe { libc::poll(&mut fd, 1, 0) }, 0);
        assert_eq!(session.service_result(), ServiceResult::Pending);
        assert_eq!(session.probe(), Probe::Busy);
        uke_qt_nfc_service_finish(&mut session);
        assert_eq!(session.probe(), Probe::Ready);
    }

    #[tokio::test]
    async fn service_failure_and_deadline_do_not_report_success() {
        assert!(!run_service(Command::new("/usr/bin/false"), SERVICE_TIMEOUT).await);
        let mut stalled = Command::new("/usr/bin/sleep");
        stalled.arg("10");
        assert!(!run_service(stalled, Duration::from_millis(40)).await);
    }
}
