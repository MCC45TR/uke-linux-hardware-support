// SPDX-License-Identifier: MIT

use std::fs;
use std::io;
use std::mem::{size_of, MaybeUninit};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PROVIDER: &str = "/usr/bin/uke-plasma-keyboard-rs";
const COMPOSITOR: &str = "/usr/bin/kwin_wayland";
const SO_PEERPIDFD: libc::c_int = 77;

pub struct Peer {
    pub uid: libc::uid_t,
    pub provider: libc::pid_t,
    gid: libc::gid_t,
    pub compositor: libc::pid_t,
    pub provider_fd: OwnedFd,
    pub compositor_fd: OwnedFd,
}

impl Peer {
    pub fn inspect(socket: BorrowedFd<'_>) -> io::Result<Self> {
        // These kernel options return a C int, ucred, and C int respectively.
        let socket_type: libc::c_int = unsafe { socket_option(socket, libc::SO_TYPE) }?;
        if socket_type != libc::SOCK_SEQPACKET {
            return Err(denied());
        }
        let credentials: libc::ucred = unsafe { socket_option(socket, libc::SO_PEERCRED) }?;
        if credentials.uid == 0 || credentials.pid <= 1 {
            return Err(denied());
        }
        let raw_fd: libc::c_int = unsafe { socket_option(socket, SO_PEERPIDFD) }?;
        if raw_fd < 0 {
            return Err(denied());
        }
        // SO_PEERPIDFD returned a newly owned descriptor for the socket peer.
        let provider_fd = unsafe { OwnedFd::from_raw_fd(raw_fd) };
        let compositor = parent(credentials.pid)?;
        let compositor_fd = pidfd(compositor)?;

        if !matches_executable(credentials.pid, PROVIDER)?
            || !matches_executable(compositor, COMPOSITOR)?
            || !plasma_scope(
                &fs::read_to_string(format!("/proc/{compositor}/cgroup"))?,
                credentials.uid,
            )
            || parent(credentials.pid)? != compositor
            || !alive(&provider_fd)?
            || !alive(&compositor_fd)?
        {
            return Err(denied());
        }
        Ok(Self {
            uid: credentials.uid,
            provider: credentials.pid,
            gid: credentials.gid,
            compositor,
            provider_fd,
            compositor_fd,
        })
    }

    pub fn become_session_user(&self) -> io::Result<()> {
        // A permissive setuid dump mode would expose the already-open device
        // descriptor during the irreversible credential change.
        let dump_mode = fs::read_to_string("/proc/sys/fs/suid_dumpable")?;
        if !matches!(dump_mode.trim(), "0" | "2") {
            return Err(denied());
        }
        // The broker changes credentials before starting any event handling.
        check(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) })?;
        check(unsafe { libc::prctl(libc::PR_SET_KEEPCAPS, 0, 0, 0, 0) })?;
        check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) })?;
        check(unsafe { libc::setgroups(0, std::ptr::null()) })?;
        check(unsafe { libc::setresgid(self.gid, self.gid, self.gid) })?;
        check(unsafe { libc::setresuid(self.uid, self.uid, self.uid) })?;
        check(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) })?;
        Ok(())
    }

    pub fn wait_for_compositor_device(&self, sysname: &str) -> io::Result<()> {
        let directory = Path::new("/sys/devices/virtual/input").join(sysname);
        let fds = PathBuf::from(format!("/proc/{}/fd", self.compositor));
        let deadline = Instant::now() + Duration::from_millis(1200);
        let mut event = None;
        while Instant::now() < deadline {
            if !alive(&self.provider_fd)? || !alive(&self.compositor_fd)? {
                return Err(denied());
            }
            if event.is_none() {
                event = fs::read_dir(&directory)?
                    .filter_map(Result::ok)
                    .find_map(|dir| {
                        let basename = dir.file_name();
                        event_name(basename.to_str()?)
                            .then(|| Path::new("/dev/input").join(basename))
                    });
            }
            if let Some(event) = &event {
                if fs::read_dir(&fds)?
                    .filter_map(Result::ok)
                    .any(|fd| fs::read_link(fd.path()).is_ok_and(|target| &target == event))
                {
                    return Ok(());
                }
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "KWin did not open the touchpad",
        ))
    }
}

fn event_name(name: &str) -> bool {
    name.strip_prefix("event")
        .is_some_and(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
}

// T must be the Linux ABI result type of the socket option.
unsafe fn socket_option<T>(fd: BorrowedFd<'_>, option: libc::c_int) -> io::Result<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut length = size_of::<T>() as libc::socklen_t;
    // The kernel initializes the requested type on success and reports its size.
    check(unsafe {
        libc::getsockopt(
            fd.as_raw_fd(),
            libc::SOL_SOCKET,
            option,
            value.as_mut_ptr().cast(),
            &mut length,
        )
    })?;
    if length as usize != size_of::<T>() {
        return Err(denied());
    }
    Ok(unsafe { value.assume_init() })
}

fn parent(pid: libc::pid_t) -> io::Result<libc::pid_t> {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    status
        .lines()
        .find_map(|line| {
            line.strip_prefix("PPid:")?
                .trim()
                .parse::<libc::pid_t>()
                .ok()
        })
        .filter(|pid| *pid > 1)
        .ok_or_else(denied)
}

fn matches_executable(pid: libc::pid_t, path: &str) -> io::Result<bool> {
    let package = fs::symlink_metadata(path)?;
    let running = fs::metadata(format!("/proc/{pid}/exe"))?;
    Ok(package.is_file()
        && package.uid() == 0
        && package.permissions().mode() & 0o022 == 0
        && package.ino() == running.ino()
        && package.dev() == running.dev())
}

fn plasma_scope(content: &str, uid: libc::uid_t) -> bool {
    let expected = format!("0::/user.slice/user-{uid}.slice/user@{uid}.service/session.slice/plasma-kwin_wayland.service");
    content.lines().any(|line| line == expected)
}

fn pidfd(pid: libc::pid_t) -> io::Result<OwnedFd> {
    // pidfd_open returns a descriptor tied to this process identity.
    let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(raw as libc::c_int) })
}

fn alive(fd: &OwnedFd) -> io::Result<bool> {
    let mut entry = libc::pollfd {
        fd: fd.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // A readable or hung-up pidfd signals that its process has exited.
    Ok(check(unsafe { libc::poll(&mut entry, 1, 0) })? == 0)
}

fn check(status: libc::c_int) -> io::Result<libc::c_int> {
    if status < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(status)
    }
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "the peer is outside the selected Plasma session",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::AsFd;

    #[test]
    fn nested_and_different_uid_compositors_do_not_match_the_installed_plasma_unit() {
        assert!(plasma_scope("0::/user.slice/user-1000.slice/user@1000.service/session.slice/plasma-kwin_wayland.service\n", 1000));
        assert!(!plasma_scope(
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-virtual-test.scope\n",
            1000
        ));
        assert!(!plasma_scope("0::/user.slice/user-1000.slice/user@1000.service/session.slice/plasma-kwin_wayland.service\n", 1001));
    }

    #[test]
    fn kernel_supplies_a_live_pidfd_for_the_socket_peer() {
        let mut descriptors = [-1; 2];
        assert_eq!(
            unsafe {
                libc::socketpair(
                    libc::AF_UNIX,
                    libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                    0,
                    descriptors.as_mut_ptr(),
                )
            },
            0
        );
        let server = unsafe { OwnedFd::from_raw_fd(descriptors[0]) };
        let _client = unsafe { OwnedFd::from_raw_fd(descriptors[1]) };
        let value: libc::ucred =
            unsafe { socket_option(server.as_fd(), libc::SO_PEERCRED) }.unwrap();
        assert_eq!(value.pid, std::process::id() as libc::pid_t);
        let fd: libc::c_int = unsafe { socket_option(server.as_fd(), SO_PEERPIDFD) }.unwrap();
        let process = unsafe { OwnedFd::from_raw_fd(fd) };
        assert!(alive(&process).unwrap());
    }
}
