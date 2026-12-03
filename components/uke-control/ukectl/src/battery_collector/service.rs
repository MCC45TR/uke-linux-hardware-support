// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr, CString};
use std::io;
use std::path::Path;
use std::ptr::{self, NonNull};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::battery_observer_policy::Demand;
use crate::bus::server::Vtable;
use crate::bus::{Bus, BusError};
use crate::service_event::{result, Event, Handle, SignalMask, Source};

use super::{capabilities, collect, ModelSession};

const BUS_NAME: &CStr = c"org.senemos.Uke.Battery1";
const BUS_PATH: &CStr = c"/org/senemos/Uke/Battery1";
const COLLECTING: &CStr = c"{\"schema_version\":1,\"status\":\"collecting\",\"fields\":{}}";

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_bus_add_object_vtable(bus: Handle, slot: *mut Handle, path: *const c_char, interface: *const c_char,
        table: *const Vtable, userdata: Handle) -> c_int;
    fn sd_bus_request_name(bus: Handle, name: *const c_char, flags: u64) -> c_int;
    fn sd_bus_slot_unref(slot: Handle) -> Handle;
    fn sd_bus_reply_method_return(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_flush(bus: Handle) -> c_int;
}

struct Slot(NonNull<std::ffi::c_void>);

impl Drop for Slot {
    fn drop(&mut self) { unsafe { sd_bus_slot_unref(self.0.as_ptr()); } }
}

type Worker = JoinHandle<(ModelSession, io::Result<String>)>;

struct State {
    snapshot: CString,
    demand: Demand,
    timer: Option<Source>,
    models: Option<ModelSession>,
    pending: Option<Worker>,
    error: Option<io::Error>,
}

impl State {
    fn schedule(&self, wait: Duration) -> io::Result<()> {
        let timer = self.timer.as_ref().ok_or_else(|| io::Error::other("Missing battery service timer"))?;
        let microseconds = wait.as_micros().min(u128::from(u64::MAX)) as u64;
        timer.reschedule_relative(microseconds)
    }

    fn finish_collection(&mut self) -> io::Result<()> {
        if let Some(pending) = self.pending.take() {
            let (models, collected) = pending.join().map_err(|_| io::Error::other("Battery collector stopped unexpectedly"))?;
            self.models = Some(models);
            self.snapshot = CString::new(collected?).map_err(|_| io::Error::other("Invalid battery snapshot JSON"))?;
            self.demand.collected(Instant::now());
        }
        Ok(())
    }
}

struct Service<'a> {
    event: &'a Event,
    capabilities: CString,
    state: RefCell<State>,
}

impl Service<'_> {
    fn raw(&self) -> Handle { std::ptr::from_ref(self).cast_mut().cast() }

    fn tick(&self) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        let now = Instant::now();
        let collecting = state.pending.is_some();
        if state.demand.collect(now, collecting) {
            let mut models = state.models.take().ok_or_else(|| io::Error::other("Missing battery model session"))?;
            let worker = std::thread::Builder::new().name("uke-battery-collect".into()).spawn(move || {
                let report = collect(Path::new("/sys"), &mut models, false).map(|value| value.to_string());
                (models, report)
            })?;
            state.pending = Some(worker);
        }
        if state.pending.as_ref().is_some_and(JoinHandle::is_finished) {
            state.finish_collection()?;
        }
        let now = Instant::now();
        let collecting = state.pending.is_some();
        if state.demand.idle(now, collecting) {
            self.event.exit();
            return Ok(());
        }
        let wait = if collecting { Duration::from_millis(100) } else { state.demand.remaining(now) };
        state.schedule(wait)
    }

    fn stop_with_error(&self, error: io::Error) {
        self.state.borrow_mut().error = Some(error);
        self.event.exit();
    }
}

unsafe extern "C" fn reply_snapshot(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    let service = unsafe { &*data.cast::<Service<'_>>() };
    let mut state = service.state.borrow_mut();
    state.demand.request(Instant::now());
    if let Err(error) = state.schedule(Duration::ZERO) {
        drop(state);
        service.stop_with_error(error);
        return -libc::EIO;
    }
    unsafe { sd_bus_reply_method_return(message, c"s".as_ptr(), state.snapshot.as_ptr()) }
}

unsafe extern "C" fn reply_capabilities(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    let service = unsafe { &*data.cast::<Service<'_>>() };
    let mut state = service.state.borrow_mut();
    state.demand.activity(Instant::now());
    if let Err(error) = state.schedule(Duration::ZERO) {
        drop(state);
        service.stop_with_error(error);
        return -libc::EIO;
    }
    unsafe { sd_bus_reply_method_return(message, c"s".as_ptr(), service.capabilities.as_ptr()) }
}

unsafe extern "C" fn timer(_: Handle, _: u64, data: Handle) -> c_int {
    let service = unsafe { &*data.cast::<Service<'_>>() };
    if let Err(error) = service.tick() {
        service.stop_with_error(error);
    }
    0
}

unsafe extern "C" fn terminate(_: Handle, _: *const libc::signalfd_siginfo, data: Handle) -> c_int {
    let service = unsafe { &*data.cast::<Service<'_>>() };
    service.event.exit();
    0
}

pub(super) fn serve() -> io::Result<()> {
    let _signal_mask = SignalMask::block_termination()?;
    let bus = Bus::open(false).ok_or_else(|| io::Error::other("cannot connect to system bus"))?;
    let event = Event::open()?;
    let _attached = event.attach_bus(&bus)?;
    let service = Service {
        event: &event,
        capabilities: CString::new(capabilities().to_string()).map_err(|_| io::Error::other("Invalid battery capability JSON"))?,
        state: RefCell::new(State {
            snapshot: COLLECTING.to_owned(), demand: Demand::new(Instant::now()), timer: None,
            models: Some(ModelSession::new(Some("/var/lib/uke-battery".into()))), pending: None, error: None,
        }),
    };
    let table = [
        Vtable::start(), Vtable::method(c"GetSnapshot", c"", reply_snapshot),
        Vtable::method(c"GetCapabilities", c"", reply_capabilities), Vtable::end(),
    ];
    let mut slot = ptr::null_mut();
    result(unsafe { sd_bus_add_object_vtable(bus.raw(), &mut slot, BUS_PATH.as_ptr(), BUS_NAME.as_ptr(), table.as_ptr(), service.raw()) })?;
    let _slot = Slot(NonNull::new(slot).ok_or_else(|| io::Error::other("cannot register read-only battery service"))?);
    let _terminate = unsafe { event.signal(libc::SIGTERM, terminate, service.raw()) }?;
    let _interrupt = unsafe { event.signal(libc::SIGINT, terminate, service.raw()) }?;
    service.state.borrow_mut().timer = Some(unsafe { event.monotonic_timer(60_000_000, 1_000, timer, service.raw()) }?);
    result(unsafe { sd_bus_request_name(bus.raw(), BUS_NAME.as_ptr(), 0) })
        .map_err(|_| io::Error::other("cannot register read-only battery service"))?;
    let dispatch = event.run();
    let mut state = service.state.borrow_mut();
    let collected = state.finish_collection();
    dispatch?;
    if let Some(error) = state.error.take() {
        return Err(error);
    }
    collected?;
    if let Some(models) = &mut state.models {
        models.flush();
    }
    // Exiting the attached event loop may already have closed its bus.
    if bus.is_open() {
        unsafe { sd_bus_flush(bus.raw()); }
    }
    Ok(())
}
