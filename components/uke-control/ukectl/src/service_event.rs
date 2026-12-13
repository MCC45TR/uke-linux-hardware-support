// SPDX-License-Identifier: MIT

use std::ffi::{c_char, c_int, c_void, CStr};
use std::io;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};

use crate::bus::Bus;

pub(crate) type Handle = *mut c_void;
type IoHandler = unsafe extern "C" fn(Handle, c_int, u32, Handle) -> c_int;
type TimeHandler = unsafe extern "C" fn(Handle, u64, Handle) -> c_int;
type SignalHandler = unsafe extern "C" fn(Handle, *const libc::signalfd_siginfo, Handle) -> c_int;
type InotifyHandler = unsafe extern "C" fn(Handle, *const libc::inotify_event, Handle) -> c_int;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_event_new(out: *mut Handle) -> c_int;
    fn sd_event_unref(event: Handle) -> Handle;
    fn sd_event_source_unref(source: Handle) -> Handle;
    fn sd_event_add_io(event: Handle, out: *mut Handle, fd: c_int, flags: u32, callback: IoHandler, data: Handle) -> c_int;
    fn sd_event_add_time(event: Handle, out: *mut Handle, clock: libc::clockid_t, usec: u64, accuracy: u64, callback: TimeHandler, data: Handle) -> c_int;
    fn sd_event_add_time_relative(event: Handle, out: *mut Handle, clock: libc::clockid_t, usec: u64, accuracy: u64, callback: TimeHandler, data: Handle) -> c_int;
    fn sd_event_add_signal(event: Handle, out: *mut Handle, signal: c_int, callback: SignalHandler, data: Handle) -> c_int;
    fn sd_event_add_inotify(event: Handle, out: *mut Handle, path: *const c_char, mask: u32,
        callback: InotifyHandler, data: Handle) -> c_int;
    fn sd_event_source_set_time(source: Handle, usec: u64) -> c_int;
    fn sd_event_source_set_time_relative(source: Handle, usec: u64) -> c_int;
    fn sd_event_source_set_enabled(source: Handle, enabled: c_int) -> c_int;
    fn sd_event_exit(event: Handle, code: c_int) -> c_int;
    fn sd_event_loop(event: Handle) -> c_int;
    fn sd_event_set_watchdog(event: Handle, enabled: c_int) -> c_int;
    fn sd_watchdog_enabled(unset: c_int, usec: *mut u64) -> c_int;
    fn sd_notify(unset: c_int, message: *const c_char) -> c_int;
    fn sd_login_monitor_new(kind: *const c_char, out: *mut Handle) -> c_int;
    fn sd_login_monitor_unref(monitor: Handle) -> Handle;
    fn sd_login_monitor_get_fd(monitor: Handle) -> c_int;
    fn sd_login_monitor_get_events(monitor: Handle) -> c_int;
    fn sd_login_monitor_flush(monitor: Handle) -> c_int;
    fn sd_bus_attach_event(bus: Handle, event: Handle, priority: i64) -> c_int;
    fn sd_bus_detach_event(bus: Handle) -> c_int;
}

pub(crate) fn result(status: c_int) -> io::Result<c_int> {
    if status < 0 { Err(io::Error::from_raw_os_error(-status)) } else { Ok(status) }
}

pub(crate) fn watchdog_is_bounded() -> bool {
    let mut interval = 0;
    (unsafe { sd_watchdog_enabled(0, &mut interval) }) > 0 && (1..=2_000_000).contains(&interval)
}

pub(crate) struct SignalMask(libc::sigset_t);

impl SignalMask {
    pub(crate) fn previous(&self) -> &libc::sigset_t { &self.0 }

    pub(crate) fn block_termination() -> io::Result<Self> {
        let mut mask = MaybeUninit::<libc::sigset_t>::uninit();
        let mut previous = MaybeUninit::<libc::sigset_t>::uninit();
        // libc initializes both masks on success. The caller is the service's only thread.
        if unsafe {
            libc::sigemptyset(mask.as_mut_ptr()) != 0
                || libc::sigaddset(mask.as_mut_ptr(), libc::SIGTERM) != 0
                || libc::sigaddset(mask.as_mut_ptr(), libc::SIGINT) != 0
                || libc::sigprocmask(libc::SIG_BLOCK, mask.as_ptr(), previous.as_mut_ptr()) != 0
        } {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { previous.assume_init() }))
    }
}

impl Drop for SignalMask {
    fn drop(&mut self) { unsafe { libc::sigprocmask(libc::SIG_SETMASK, &self.0, ptr::null_mut()); } }
}

pub(crate) struct Event(NonNull<c_void>);

pub(crate) struct BusAttachment<'a>(&'a Bus);

impl Drop for BusAttachment<'_> {
    fn drop(&mut self) {
        unsafe { sd_bus_detach_event(self.0.raw()); }
    }
}

impl Event {
    pub(crate) fn open() -> io::Result<Self> {
        let mut handle = ptr::null_mut();
        result(unsafe { sd_event_new(&mut handle) })?;
        NonNull::new(handle).map(Self).ok_or_else(|| io::Error::other("Missing event loop"))
    }

    pub(crate) fn raw(&self) -> Handle { self.0.as_ptr() }

    pub(crate) fn attach_bus<'a>(&'a self, bus: &'a Bus) -> io::Result<BusAttachment<'a>> {
        result(unsafe { sd_bus_attach_event(bus.raw(), self.raw(), 0) })?;
        Ok(BusAttachment(bus))
    }

    pub(crate) fn enable_watchdog(&self) -> io::Result<()> {
        result(unsafe { sd_event_set_watchdog(self.raw(), 1) })?;
        Ok(())
    }

    pub(crate) fn announce_ready(&self) {
        unsafe { sd_notify(0, c"READY=1".as_ptr()); }
    }

    pub(crate) fn run(&self) -> io::Result<()> {
        let code = result(unsafe { sd_event_loop(self.raw()) })?;
        if code != 0 { return Err(io::Error::other("Motion event loop stopped after an error")); }
        Ok(())
    }

    pub(crate) fn exit(&self) {
        unsafe { sd_event_exit(self.raw(), 0); }
    }

    // The caller must keep callback state and registered file descriptors alive until the source drops.
    pub(crate) unsafe fn io(&self, fd: c_int, flags: u32, callback: IoHandler, data: Handle) -> io::Result<Source> {
        let mut handle = ptr::null_mut();
        result(unsafe { sd_event_add_io(self.raw(), &mut handle, fd, flags, callback, data) })?;
        Source::new(handle)
    }

    pub(crate) unsafe fn timer(&self, relative: bool, usec: u64, callback: TimeHandler, data: Handle) -> io::Result<Source> {
        let mut handle = ptr::null_mut();
        let register = if relative { sd_event_add_time_relative } else { sd_event_add_time };
        result(unsafe { register(self.raw(), &mut handle, libc::CLOCK_BOOTTIME, usec, 1_000, callback, data) })?;
        Source::new(handle)
    }

    pub(crate) unsafe fn realtime_alarm(&self, usec: u64, callback: TimeHandler, data: Handle) -> io::Result<Source> {
        let mut handle = ptr::null_mut();
        result(unsafe {
            sd_event_add_time(self.raw(), &mut handle, libc::CLOCK_REALTIME_ALARM, usec, 1_000, callback, data)
        })?;
        Source::new(handle)
    }

    pub(crate) unsafe fn monotonic_timer(&self, usec: u64, accuracy: u64, callback: TimeHandler, data: Handle)
        -> io::Result<Source>
    {
        let mut handle = ptr::null_mut();
        result(unsafe {
            sd_event_add_time_relative(self.raw(), &mut handle, libc::CLOCK_MONOTONIC, usec, accuracy, callback, data)
        })?;
        Source::new(handle)
    }

    pub(crate) unsafe fn signal(&self, number: c_int, callback: SignalHandler, data: Handle) -> io::Result<Source> {
        let mut handle = ptr::null_mut();
        result(unsafe { sd_event_add_signal(self.raw(), &mut handle, number, callback, data) })?;
        Source::new(handle)
    }

    // The callback state must outlive the returned source.
    pub(crate) unsafe fn inotify(&self, path: &CStr, mask: u32, callback: InotifyHandler, data: Handle) -> io::Result<Source> {
        let mut handle = ptr::null_mut();
        result(unsafe { sd_event_add_inotify(self.raw(), &mut handle, path.as_ptr(), mask, callback, data) })?;
        Source::new(handle)
    }
}

impl Drop for Event {
    fn drop(&mut self) { unsafe { sd_event_unref(self.raw()); } }
}

pub(crate) struct Source(NonNull<c_void>);

impl Source {
    fn new(raw: Handle) -> io::Result<Self> {
        NonNull::new(raw).map(Self).ok_or_else(|| io::Error::other("Missing event source"))
    }

    pub(crate) fn reschedule(&self, usec: u64) -> io::Result<()> {
        result(unsafe { sd_event_source_set_time(self.0.as_ptr(), usec) })?;
        result(unsafe { sd_event_source_set_enabled(self.0.as_ptr(), -1) })?;
        Ok(())
    }

    pub(crate) fn reschedule_relative(&self, usec: u64) -> io::Result<()> {
        result(unsafe { sd_event_source_set_time_relative(self.0.as_ptr(), usec) })?;
        result(unsafe { sd_event_source_set_enabled(self.0.as_ptr(), -1) })?;
        Ok(())
    }
}

impl Drop for Source {
    fn drop(&mut self) { unsafe { sd_event_source_unref(self.0.as_ptr()); } }
}

pub(crate) struct LoginMonitor(NonNull<c_void>);

impl LoginMonitor {
    pub(crate) fn open() -> io::Result<Self> {
        let mut handle = ptr::null_mut();
        result(unsafe { sd_login_monitor_new(c"session".as_ptr(), &mut handle) })?;
        NonNull::new(handle).map(Self).ok_or_else(|| io::Error::other("Missing login monitor"))
    }

    pub(crate) fn fd_and_events(&self) -> io::Result<(c_int, u32)> {
        let fd = result(unsafe { sd_login_monitor_get_fd(self.0.as_ptr()) })?;
        let events = result(unsafe { sd_login_monitor_get_events(self.0.as_ptr()) })?;
        Ok((fd, events as u32))
    }

    pub(crate) fn flush(&self) { unsafe { sd_login_monitor_flush(self.0.as_ptr()); } }
}

impl Drop for LoginMonitor {
    fn drop(&mut self) { unsafe { sd_login_monitor_unref(self.0.as_ptr()); } }
}
