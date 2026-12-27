// SPDX-License-Identifier: MIT
//! Wait in the GTK worker while keeping the shared Query in charge of the
//! command, its pipes, the process group, deadlines and exit status.
use super::{Duration, Entry, Query, GRACE};
use std::{
    io,
    os::{
        fd::{AsRawFd, OwnedFd, RawFd},
        unix::net::UnixStream,
    },
};

fn readable(fd: RawFd) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}

impl Query {
    pub fn wait_gtk(self, cancel: UnixStream) -> Result<Entry, String> {
        self.wait_for_changes(cancel, crate::process::open_pidfd, || {})
    }

    fn wait_for_changes(
        mut self,
        cancel: UnixStream,
        open: impl FnOnce(libc::pid_t) -> Option<OwnedFd>,
        mut on_poll: impl FnMut(),
    ) -> Result<Entry, String> {
        let pidfd = self
            .child
            .as_ref()
            .and_then(|c| open(c.id() as libc::pid_t));
        let mut exited = false;
        while self.result().running {
            on_poll();
            self.poll();
            if !self.result().running {
                break;
            }

            // EOF can precede process exit. A descendant can also retain a pipe
            // after exit. Do not repeatedly poll a ready pidfd in that case.
            let mut fds = [readable(-1); 4];
            if let Some(fd) = pidfd.as_ref().filter(|_| !exited) {
                fds[0].fd = fd.as_raw_fd();
            }
            let mut wait = if let Some((at, _)) = self.termination {
                // An ignored TERM or a flooding writer must not cause a busy
                // loop. Query performs the final drain and kill after GRACE.
                let elapsed = at.elapsed();
                if elapsed >= GRACE * 2 {
                    return Err("Query did not stop".into());
                }
                if elapsed < GRACE {
                    GRACE - elapsed
                } else {
                    GRACE * 2 - elapsed
                }
            } else {
                fds[1].fd = cancel.as_raw_fd();
                fds[2].fd = self.output.as_ref().map_or(-1, AsRawFd::as_raw_fd);
                fds[3].fd = self.error.as_ref().map_or(-1, AsRawFd::as_raw_fd);
                self.timeout.saturating_sub(self.started.elapsed())
            };
            // On systems without pidfds, only check for exit periodically
            // when there is no longer a pipe to wake us.
            if pidfd.is_none() && fds[2].fd < 0 && fds[3].fd < 0 {
                wait = wait.min(Duration::from_millis(30));
            }
            let ms = wait.as_millis().clamp(1, i32::MAX as u128) as i32;
            // All descriptors belong to this stack frame or the borrowed
            // Query. No descriptor is closed until poll has returned.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(format!("Cannot wait for query: {error}"));
            }
            if fds.iter().any(|fd| fd.revents & libc::POLLNVAL != 0) {
                return Err("Query descriptor unavailable".into());
            }
            exited |= fds[0].revents != 0;
            if fds[1].revents != 0 {
                self.cancel();
            }
        }
        self.into_result().ok_or_else(|| "Incomplete query".into())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::{Catalog, Parameters};
    use std::process::Command;
    use std::time::Instant;

    fn query(script: &str, timeout: Duration) -> Query {
        let review = Catalog::load()
            .unwrap()
            .review("nfc.status", &Parameters::new())
            .unwrap();
        let mut command = Command::new("/usr/bin/bash");
        command.args(["-c", script]);
        Query::spawn(command, Entry::new(&review), timeout).unwrap()
    }

    fn wait(script: &str, timeout: Duration, pidfd: bool) -> (Entry, usize) {
        let (stop, _trigger) = UnixStream::pair().unwrap();
        let mut wakes = 0;
        let q = query(script, timeout);
        let e = q
            .wait_for_changes(
                stop,
                |pid| {
                    if pidfd {
                        crate::process::open_pidfd(pid)
                    } else {
                        None
                    }
                },
                || wakes += 1,
            )
            .unwrap();
        (e, wakes)
    }

    #[test]
    fn quiet_queries_wake_on_output_and_exit() {
        let (e, wakes) = wait(
            "sleep 0.35; printf ok; printf diagnostic >&2; exit 23",
            Duration::from_secs(4),
            true,
        );
        assert_eq!(e.status, 23);
        assert_eq!(e.output, b"ok");
        assert_eq!(e.error, b"diagnostic");
        assert!(wakes <= 8, "{wakes} polls for a single reply");
    }

    #[test]
    fn pipe_closure_does_not_mean_child_exit() {
        for pidfd in [true, false] {
            let (e, wakes) = wait(
                "exec 1>&- 2>&-; sleep 0.18; exit 23",
                Duration::from_secs(4),
                pidfd,
            );
            assert_eq!(e.status, 23);
            assert!(!e.timed_out && e.elapsed_ms >= 120);
            assert!(wakes <= 14, "busy after EOF");
        }
    }

    #[test]
    fn cancel_interrupts_silent_query() {
        let q = query("exec sleep 8", Duration::from_secs(3));
        let (stop, trigger) = UnixStream::pair().unwrap();
        let t = Instant::now();
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            drop(trigger);
        });
        let e = q.wait_gtk(stop).unwrap();
        sender.join().unwrap();
        assert_eq!(e.status, 130);
        assert!(e.cancelled && !e.timed_out);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn open_descendant_pipe_and_ignored_term_cannot_extend_deadline() {
        for script in ["sleep 6 & exit 0", "trap '' TERM; exec sleep 6"] {
            let t = Instant::now();
            let (e, wakes) = wait(script, Duration::from_millis(150), true);
            assert!(e.timed_out && !e.cancelled);
            assert_eq!(e.status, 124);
            assert!(t.elapsed() < Duration::from_secs(3));
            assert!(wakes < 18, "busy after exit or signal");
        }
    }

    #[test]
    fn output_flood_still_uses_shared_limits() {
        let (e, _) = wait("head -c 1100000 /dev/zero", Duration::from_secs(5), true);
        assert!(e.truncated);
        assert_eq!(e.output.len(), super::super::STDOUT_LIMIT);
        assert_eq!(e.status, 124);
        let (e, _) = wait(
            "head -c 310000 /dev/zero >&2",
            Duration::from_secs(5),
            false,
        );
        assert!(e.truncated);
        assert_eq!(e.error.len(), super::super::STDERR_LIMIT);
        assert_eq!(e.status, 124);
    }
}
