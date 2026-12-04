// SPDX-License-Identifier: MIT

use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::oneshot;

pub struct ChildReply {
    pub(crate) data: Vec<u8>,
    pub(crate) code: i32,
    pub(crate) normal_exit: bool,
}

impl Drop for ChildReply {
    fn drop(&mut self) {
        self.data.fill(0);
    }
}

pub(crate) enum OutputLimit {
    Reject(usize),
    DrainOversize(usize),
    KeepTail(usize),
}

pub(crate) async fn capture(mut command: Command, policy: OutputLimit) -> io::Result<ChildReply> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .kill_on_drop(true).spawn()?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let data = match policy {
        OutputLimit::Reject(limit) | OutputLimit::DrainOversize(limit) => {
            let mut data = Vec::new();
            (&mut stdout).take((limit + 1) as u64).read_to_end(&mut data).await?;
            if data.len() > limit {
                if matches!(policy, OutputLimit::Reject(_)) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "helper output exceeds its limit"));
                }
                data.fill(0);
                data.clear();
                tokio::io::copy(&mut stdout, &mut tokio::io::sink()).await?;
            }
            data
        }
        OutputLimit::KeepTail(limit) => {
            let mut bytes = [0u8; 8192];
            let mut tail = VecDeque::new();
            loop {
                let length = stdout.read(&mut bytes).await?;
                if length == 0 {
                    break;
                }
                let next = &bytes[length.saturating_sub(limit)..length];
                let discard = (tail.len() + next.len()).saturating_sub(limit);
                tail.drain(..discard);
                tail.extend(next.iter().copied());
            }
            Vec::from(tail)
        }
    };
    let status = child.wait().await?;
    Ok(ChildReply { data, code: status.code().unwrap_or(70), normal_exit: status.code().is_some() })
}

pub(crate) async fn exit_status(mut command: Command, deadline: Option<Duration>) -> io::Result<ExitStatus> {
    let status = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .kill_on_drop(true).status();
    if let Some(deadline) = deadline {
        return tokio::time::timeout(deadline, status).await
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?;
    }
    status.await
}

pub(crate) struct Events<T> {
    fd: OwnedFd,
    queue: Mutex<VecDeque<T>>,
}

impl<T> Events<T> {
    pub(crate) fn open() -> io::Result<Self> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd: unsafe { OwnedFd::from_raw_fd(fd) }, queue: Mutex::new(VecDeque::new()) })
    }

    pub(crate) fn fd(&self) -> i32 {
        self.fd.as_raw_fd()
    }

    pub(crate) fn push(&self, event: T, replaces: impl Fn(&T) -> bool) {
        let Ok(mut queue) = self.queue.lock() else { return; };
        let was_empty = queue.is_empty();
        queue.retain(|queued| !replaces(queued));
        queue.push_back(event);
        if was_empty {
            let counter = 1u64;
            while unsafe { libc::write(self.fd(), (&counter as *const u64).cast(), 8) } < 0
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {}
        }
    }

    pub(crate) fn take(&self) -> Option<T> {
        let mut queue = self.queue.lock().ok()?;
        let result = queue.pop_front();
        if queue.is_empty() {
            let mut counter = 0u64;
            while unsafe { libc::read(self.fd(), (&mut counter as *mut u64).cast(), 8) } < 0
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {}
        }
        result
    }
}

pub struct Worker<T> {
    cancel: Option<oneshot::Sender<()>>,
    results: Arc<Events<T>>,
    thread: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> Worker<T> {
    pub(crate) fn start(
        name: &str,
        task: impl Future<Output = T> + Send + 'static,
    ) -> io::Result<Self> {
        let results = Arc::new(Events::open()?);
        let delivery = Arc::clone(&results);
        let (cancel, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let thread = thread::Builder::new().name(name.into()).spawn(move || {
            runtime.block_on(async move {
                tokio::select! {
                    result = task => delivery.push(result, |_| false),
                    _ = cancelled => {}
                }
            })
        })?;
        Ok(Self { cancel: Some(cancel), results, thread: Some(thread) })
    }

    pub(crate) fn fd(&self) -> i32 {
        self.results.fd()
    }

    pub(crate) fn take(&self) -> Option<T> {
        self.results.take()
    }
}

impl<T> Drop for Worker<T> {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            let _ = cancel.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
pub(crate) fn wait_readable(fd: i32, timeout: Duration) -> io::Result<bool> {
    use std::time::Instant;
    let deadline = Instant::now() + timeout;
    let mut descriptor = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let milliseconds = remaining.as_millis().min(i32::MAX as u128) as i32;
        let count = unsafe { libc::poll(&mut descriptor, 1, milliseconds) };
        if count >= 0 {
            if descriptor.revents & libc::POLLNVAL != 0 {
                return Err(io::Error::from_raw_os_error(libc::EBADF));
            }
            return Ok(count > 0 && descriptor.revents & libc::POLLIN != 0);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn retains_the_tail_and_keeps_the_child_exit_status() {
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", "printf '%20000s' ' '; printf '%s' last; exit 17"]);
        let result = capture(command, OutputLimit::KeepTail(9)).await.unwrap();
        assert_eq!(result.data, b"     last");
        assert_eq!(result.code, 17);
        assert!(result.normal_exit);
    }

    #[test]
    fn dropping_a_worker_cancels_its_pending_future() {
        let (ready, started) = std::sync::mpsc::sync_channel(1);
        let (dropped, teardown) = std::sync::mpsc::sync_channel(1);
        struct Guard(std::sync::mpsc::SyncSender<()>);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let worker = Worker::start("test-cancellation", async move {
            let _guard = Guard(dropped);
            ready.send(()).unwrap();
            std::future::pending::<()>().await;
        }).unwrap();
        started.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        drop(worker);
        assert_eq!(teardown.try_recv(), Ok(()));
    }
}
