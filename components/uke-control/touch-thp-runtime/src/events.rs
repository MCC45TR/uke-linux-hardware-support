// SPDX-License-Identifier: GPL-3.0-or-later

use std::cell::Cell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

type Handle = *mut c_void;
type DeviceHandler = unsafe extern "C" fn(Handle, Handle, Handle) -> c_int;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_device_monitor_new(output: *mut Handle) -> c_int;
    fn sd_device_monitor_unref(monitor: Handle) -> Handle;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(
        monitor: Handle, subsystem: *const c_char, devtype: *const c_char,
    ) -> c_int;
    fn sd_device_monitor_attach_event(monitor: Handle, event: Handle) -> c_int;
    fn sd_device_monitor_start(monitor: Handle, callback: DeviceHandler, data: Handle) -> c_int;
    fn sd_device_get_sysname(device: Handle, output: *mut *const c_char) -> c_int;
    fn sd_event_new(output: *mut Handle) -> c_int;
    fn sd_event_unref(event: Handle) -> Handle;
    fn sd_event_get_fd(event: Handle) -> c_int;
    fn sd_event_run(event: Handle, timeout: u64) -> c_int;
    fn sd_notify(unset: c_int, message: *const c_char) -> c_int;
}

fn result(status: c_int) -> io::Result<c_int> {
    if status < 0 { Err(io::Error::from_raw_os_error(-status)) } else { Ok(status) }
}

type Unref = unsafe extern "C" fn(Handle) -> Handle;
struct HandleOwner(NonNull<c_void>, Unref);

impl HandleOwner {
    fn open(
        constructor: unsafe extern "C" fn(*mut Handle) -> c_int, unref: Unref,
    ) -> io::Result<Self> {
        let mut raw = ptr::null_mut();
        result(unsafe { constructor(&mut raw) })?;
        NonNull::new(raw).map(|value| Self(value, unref)).ok_or_else(|| io::Error::other("Missing touch event handle"))
    }

    fn raw(&self) -> Handle { self.0.as_ptr() }
}

impl Drop for HandleOwner {
    fn drop(&mut self) { unsafe { (self.1)(self.raw()) }; }
}

pub(crate) struct PowerMonitor {
    // The callback storage and loop outlive the attached monitor.
    _monitor: HandleOwner,
    event: HandleOwner,
    changed: Box<Cell<bool>>,
    fd: RawFd,
}

fn supply_is_fitted(name: &CStr) -> bool {
    name == c"qcom-battmgr-usb"
}

unsafe extern "C" fn power_changed(_: Handle, device: Handle, data: Handle) -> c_int {
    let mut name = ptr::null();
    if !device.is_null() && !data.is_null()
        && unsafe { sd_device_get_sysname(device, &mut name) } >= 0
        && !name.is_null() && supply_is_fitted(unsafe { CStr::from_ptr(name) })
    {
        unsafe { &*data.cast::<Cell<bool>>() }.set(true);
    }
    0
}

impl PowerMonitor {
    pub(crate) fn open() -> io::Result<Self> {
        let event = HandleOwner::open(sd_event_new, sd_event_unref)?;
        let changed = Box::new(Cell::new(false));
        let monitor = HandleOwner::open(sd_device_monitor_new, sd_device_monitor_unref)?;
        result(unsafe { sd_device_monitor_filter_add_match_subsystem_devtype(
            monitor.raw(), c"power_supply".as_ptr(), ptr::null(),
        ) })?;
        result(unsafe { sd_device_monitor_attach_event(monitor.raw(), event.raw()) })?;
        let data = ptr::from_ref(changed.as_ref()).cast_mut().cast();
        result(unsafe { sd_device_monitor_start(monitor.raw(), power_changed, data) })?;
        let fd = result(unsafe { sd_event_get_fd(event.raw()) })?;
        Ok(Self { _monitor: monitor, event, changed, fd })
    }

    pub(crate) fn fd(&self) -> RawFd { self.fd }

    pub(crate) fn dispatch(&self) -> io::Result<bool> {
        for _ in 0..16 {
            if result(unsafe { sd_event_run(self.event.raw(), 0) })? == 0 { break; }
        }
        Ok(self.changed.replace(false))
    }
}

pub(crate) fn notify(message: &CStr) -> io::Result<()> {
    result(unsafe { sd_notify(0, message.as_ptr()) }).map(|_| ())
}

pub(crate) struct Stop {
    fd: OwnedFd,
    previous: libc::sigset_t,
}

impl Stop {
    pub(crate) fn open() -> io::Result<Self> {
        let mut mask = MaybeUninit::<libc::sigset_t>::uninit();
        let mut previous = MaybeUninit::<libc::sigset_t>::uninit();
        let fd = unsafe {
            if libc::sigemptyset(mask.as_mut_ptr()) != 0
                || libc::sigaddset(mask.as_mut_ptr(), libc::SIGINT) != 0
                || libc::sigaddset(mask.as_mut_ptr(), libc::SIGTERM) != 0
                || libc::sigprocmask(libc::SIG_BLOCK, mask.as_ptr(), previous.as_mut_ptr()) != 0
            {
                return Err(io::Error::last_os_error());
            }
            libc::signalfd(-1, mask.as_ptr(), libc::SFD_CLOEXEC | libc::SFD_NONBLOCK)
        };
        // A successful mask change initialized the old mask, even if signalfd failed.
        let previous = unsafe { previous.assume_init() };
        if fd < 0 {
            let error = io::Error::last_os_error();
            unsafe { libc::sigprocmask(libc::SIG_SETMASK, &previous, ptr::null_mut()) };
            return Err(error);
        }
        Ok(Self { fd: unsafe { OwnedFd::from_raw_fd(fd) }, previous })
    }

    pub(crate) fn fd(&self) -> RawFd { self.fd.as_raw_fd() }

}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    #[test]
    fn keeps_shutdown_and_irq_wakeups_distinct_without_touch_hardware() {
        assert!(supply_is_fitted(c"qcom-battmgr-usb"));
        assert!(!supply_is_fitted(c"qcom-battmgr-usb-backup"));
        let mut fds = [-1; 2];
        assert_eq!(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) }, 0);
        let reader = unsafe { OwnedFd::from_raw_fd(fds[0]) };
        let mut writer = unsafe { File::from_raw_fd(fds[1]) };
        let no_event = wait(-1, Some(reader.as_raw_fd()), None, None, Some(Duration::ZERO)).unwrap();
        assert!(no_event.timeout && !no_event.interrupt && !no_event.stop);
        writer.write_all(b"event").unwrap();
        let interrupt = wait(-1, Some(reader.as_raw_fd()), None, None, Some(Duration::ZERO)).unwrap();
        assert!(interrupt.interrupt && !interrupt.stop && !interrupt.panel && !interrupt.power);
        let stop = wait(reader.as_raw_fd(), None, None, None, Some(Duration::ZERO)).unwrap();
        assert!(stop.stop && !stop.interrupt && !stop.timeout);
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        let mut signal = MaybeUninit::<libc::signalfd_siginfo>::uninit();
        // Consume shutdown notifications before restoring the original mask.
        for _ in 0..2 {
            unsafe { libc::read(self.fd(), signal.as_mut_ptr().cast(), std::mem::size_of::<libc::signalfd_siginfo>()) };
        }
        unsafe { libc::sigprocmask(libc::SIG_SETMASK, &self.previous, ptr::null_mut()); }
    }
}

pub(crate) struct Ready {
    pub(crate) stop: bool,
    pub(crate) interrupt: bool,
    pub(crate) panel: bool,
    pub(crate) power: bool,
    pub(crate) timeout: bool,
}

pub(crate) fn wait(
    stop: RawFd, interrupt: Option<RawFd>, panel: Option<RawFd>, power: Option<RawFd>, timeout: Option<Duration>,
) -> io::Result<Ready> {
    let mut events = [
        libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: interrupt.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: panel.unwrap_or(-1), events: libc::POLLPRI | libc::POLLERR, revents: 0 },
        libc::pollfd { fd: power.unwrap_or(-1), events: libc::POLLIN, revents: 0 },
    ];
    let started = Instant::now();
    let count = loop {
        let remaining = timeout.map(|value| value.saturating_sub(started.elapsed()));
        let micros = remaining.map(|value| libc::timespec {
            tv_sec: value.as_secs().min(libc::time_t::MAX as u64) as libc::time_t,
            tv_nsec: value.subsec_nanos().into(),
        });
        let pointer = micros.as_ref().map_or(ptr::null(), ptr::from_ref);
        let status = unsafe { libc::ppoll(events.as_mut_ptr(), events.len() as libc::nfds_t, pointer, ptr::null()) };
        if status >= 0 { break status; }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted { return Err(error); }
    };
    let faults = libc::POLLERR | libc::POLLHUP | libc::POLLNVAL;
    if [0, 1, 3].into_iter().any(|index| events[index].revents & faults != 0)
        || events[2].revents & (libc::POLLHUP | libc::POLLNVAL) != 0
    {
        return Err(io::Error::other("Touch event provider failed"));
    }
    Ok(Ready {
        stop: events[0].revents & libc::POLLIN != 0,
        interrupt: events[1].revents & libc::POLLIN != 0,
        panel: events[2].revents & (libc::POLLPRI | libc::POLLERR) != 0,
        power: events[3].revents & libc::POLLIN != 0,
        timeout: count == 0,
    })
}
