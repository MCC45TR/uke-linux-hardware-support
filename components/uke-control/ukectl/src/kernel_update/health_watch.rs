// SPDX-License-Identifier: MIT
// Observe ADSP and updater state changes without an idle polling timer.

use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, CStr};
use std::fs::File;
use std::io;
use std::path::Path;
use std::ptr::{self, NonNull};

use crate::boot_notice::{self, Outcome};
use crate::install_profile::stored::{lock_file, Directory};
use crate::service_event::{self, Event, Handle};

use super::health::{self, Failure, Report};
use super::health_view;
use super::policy::Rollback;
use super::policy_store;

const CONFIG: &CStr = c"/etc/senemos";
const STATE: &CStr = c"/var/lib/senemos/kernel-update";
const NOTICES: &CStr = c"/var/lib/senemos/kernel-notifications";

type DeviceHandler = unsafe extern "C" fn(Handle, Handle, Handle) -> c_int;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_device_monitor_new(out: *mut Handle) -> c_int;
    fn sd_device_monitor_unref(monitor: Handle) -> Handle;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(monitor: Handle, subsystem: *const c_char, devtype: *const c_char) -> c_int;
    fn sd_device_monitor_attach_event(monitor: Handle, event: Handle) -> c_int;
    fn sd_device_monitor_start(monitor: Handle, callback: DeviceHandler, packet: Handle) -> c_int;
    fn sd_device_get_subsystem(device: Handle, out: *mut *const c_char) -> c_int;
    fn sd_device_get_sysattr_value(device: Handle, key: *const c_char, out: *mut *const c_char) -> c_int;
    fn sd_device_get_property_value(device: Handle, key: *const c_char, out: *mut *const c_char) -> c_int;
}

struct Monitor<'a> {
    handle: NonNull<std::ffi::c_void>,
    _event: &'a Event,
}

impl<'a> Monitor<'a> {
    // The callback's retained context must outlive this monitor.
    unsafe fn open(event: &'a Event, subsystems: &[&CStr], handler: DeviceHandler, context: Handle) -> io::Result<Self> {
        let mut handle = ptr::null_mut();
        service_event::result(unsafe { sd_device_monitor_new(&mut handle) })?;
        let handle = NonNull::new(handle).ok_or_else(|| io::Error::other("Missing remoteproc monitor"))?;
        let monitor = Self { handle, _event: event };
        let raw = monitor.handle.as_ptr();
        unsafe {
            for subsystem in subsystems {
                service_event::result(sd_device_monitor_filter_add_match_subsystem_devtype(raw, subsystem.as_ptr(), ptr::null()))?;
            }
            service_event::result(sd_device_monitor_attach_event(raw, event.raw()))?;
            service_event::result(sd_device_monitor_start(raw, handler, context))?;
        }
        Ok(monitor)
    }
}

impl Drop for Monitor<'_> {
    fn drop(&mut self) { unsafe { sd_device_monitor_unref(self.handle.as_ptr()); } }
}

unsafe fn device_crashed(device: Handle) -> bool {
    let mut subsystem = ptr::null();
    let mut name = ptr::null();
    let mut event = ptr::null();
    // Strings belong to the sd_device passed to this callback.
    unsafe {
        if device.is_null()
            || sd_device_get_subsystem(device, &mut subsystem) < 0
            || sd_device_get_sysattr_value(device, c"name".as_ptr(), &mut name) < 0
            || sd_device_get_property_value(device, c"RPROC_EVENT".as_ptr(), &mut event) < 0
            || subsystem.is_null() || name.is_null() || event.is_null()
        {
            return false;
        }
        health::adsp_crash_event(
            CStr::from_ptr(subsystem).to_str().unwrap_or_default(),
            CStr::from_ptr(name).to_str().unwrap_or_default(),
            CStr::from_ptr(event).to_str().unwrap_or_default(),
        )
    }
}

// The callback supplies a complete kernel inotify record followed by its name.
unsafe fn inotify_matches(change: *const libc::inotify_event, matches: impl FnOnce(&str) -> bool) -> bool {
    let Some(header) = (unsafe { change.as_ref() }) else { return false };
    let length = header.len as usize;
    if !(1..=4096).contains(&length) { return false; }
    let name = unsafe { std::slice::from_raw_parts(change.add(1).cast::<u8>(), length) };
    CStr::from_bytes_until_nul(name).ok().and_then(|name| name.to_str().ok()).is_some_and(matches)
}

struct Runtime<'a> {
    event: &'a Event,
    config: &'a Directory,
    state: &'a Directory,
    release: &'a str,
    boot: &'a str,
    crashed: Cell<bool>,
    unknown_reported: Cell<bool>,
    off_reported: Cell<bool>,
    pending: RefCell<Option<File>>,
    failure: RefCell<Option<Failure>>,
}

impl Runtime<'_> {
    fn emit(&self, mode: Rollback, reason: &str, critical: bool, authority: bool) {
        eprint!("{}", Report {
            verdict: if critical { "rejected" } else { "unavailable" }, kernel: self.release,
            mode, detail: reason, observation: !authority, critical,
        }.line());
    }

    fn persist(&self) -> io::Result<bool> {
        let mut pending = self.pending.borrow_mut();
        if pending.is_none() {
            *pending = Some(self.state.file(c"lock", libc::O_RDWR)?);
        }
        let lock = pending.as_ref().expect("runtime lock was opened");
        match lock_file(lock, false) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
            Err(error) => return Err(error),
        }
        let _lock = pending.take();
        if policy_store::read_rollback(self.config)? == Rollback::Off {
            return Ok(false);
        }
        policy_store::record_critical(self.state, self.release, self.boot)?;
        Ok(true)
    }

    fn check(&self) -> Result<(), Failure> {
        let mut latched = self.crashed.get();
        let observed = health::platform(Path::new("/"), &mut latched);
        self.crashed.set(latched);
        let Err(failure) = observed else {
            self.unknown_reported.set(false);
            return Ok(());
        };
        if !failure.critical() && self.unknown_reported.get() {
            return Ok(());
        }
        let ordinary = |error: io::Error| Failure::Ordinary(error.to_string());
        let mode = policy_store::read_rollback(self.config).map_err(ordinary)?;
        if !failure.critical() {
            self.emit(mode, failure.reason(), false, false);
            self.unknown_reported.set(true);
        } else if mode == Rollback::Off {
            if !self.off_reported.replace(true) {
                self.emit(mode, failure.reason(), true, false);
            }
        } else if self.persist().map_err(ordinary)? {
            self.emit(mode, failure.reason(), true, true);
            return Err(failure);
        }
        Ok(())
    }

    fn probe(&self) {
        if let Err(error) = self.check() {
            self.failure.replace(Some(error));
            self.event.exit();
        }
    }
}

unsafe extern "C" fn runtime_device(_: Handle, device: Handle, data: Handle) -> c_int {
    let context = unsafe { &*data.cast::<Runtime<'_>>() };
    if unsafe { device_crashed(device) } {
        context.crashed.set(true);
    }
    context.probe();
    0
}

unsafe extern "C" fn runtime_state(_: Handle, change: *const libc::inotify_event, data: Handle) -> c_int {
    let context = unsafe { &*data.cast::<Runtime<'_>>() };
    if unsafe { inotify_matches(change, |name| health::state_event(name, context.pending.borrow().is_some())) } {
        context.probe();
    }
    0
}

pub(super) fn monitor(config: &Directory, state: &Directory, release: &str, boot: &str) -> Result<(), Failure> {
    let ordinary = |error: io::Error| Failure::Ordinary(error.to_string());
    let event = Event::open().map_err(ordinary)?;
    let context = Runtime {
        event: &event, config, state, release, boot, crashed: Cell::new(false), unknown_reported: Cell::new(false),
        off_reported: Cell::new(false), pending: RefCell::new(None), failure: RefCell::new(None),
    };
    let data = std::ptr::from_ref(&context).cast_mut().cast();
    let _monitor = unsafe { Monitor::open(&event, &[c"remoteproc", c"devcoredump"], runtime_device, data) }.map_err(ordinary)?;
    let mask = libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE;
    let _config = unsafe { event.inotify(CONFIG, mask, runtime_state, data) }.map_err(ordinary)?;
    let _state = unsafe { event.inotify(STATE, mask, runtime_state, data) }.map_err(ordinary)?;
    println!("Critical runtime monitor armed; blocking on remoteproc/coredump and policy/state events, no timer or DSP polling");
    match std::fs::read_dir("/sys/class/remoteproc") {
        Ok(entries) => {
            for entry in entries.flatten() {
                let path = entry.path();
                if super::device::text(&path.join("name"), 129).as_deref() == Ok("adsp\n")
                    && !path.join("crash_count").exists()
                {
                    eprintln!("Early ADSP crash history unavailable on this kernel; event and state monitoring remain active");
                }
            }
        }
        Err(_) => eprintln!("ADSP crash history availability is unknown; event monitoring remains active"),
    }
    context.probe();
    if let Some(failure) = context.failure.borrow_mut().take() {
        return Err(failure);
    }
    event.announce_ready();
    event.run().map_err(ordinary)?;
    let failure = context.failure.borrow_mut().take();
    failure.map_or(Ok(()), Err)
}

struct PowerWait<'a> {
    event: &'a Event,
    ready: Cell<bool>,
    failure: RefCell<Option<String>>,
}

impl PowerWait<'_> {
    fn observe(&self) {
        match super::guard::staging_power_ready() {
            Ok(false) => return,
            Ok(true) => self.ready.set(true),
            Err(error) => { self.failure.replace(Some(error)); }
        }
        self.event.exit();
    }
}

unsafe extern "C" fn staging_power(_: Handle, _: Handle, data: Handle) -> c_int {
    let context = unsafe { &*data.cast::<PowerWait<'_>>() };
    context.observe();
    0
}

pub(super) fn wait_for_staging_power() -> Result<(), super::acceptance::Error> {
    let event = Event::open()?;
    let context = PowerWait { event: &event, ready: Cell::new(false), failure: RefCell::new(None) };
    let data = std::ptr::from_ref(&context).cast_mut().cast();
    let _monitor = unsafe { Monitor::open(&event, &[c"power_supply"], staging_power, data) }?;
    // Events can arrive as the old staging attempt releases its lock.
    // Subscribe first and read the current power state again before sleeping.
    context.observe();
    event.run()?;
    if let Some(error) = context.failure.borrow_mut().take() {
        return Err(error.into());
    }
    super::transaction::require(context.ready.get(), "Staging power monitor stopped without an admission event")?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Wait { Fallback, Approved, Critical }

struct Window<'a> {
    event: &'a Event,
    crashed: Cell<bool>,
}

impl Window<'_> {
    fn critical(&self) -> bool {
        let mut latched = self.crashed.get();
        let critical = health::platform(Path::new("/"), &mut latched).is_err_and(|error| error.critical());
        self.crashed.set(latched);
        critical
    }
}

unsafe extern "C" fn notice_device(_: Handle, device: Handle, data: Handle) -> c_int {
    let window = unsafe { &*data.cast::<Window<'_>>() };
    if unsafe { device_crashed(device) } {
        window.crashed.set(true);
    }
    if window.critical() { window.event.exit(); }
    0
}

unsafe extern "C" fn notice_changed(_: Handle, change: *const libc::inotify_event, data: Handle) -> c_int {
    let window = unsafe { &*data.cast::<Window<'_>>() };
    if unsafe { inotify_matches(change, |name| name == "current") } {
        window.event.exit();
    }
    0
}

unsafe extern "C" fn notice_timeout(_: Handle, _: u64, data: Handle) -> c_int {
    let window = unsafe { &*data.cast::<Window<'_>>() };
    window.event.exit();
    0
}

fn wait_for_notice(boot: &str, release: &str) -> io::Result<Wait> {
    let current = || boot_notice::current_outcome(boot, release);
    if current() != Some(Outcome::RollbackPending) || !crate::login::foreground_graphical_user() {
        return Ok(Wait::Fallback);
    }
    if health::platform(Path::new("/"), &mut false).is_err_and(|error| error.critical()) {
        return Ok(Wait::Critical);
    }
    if !health_view::display_enabled(Path::new("/sys/class/drm"))? {
        println!("No enabled display for the fallback notification. Continuing automatic fallback");
        return Ok(Wait::Fallback);
    }
    let event = Event::open()?;
    let window = Window { event: &event, crashed: Cell::new(false) };
    let data = std::ptr::from_ref(&window).cast_mut().cast();
    let _monitor = unsafe { Monitor::open(&event, &[c"remoteproc", c"devcoredump"], notice_device, data) }?;
    let _notice = unsafe { event.inotify(NOTICES, libc::IN_MOVED_TO, notice_changed, data) }?;
    let _timer = unsafe { event.timer(true, 45_000_000, notice_timeout, data) }?;
    if window.critical() { return Ok(Wait::Critical); }
    if current() == Some(Outcome::RollbackPending) {
        println!("Waiting up to 45 seconds for the active desktop fallback notification");
        event.run()?;
    }
    if window.critical() { return Ok(Wait::Critical); }
    Ok(if current().is_some_and(Outcome::approved) { Wait::Approved } else { Wait::Fallback })
}

pub(super) fn await_notice(boot: &str, release: &str) -> Wait {
    wait_for_notice(boot, release).unwrap_or_else(|error| {
        eprintln!("Fallback notification window unavailable: {error}");
        Wait::Fallback
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;
    use std::ffi::CString;

    #[test]
    fn watches_atomic_notice_rename_on_the_same_event_loop_as_the_deadline() {
        let scratch = Scratch::new();
        let path = CString::new(scratch.0.as_os_str().as_encoded_bytes()).unwrap();
        let event = Event::open().unwrap();
        let window = Window { event: &event, crashed: Cell::new(false) };
        let data = std::ptr::from_ref(&window).cast_mut().cast();
        let _source = unsafe { event.inotify(&path, libc::IN_MOVED_TO, notice_changed, data) }.unwrap();
        let stopped = Cell::new(0);
        struct Timeout<'a>(&'a Event, &'a Cell<i32>);
        let timeout = Timeout(&event, &stopped);
        let timeout_data = std::ptr::from_ref(&timeout).cast_mut().cast();
        unsafe extern "C" fn fail(_: Handle, _: u64, data: Handle) -> c_int {
            let timeout = unsafe { &*data.cast::<Timeout<'_>>() };
            timeout.1.set(1);
            timeout.0.exit();
            0
        }
        let _timer = unsafe { event.timer(true, 2_000_000, fail, timeout_data) }.unwrap();
        std::fs::write(scratch.0.join("pending"), b"notice").unwrap();
        std::fs::rename(scratch.0.join("pending"), scratch.0.join("current")).unwrap();
        event.run().unwrap();
        assert_eq!(stopped.get(), 0);
    }
}
