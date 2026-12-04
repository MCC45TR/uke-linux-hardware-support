// SPDX-License-Identifier: MIT

use super::desktop::{RequestReply, Status, MAX_REPLY};
use crate::task_io::{capture, ChildReply, Events, OutputLimit};
use std::future::{pending, Future};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{self, MissedTickBehavior};

const INSTALLER: &str = "/usr/libexec/uke-control-qt/waydroid-installer";
const STATUS_TIMEOUT: Duration = Duration::from_secs(8);
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Copy)]
struct Programs<'a> {
    installer: &'a Path,
    authorizer: &'a Path,
    #[cfg(test)]
    interpreter: Option<&'a Path>,
}

impl Programs<'_> {
    fn command(&self, path: &Path) -> Command {
        #[cfg(test)]
        if let Some(interpreter) = self.interpreter {
            let mut command = Command::new(interpreter);
            command.arg(path);
            return command;
        }
        Command::new(path)
    }
}

enum Operation {
    Open,
    Close,
    Refresh,
    Install(&'static str),
    GoogleId,
    Launch,
}

async fn observe(programs: Programs<'_>) -> Option<ChildReply> {
    let mut command = programs.command(programs.installer);
    command.arg("status");
    time::timeout(STATUS_TIMEOUT, capture(command, OutputLimit::Reject(MAX_REPLY))).await.ok()?.ok()
        .filter(|reply| reply.normal_exit && reply.code == 0)
}

async fn authorize(programs: Programs<'_>, edition: Option<&'static str>) -> Option<ChildReply> {
    let mut command = programs.command(programs.authorizer);
    command.arg(programs.installer);
    if let Some(edition) = edition {
        command.args(["start", edition]);
    } else {
        command.arg("google-id");
    }
    capture(command, OutputLimit::Reject(MAX_REPLY)).await.ok()
}

fn launch() -> io::Result<()> {
    let mut command = Command::new("/usr/bin/waydroid");
    command.args(["show-full-ui"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // setsid is async-signal-safe. The desktop process must outlive the UI.
    unsafe { command.as_std_mut().pre_exec(|| {
        if libc::setsid() < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    }); }
    let mut child = command.spawn()?;
    tokio::spawn(async move { let _ = child.wait().await; });
    Ok(())
}

enum Event {
    Status(Option<ChildReply>),
    Request(Option<ChildReply>, bool, bool),
    LaunchFailure,
}

type Job<'a> = Pin<Box<dyn Future<Output = Option<ChildReply>> + 'a>>;

async fn completed(job: &mut Option<Job<'_>>) -> Option<ChildReply> {
    match job {
        Some(job) => job.await,
        None => pending().await,
    }
}

async fn run(mut operations: mpsc::UnboundedReceiver<Operation>, events: Arc<Events<Event>>, programs: Programs<'_>) {
    let mut status: Option<Job<'_>> = None;
    let mut request: Option<Job<'_>> = None;
    let mut watching = false;
    let mut page = 0u64;
    let mut request_page = 0u64;
    let mut requested_id = false;
    let mut interval = time::interval(REFRESH_INTERVAL);
    interval.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            operation = operations.recv() => match operation {
                None => break,
                Some(Operation::Open) => {
                    watching = true;
                    interval.reset();
                    status.get_or_insert_with(|| Box::pin(observe(programs)));
                }
                Some(Operation::Close) => {
                    watching = false;
                    page = page.wrapping_add(1);
                    status = None;
                }
                Some(Operation::Refresh) => { status.get_or_insert_with(|| Box::pin(observe(programs))); }
                Some(operation @ (Operation::Install(_) | Operation::GoogleId)) => {
                    if request.is_none() {
                        let edition = match operation { Operation::Install(edition) => Some(edition), _ => None };
                        requested_id = edition.is_none();
                        request_page = page;
                        request = Some(Box::pin(authorize(programs, edition)));
                    }
                }
                Some(Operation::Launch) => {
                    if launch().is_err() {
                        events.push(Event::LaunchFailure, |event| matches!(event, Event::LaunchFailure));
                    }
                }
            },
            _ = interval.tick(), if watching => { status.get_or_insert_with(|| Box::pin(observe(programs))); },
            reply = completed(&mut status) => {
                status = None;
                events.push(Event::Status(reply), |event| matches!(event, Event::Status(_)));
            },
            reply = completed(&mut request) => {
                request = None;
                events.push(Event::Request(reply, requested_id, watching && request_page == page), |_| false);
                if watching { status.get_or_insert_with(|| Box::pin(observe(programs))); }
            },
        }
    }
}

pub struct Runner {
    operations: Option<mpsc::UnboundedSender<Operation>>,
    events: Arc<Events<Event>>,
    worker: Option<JoinHandle<()>>,
}

impl Runner {
    fn start() -> io::Result<Self> {
        let events = Arc::new(Events::open()?);
        let worker_events = Arc::clone(&events);
        let (operations, incoming) = mpsc::unbounded_channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build()?;
        let programs = Programs {
            installer: Path::new(INSTALLER),
            authorizer: Path::new("/usr/bin/pkexec"),
            #[cfg(test)]
            interpreter: None,
        };
        let worker = thread::Builder::new().name("uke-waydroid".into())
            .spawn(move || runtime.block_on(run(incoming, worker_events, programs)))?;
        Ok(Self { operations: Some(operations), events, worker: Some(worker) })
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        drop(self.operations.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[repr(C)]
pub struct RunnerEvent {
    kind: u32,
    status: Status,
    request: RequestReply,
    show_id: bool,
}

#[no_mangle]
pub extern "C" fn uke_qt_waydroid_runner_new() -> *mut Runner {
    Runner::start().map_or(std::ptr::null_mut(), |runner| Box::into_raw(Box::new(runner)))
}

/// # Safety
/// The GUI owns the pointer and destroys it once after removing its notifier.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_waydroid_runner_drop(runner: *mut Runner) {
    if !runner.is_null() {
        drop(unsafe { Box::from_raw(runner) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_waydroid_runner_fd(runner: &Runner) -> i32 {
    runner.events.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_waydroid_runner_send(runner: &Runner, operation: u32) -> bool {
    let operation = match operation {
        1 => Operation::Open,
        2 => Operation::Close,
        3 => Operation::Refresh,
        4 => Operation::Install("VANILLA"),
        5 => Operation::Install("GAPPS"),
        6 => Operation::GoogleId,
        7 => Operation::Launch,
        _ => return false,
    };
    runner.operations.as_ref().is_some_and(|sender| sender.send(operation).is_ok())
}

#[no_mangle]
pub extern "C" fn uke_qt_waydroid_runner_take(runner: &Runner) -> RunnerEvent {
    let mut event = RunnerEvent {
        kind: 0, status: Status::empty(), request: RequestReply::empty(), show_id: false,
    };
    match runner.events.take() {
        Some(Event::Status(reply)) => {
            event.kind = 1;
            event.status = Status::project(reply.as_ref().map_or(&[], |value| value.data.as_slice()), false);
        }
        Some(Event::Request(reply, google_id, show_id)) => {
            event.kind = 2;
            event.request = reply.as_ref().map_or_else(|| RequestReply::failure("request-failed"), |reply| {
                RequestReply::project(&reply.data, reply.code, reply.normal_exit, google_id && show_id)
            });
            event.show_id = show_id;
        }
        Some(Event::LaunchFailure) => event.kind = 3,
        None => {}
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[tokio::test]
    async fn native_capture_preserves_exit_and_bounds_output() {
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", "printf '%s' fixture; exit 126"]);
        let reply = capture(command, OutputLimit::Reject(MAX_REPLY)).await.unwrap();
        assert_eq!((reply.code, reply.normal_exit, reply.data.as_slice()), (126, true, b"fixture".as_slice()));
        let mut command = Command::new("/usr/bin/head");
        command.args(["-c", "65537", "/dev/zero"]);
        assert!(matches!(capture(command, OutputLimit::Reject(MAX_REPLY)).await, Err(error) if error.kind() == io::ErrorKind::InvalidData));
        let command = Command::new("/no-uke-waydroid-test-program");
        assert!(matches!(capture(command, OutputLimit::Reject(MAX_REPLY)).await, Err(error) if error.kind() == io::ErrorKind::NotFound));
    }

    #[test]
    fn wake_descriptor_stays_readable_until_results_have_been_drained() {
        let events = Events::open().unwrap();
        let mut fd = libc::pollfd { fd: events.fd(), events: libc::POLLIN, revents: 0 };
        let mut ready = || unsafe { libc::poll(&mut fd, 1, 0) };
        assert_eq!(ready(), 0);
        events.push(Event::Status(None), |event| matches!(event, Event::Status(_)));
        events.push(Event::Status(None), |event| matches!(event, Event::Status(_)));
        events.push(Event::LaunchFailure, |_| false);
        assert_eq!(ready(), 1);
        assert!(matches!(events.take(), Some(Event::Status(None))));
        assert_eq!(ready(), 1);
        assert!(matches!(events.take(), Some(Event::LaunchFailure)));
        assert_eq!(ready(), 0);
    }

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[tokio::test]
    async fn closing_the_view_cancels_status_and_keeps_an_authorized_request() {
        let root = Fixture(std::env::temp_dir().join(format!("uke-waydroid-runner-{}", std::process::id())));
        fs::create_dir(&root.0).unwrap();
        let status_pid = root.0.join("status-pid");
        let entered = root.0.join("request-entered");
        let proceed = root.0.join("request-proceed");
        let installer = root.0.join("installer");
        let authorizer = root.0.join("authorizer");
        let script = |path: &Path, code: &str| {
            fs::write(path, format!("set -eu\n{code}\n")).unwrap();
        };
        script(&installer, r#"root=${0%/*}
printf '%s' "$$" > "$root/status-pid.tmp"
/usr/bin/mv "$root/status-pid.tmp" "$root/status-pid"
exec /usr/bin/sleep 30"#);
        script(&authorizer, r#"root=${0%/*}
printf 'entered' > "$root/request-entered"
while [[ ! -e "$root/request-proceed" ]]; do /usr/bin/sleep .01; done
printf '%s' '{"android_id":"15"}'"#);
        let (send, receive) = mpsc::unbounded_channel();
        let events = Arc::new(Events::open().unwrap());
        let drive = async {
            let until = async |path: &Path| {
                time::timeout(Duration::from_secs(8), async {
                    while !path.is_file() { time::sleep(Duration::from_millis(10)).await; }
                }).await.unwrap_or_else(|_| panic!("fixture did not create {}", path.display()));
            };
            assert!(send.send(Operation::Open).is_ok());
            until(&status_pid).await;
            let pid = fs::read_to_string(&status_pid).unwrap();
            let status_process = PathBuf::from(format!("/proc/{pid}"));
            assert!(status_process.is_dir());
            assert!(send.send(Operation::GoogleId).is_ok());
            until(&entered).await;
            assert!(send.send(Operation::Close).is_ok());
            time::timeout(Duration::from_secs(8), async {
                while status_process.exists() { time::sleep(Duration::from_millis(10)).await; }
            }).await.expect("closing the page did not stop the status process");
            fs::write(&proceed, "go").unwrap();
            let event = time::timeout(Duration::from_secs(8), async {
                loop {
                    if let Some(event) = events.take() { break event; }
                    time::sleep(Duration::from_millis(10)).await;
                }
            }).await.expect("the approved request did not finish");
            let Event::Request(Some(result), true, false) = event else { panic!("old page result was exposed") };
            assert_eq!(result.code, 0);
            drop(send);
        };
        let programs = Programs {
            installer: &installer,
            authorizer: &authorizer,
            interpreter: Some(Path::new("/usr/bin/bash")),
        };
        tokio::join!(drive, run(receive, Arc::clone(&events), programs));
    }
}
