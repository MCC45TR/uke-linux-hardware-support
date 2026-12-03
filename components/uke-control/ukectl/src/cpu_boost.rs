// SPDX-License-Identifier: MIT

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::{Duration, Instant};

pub const USAGE: &str = "Usage: ukectl cpu-boost run PERCENT MILLISECONDS -- COMMAND [ARGUMENTS...]";
const UNIT_PREFIX: &str = "uke-cpu-boost-";
const FREEZE_LIMIT: Duration = Duration::from_millis(250);

// Linux UAPI sched_attr version 1, with utilization clamping and no policy change.
#[derive(Default)]
#[repr(C)]
struct SchedAttr {
    size: u32,
    policy: u32,
    flags: u64,
    nice: i32,
    priority: u32,
    runtime: u64,
    deadline: u64,
    period: u64,
    util_min: u32,
    util_max: u32,
}

#[derive(Clone, Copy)]
pub struct Hint {
    percent: u32,
    millis: u32,
}

impl Hint {
    fn clamp(self) -> u32 {
        (self.percent * 1024 + 50) / 100
    }
}

pub fn invocation(args: &[OsString]) -> Option<(Hint, &OsStr, &[OsString])> {
    let [percent, millis, separator, command, args @ ..] = args else { return None };
    let percent = percent.to_str()?.parse().ok().filter(|p| (5..=40).contains(p))?;
    let millis = millis.to_str()?.parse().ok().filter(|m| (100..=5000).contains(m))?;
    (separator == "--" && !command.is_empty()).then_some((Hint { percent, millis }, command, args))
}

pub fn launch(hint: Hint, program: &OsStr, args: &[OsString]) -> Result<u8, String> {
    let executable = env::current_exe().map_err(|err| format!("Cannot locate ukectl: {err}"))?;
    let unit = format!("{}{}.service", UNIT_PREFIX, process::id());
    let mut command = Command::new("/usr/bin/systemd-run");
    command.args(["--user", "--wait", "--pipe", "--quiet", "--collect", "--same-dir", "--expand-environment=no"])
        .arg(format!("--unit={unit}"))
        .args(["-p", "Delegate=cpu", "-p", "DelegateSubgroup=supervisor", "-p", "Type=exec",
            "-p", "KillMode=control-group", "-p", "NoNewPrivileges=yes", "-p", "TimeoutStopSec=2s"]);
    for name in ["PATH", "TERM", "LANG", "LC_ALL", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY",
        "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"] {
        if env::var_os(name).is_some() {
            command.arg(format!("--setenv={name}"));
        }
    }
    let error = command.arg("--").arg(executable).args(["cpu-boost", "in-unit"])
        .args([hint.percent.to_string(), hint.millis.to_string()])
        .arg("--").arg(program).args(args).exec();
    Err(format!("Cannot start the application in a delegated user service: {error}"))
}

fn current_group() -> io::Result<PathBuf> {
    let text = fs::read_to_string("/proc/self/cgroup")?;
    let path = text.lines().find_map(|line| line.strip_prefix("0::/"))
        .and_then(|line| line.strip_suffix("/supervisor"))
        .map(Path::new)
        .filter(|path| path.file_name().and_then(OsStr::to_str)
            .is_some_and(|unit| unit.starts_with(UNIT_PREFIX) && unit.ends_with(".service")))
        .ok_or_else(|| io::Error::other("No delegated Uke CPU boost service"))?;
    let group = Path::new("/sys/fs/cgroup").join(path).join("application");
    fs::create_dir(&group)?;
    Ok(group)
}

fn sched_get(tid: libc::pid_t) -> io::Result<SchedAttr> {
    let mut attr = SchedAttr::default();
    let size = size_of::<SchedAttr>();
    let result = unsafe { libc::syscall(libc::SYS_sched_getattr, tid, &mut attr, size, 0) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    if (attr.size as usize) < size {
        return Err(io::Error::other("The kernel scheduler has no utilization attributes"));
    }
    Ok(attr)
}

fn sched_min(tid: libc::pid_t, util_min: u32) -> io::Result<()> {
    const KEEP_POLICY_AND_PARAMS: u64 = 0x08 | 0x10;
    const UTIL_CLAMP_MIN: u64 = 0x20;
    let attr = SchedAttr {
        size: size_of::<SchedAttr>() as u32,
        flags: KEEP_POLICY_AND_PARAMS | UTIL_CLAMP_MIN,
        util_min,
        ..SchedAttr::default()
    };
    let result = unsafe { libc::syscall(libc::SYS_sched_setattr, tid, &attr, 0) };
    if result < 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn until_ready(fd: RawFd, events: libc::c_short, deadline: Instant) -> io::Result<bool> {
    let mut poller = libc::pollfd { fd, events, revents: 0 };
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let timeout = left.as_micros().div_ceil(1000) as libc::c_int;
        match unsafe { libc::poll(&mut poller, 1, timeout) } {
            n if n > 0 => return Ok(true),
            0 => return Ok(false),
            _ => {
                let err = io::Error::last_os_error();
                if err.kind() != io::ErrorKind::Interrupted { return Err(err); }
            }
        }
    }
    Ok(false)
}

fn revert_frozen(group: &Path, hint: Hint) -> io::Result<()> {
    let mut events = File::open(group.join("cgroup.events"))?;
    let deadline = Instant::now() + FREEZE_LIMIT;
    loop {
        let mut status = String::new();
        events.seek(SeekFrom::Start(0))?;
        events.read_to_string(&mut status)?;
        if status.lines().any(|line| line == "frozen 1") { break; }
        if !until_ready(events.as_raw_fd(), libc::POLLPRI, deadline)? {
            return Err(io::Error::other("The application did not freeze in time to release its CPU hint"));
        }
    }
    let membership = group.strip_prefix("/sys/fs/cgroup")
        .map_err(io::Error::other)?;
    let expected = format!("0::/{}", membership.display());
    for value in fs::read_to_string(group.join("cgroup.threads"))?.lines() {
        let tid = value.parse::<libc::pid_t>().ok().filter(|&tid| tid > 0)
            .ok_or_else(|| io::Error::other("Invalid application thread identity"))?;
        match fs::read_to_string(format!("/proc/{tid}/cgroup")) {
            Ok(text) if text.lines().any(|line| line == expected) => (),
            Ok(_) => continue,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        }
        match sched_get(tid) {
            Ok(attr) if attr.util_min == hint.clamp() => {
                if let Err(err) = sched_min(tid, u32::MAX) {
                    if err.raw_os_error() != Some(libc::ESRCH) { return Err(err); }
                }
            }
            Ok(_) => (),
            Err(err) if err.raw_os_error() == Some(libc::ESRCH) => (),
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

fn release(group: &Path, hint: Hint) -> io::Result<()> {
    let freezer = group.join("cgroup.freeze");
    fs::write(&freezer, b"1")?;
    let result = revert_frozen(group, hint);
    let thaw = fs::write(&freezer, b"0");
    result.and(thaw)
}

fn run_in_unit(hint: Hint, program: &OsStr, args: &[OsString]) -> io::Result<u8> {
    let initial = sched_get(0)?;
    if initial.policy != libc::SCHED_OTHER as u32 || initial.util_min != 0 {
        return Err(io::Error::other("The launcher already has a customized minimum utilization or CPU policy"));
    }
    let group = current_group()?;
    let procs = OpenOptions::new().write(true).open(group.join("cgroup.procs"))?;
    File::open(group.join("cgroup.freeze"))?;
    let mut command = Command::new(program);
    command.args(args);
    // In the forked child, join the owned group and acquire the hint before exec.
    // cgroup.procs accepts zero as the current process.
    unsafe {
        command.pre_exec(move || {
            if libc::write(procs.as_raw_fd(), b"0".as_ptr().cast(), 1) != 1 {
                return Err(io::Error::last_os_error());
            }
            sched_min(0, hint.clamp())
        });
    }
    let mut child = command.spawn()?;
    let deadline = Instant::now() + Duration::from_millis(u64::from(hint.millis));
    let pidfd = unsafe { libc::syscall(libc::SYS_pidfd_open, child.id(), 0) };
    let waited = if pidfd < 0 {
        Err(io::Error::last_os_error())
    } else {
        let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd as RawFd) };
        until_ready(pidfd.as_raw_fd(), libc::POLLIN, deadline)
    };
    // The main service owns the whole process group. If restoring the policy
    // fails, return an error so systemd stops every process in this launch.
    release(&group, hint)?;
    waited?;
    let status = child.wait()?;
    Ok(status.code().or_else(|| status.signal().map(|signal| 128 + signal)).unwrap_or(1) as u8)
}

pub fn in_unit(hint: Hint, program: &OsStr, args: &[OsString]) -> Result<u8, String> {
    run_in_unit(hint, program, args).map_err(|err| format!("Application CPU boost failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    #[test]
    fn maps_allowed_utilization_and_preserves_literal_arguments() {
        let args = ["20", "750", "--", "application", "--json"].map(OsString::from);
        let args: Vec<_> = args.into_iter().chain([OsString::from_vec(vec![0xf5])]).collect();
        let (hint, command, rest) = invocation(&args).unwrap();
        assert_eq!((hint.clamp(), hint.millis), (205, 750));
        assert_eq!(command, "application");
        assert_eq!(rest, &args[4..]);
        for invalid in [["4", "750", "--", "cmd"], ["41", "750", "--", "cmd"],
            ["20", "5001", "--", "cmd"], ["20", "99", "--", "cmd"], ["20", "750", "cmd", "--"]] {
            assert!(invocation(&invalid.map(OsString::from)).is_none());
        }
    }
}
