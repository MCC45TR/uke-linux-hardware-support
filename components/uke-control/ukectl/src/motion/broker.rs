// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{c_char, c_int, CStr, CString};
use std::io;
use std::ptr::{self, NonNull};
use std::time::Duration;

use crate::bus::server::{Callback, Vtable};
use crate::bus::{Bus, BusError, Message};
use crate::login;
use crate::service_event::{self as event, Event, Handle, LoginMonitor, SignalMask, Source};

use super::iio::{self, Iio};
use super::sample::Snapshot;

const NAME: &CStr = c"org.senemos.Uke.Motion1";
const PATH: &CStr = c"/org/senemos/Uke/Motion1";
const POSTURE: &CStr = c"PostureChanged";
const DENIED: &CStr = c"org.freedesktop.DBus.Error.AccessDenied";
const LIMITS: &CStr = c"org.freedesktop.DBus.Error.LimitsExceeded";
const DISCONNECTED: &CStr = c"org.freedesktop.DBus.Error.Disconnected";
const LEASE_LIMIT: usize = 64;
const REQUEST_LIMIT: usize = 8;
const EUID_CREDS: u64 = 1 << 4;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_bus_flush(bus: Handle) -> c_int;
    fn sd_bus_slot_unref(slot: Handle) -> Handle;
    fn sd_bus_add_object_vtable(bus: Handle, out: *mut Handle, path: *const c_char, interface: *const c_char,
        table: *const Vtable, data: Handle) -> c_int;
    fn sd_bus_match_signal(bus: Handle, out: *mut Handle, sender: *const c_char, path: *const c_char,
        interface: *const c_char, member: *const c_char, handler: Callback, data: Handle) -> c_int;
    fn sd_bus_request_name(bus: Handle, name: *const c_char, flags: u64) -> c_int;
    fn sd_bus_error_set_const(error: *mut BusError, name: *const c_char, text: *const c_char) -> c_int;
    fn sd_bus_reply_method_return(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_reply_method_errorf(message: Handle, name: *const c_char, text: *const c_char, ...) -> c_int;
    fn sd_bus_message_get_sender(message: Handle) -> *const c_char;
    fn sd_bus_query_sender_creds(message: Handle, mask: u64, out: *mut Handle) -> c_int;
    fn sd_bus_creds_get_euid(creds: Handle, uid: *mut libc::uid_t) -> c_int;
    fn sd_bus_creds_unref(creds: Handle) -> Handle;
    fn sd_bus_message_new_method_call(bus: Handle, out: *mut Handle, destination: *const c_char,
        path: *const c_char, interface: *const c_char, method: *const c_char) -> c_int;
    fn sd_bus_message_new_signal(bus: Handle, out: *mut Handle, path: *const c_char,
        interface: *const c_char, member: *const c_char) -> c_int;
    fn sd_bus_message_set_destination(message: Handle, destination: *const c_char) -> c_int;
    fn sd_bus_message_append(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_message_read(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_message_has_signature(message: Handle, signature: *const c_char) -> c_int;
    fn sd_bus_message_is_method_error(message: Handle, name: *const c_char) -> c_int;
    fn sd_bus_message_enter_container(message: Handle, kind: c_char, signature: *const c_char) -> c_int;
    fn sd_bus_call_async(bus: Handle, out: *mut Handle, message: Handle, handler: Callback, data: Handle, timeout: u64) -> c_int;
    fn sd_bus_send(bus: Handle, message: Handle, cookie: *mut u64) -> c_int;
}

struct Slot(NonNull<std::ffi::c_void>);

impl Slot {
    fn register(operation: impl FnOnce(*mut Handle) -> c_int) -> io::Result<Self> {
        let mut slot = ptr::null_mut();
        event::result(operation(&mut slot))?;
        NonNull::new(slot).map(Self).ok_or_else(|| io::Error::other("Missing Motion bus slot"))
    }
}

impl Drop for Slot {
    fn drop(&mut self) { unsafe { sd_bus_slot_unref(self.0.as_ptr()); } }
}

struct Authorization {
    // The slot must be cancelled before freeing its callback context.
    _slot: Slot,
    _cookie: Box<Cookie>,
}

struct Cookie { service: Handle, sender: CString }

struct Pending {
    authorization: Option<Authorization>,
    uid: libc::uid_t,
    calls: Vec<Message>,
}

#[derive(Default)]
struct State {
    io: Option<Source>,
    expiry: Option<Source>,
    idle: Option<Source>,
    sensor: Iio,
    pending: BTreeMap<CString, Pending>,
    leases: BTreeMap<CString, libc::uid_t>,
    suspended: bool,
    stopping: bool,
}

struct Service<'a> {
    event: &'a Event,
    bus: &'a Bus,
    login: Option<LoginMonitor>,
    active: fn(libc::uid_t) -> bool,
    state: RefCell<State>,
}

impl State {
    fn current(&self) -> Option<Snapshot> {
        if self.suspended || self.stopping { None } else { self.sensor.current() }
    }

    fn start_sensor(&mut self, service: &Service<'_>) {
        if self.io.is_some() || !self.sensor.start() { return; }
        let (Some(fd), Some(deadline)) = (self.sensor.reader(), self.sensor.deadline()) else {
            self.stop_sensor();
            return;
        };
        let events = (libc::EPOLLIN | libc::EPOLLERR | libc::EPOLLHUP) as u32;
        // Service owns the only acquisition reader and these sources are dropped before it.
        let fd_source = unsafe { service.event.io(fd, events, sensor_ready, service.raw()) };
        if let Ok(io) = fd_source {
            self.io = Some(io);
            if let Ok(expiry) = unsafe { service.event.timer(false, deadline, sample_expired, service.raw()) } {
                self.expiry = Some(expiry);
                return;
            }
        }
        self.stop_sensor();
    }

    fn stop_sensor(&mut self) {
        self.io = None;
        self.expiry = None;
        self.sensor.stop();
    }

    fn unused(&self, service: &Service<'_>) {
        if self.pending.is_empty() && self.leases.is_empty() {
            unsafe { sd_bus_flush(service.bus.raw()); }
            service.event.exit();
        }
    }

    fn release(&mut self, sender: &CStr, service: &Service<'_>) {
        let pending = self.pending.remove(sender);
        let had_pending = pending.is_some();
        if let Some(pending) = pending { reject(pending, DISCONNECTED, c"Motion claim released"); }
        let leased = self.leases.remove(sender).is_some();
        if leased && self.leases.is_empty() { self.stop_sensor(); }
        if had_pending || leased { self.unused(service); }
    }

    fn resolve(&mut self, sender: CString, allowed: bool, service: &Service<'_>) {
        let Some(pending) = self.pending.remove(&sender) else { return; };
        if allowed && !self.stopping && (service.active)(pending.uid) {
            let first = self.leases.is_empty();
            self.leases.insert(sender, pending.uid);
            if first && !self.suspended { self.start_sensor(service); }
            let sample = self.current();
            for call in &pending.calls { reply(call.raw(), sample); }
        } else {
            reject(pending, DENIED, c"Motion observation requires an active local session");
        }
        self.unused(service);
    }

    fn publish(&self, sample: Option<Snapshot>, service: &Service<'_>) {
        let admitted = sample.filter(|_| !self.suspended && !self.stopping);
        for sender in self.leases.keys() { service.notify(sender, admitted); }
    }

    fn revalidate(&mut self, service: &Service<'_>) {
        let expired: Vec<_> = self.leases.iter().filter(|(_, uid)| !(service.active)(**uid))
            .map(|(sender, _)| sender.clone()).collect();
        for sender in expired {
            service.notify(&sender, None);
            self.release(&sender, service);
        }
    }

    fn suspend(&mut self, suspended: bool, service: &Service<'_>) {
        if self.suspended == suspended { return; }
        self.suspended = suspended;
        if suspended {
            self.stop_sensor();
            self.publish(None, service);
        } else {
            self.revalidate(service);
            if !self.leases.is_empty() { self.start_sensor(service); }
        }
    }

    fn stop(&mut self, service: &Service<'_>) {
        if self.stopping { return; }
        self.stopping = true;
        self.idle = None;
        for (_, pending) in std::mem::take(&mut self.pending) {
            reject(pending, DISCONNECTED, c"Motion service stopped");
        }
        self.stop_sensor();
        self.publish(None, service);
        self.leases.clear();
    }
}

fn reject(pending: Pending, name: &CStr, message: &CStr) {
    let Pending { authorization, calls, .. } = pending;
    drop(authorization);
    for call in calls { unsafe { sd_bus_reply_method_errorf(call.raw(), name.as_ptr(), message.as_ptr()); } }
}

fn payload(sample: Option<Snapshot>) -> (c_int, f64, u64) {
    sample.filter(|value| value.timestamp_usec != 0 && (0.0..=180.0).contains(&value.inclination))
        .map_or((0, 0.0, 0), |value| (1, value.inclination, value.timestamp_usec))
}

fn reply(call: Handle, sample: Option<Snapshot>) -> c_int {
    let (known, inclination, timestamp) = payload(sample);
    // The variadic arguments use the widths dictated by the D-Bus signature.
    unsafe { sd_bus_reply_method_return(call, c"bdt".as_ptr(), known, inclination, timestamp) }
}

impl Service<'_> {
    fn raw(&self) -> Handle { (self as *const Self).cast_mut().cast() }

    fn authorize(&self, sender: &CStr) -> io::Result<Authorization> {
        let mut raw = ptr::null_mut();
        let authority = c"org.freedesktop.PolicyKit1.Authority";
        // The call is scoped to the sender's unique bus name and cannot prompt interactively.
        event::result(unsafe { sd_bus_message_new_method_call(self.bus.raw(), &mut raw,
            c"org.freedesktop.PolicyKit1".as_ptr(), c"/org/freedesktop/PolicyKit1/Authority".as_ptr(),
            authority.as_ptr(), c"CheckAuthorization".as_ptr()) })?;
        let call = unsafe { Message::owned(raw) }.ok_or_else(|| io::Error::other("Missing authorization request"))?;
        event::result(unsafe { sd_bus_message_append(call.raw(), c"(sa{sv})sa{ss}us".as_ptr(),
            c"system-bus-name".as_ptr(), 1 as c_int, c"name".as_ptr(), c"s".as_ptr(), sender.as_ptr(),
            c"org.senemos.uke.motion.observe".as_ptr(), 0 as c_int, 0_u32, c"".as_ptr()) })?;
        let mut cookie = Box::new(Cookie { service: self.raw(), sender: sender.to_owned() });
        let data = (&mut *cookie as *mut Cookie).cast();
        let slot = Slot::register(|out| unsafe { sd_bus_call_async(self.bus.raw(), out, call.raw(), authorized, data, 1_000_000) })?;
        Ok(Authorization { _slot: slot, _cookie: cookie })
    }

    fn notify(&self, recipient: &CStr, sample: Option<Snapshot>) {
        let mut raw = ptr::null_mut();
        if unsafe { sd_bus_message_new_signal(self.bus.raw(), &mut raw, PATH.as_ptr(), NAME.as_ptr(), POSTURE.as_ptr()) } < 0 {
            return;
        }
        let Some(signal) = (unsafe { Message::owned(raw) }) else { return; };
        let (known, inclination, timestamp) = payload(sample);
        // A destination is always attached before sending this lease's view.
        unsafe {
            if sd_bus_message_set_destination(signal.raw(), recipient.as_ptr()) >= 0
                && sd_bus_message_append(signal.raw(), c"bdt".as_ptr(), known, inclination, timestamp) >= 0
            {
                sd_bus_send(self.bus.raw(), signal.raw(), ptr::null_mut());
            }
        }
    }

    fn watch_bus(&self, sender: &CStr, path: &CStr, interface: &CStr, member: &CStr, callback: Callback) -> io::Result<Slot> {
        Slot::register(|out| unsafe { sd_bus_match_signal(self.bus.raw(), out, sender.as_ptr(), path.as_ptr(),
            interface.as_ptr(), member.as_ptr(), callback, self.raw()) })
    }
}

fn sender(message: Handle) -> Option<CString> {
    let raw = unsafe { sd_bus_message_get_sender(message) };
    if raw.is_null() { return None; }
    // sd-bus lends a valid string for the lifetime of the message reference.
    let name = unsafe { CStr::from_ptr(raw) };
    name.to_bytes().starts_with(b":").then(|| name.to_owned())
}

fn uid(message: Handle) -> Option<libc::uid_t> {
    let mut creds = ptr::null_mut();
    let mut uid = 0;
    let status = unsafe { sd_bus_query_sender_creds(message, EUID_CREDS, &mut creds) };
    let admitted = status >= 0 && !creds.is_null() && unsafe { sd_bus_creds_get_euid(creds, &mut uid) } >= 0;
    unsafe { sd_bus_creds_unref(creds); }
    admitted.then_some(uid)
}

fn error(out: *mut BusError, name: &CStr, text: &CStr) -> c_int {
    // The bus server supplies the writable out-parameter for the current method call.
    unsafe { sd_bus_error_set_const(out, name.as_ptr(), text.as_ptr()) }
}

fn with_state(data: Handle, run: impl FnOnce(&Service<'_>, &mut State) -> c_int) -> c_int {
    // Callback registration stays scoped within run(), or within a pending slot.
    let service = unsafe { &*data.cast::<Service<'_>>() };
    let Ok(mut state) = service.state.try_borrow_mut() else { return -libc::EBUSY; };
    run(service, &mut state)
}

unsafe extern "C" fn claim(message: Handle, data: Handle, out: *mut BusError) -> c_int {
    with_state(data, |service, state| {
        let Some(name) = sender(message).filter(|_| !state.stopping) else {
            return error(out, DENIED, c"Motion claim unavailable");
        };
        if let Some(&uid) = state.leases.get(&name) {
            if !(service.active)(uid) {
                state.release(&name, service);
                return error(out, DENIED, c"Inactive local session");
            }
            return reply(message, state.current());
        }
        if let Some(pending) = state.pending.get_mut(&name) {
            if pending.calls.len() >= REQUEST_LIMIT { return error(out, LIMITS, c"Too many pending claims"); }
            let Some(call) = (unsafe { Message::retain(message) }) else { return -libc::ENOMEM; };
            pending.calls.push(call);
            return 1;
        }
        if state.pending.len() + state.leases.len() >= LEASE_LIMIT {
            return error(out, LIMITS, c"Motion lease limit reached");
        }
        let Some(uid) = uid(message).filter(|uid| (service.active)(*uid)) else {
            return error(out, DENIED, c"Only an active local session may observe posture");
        };
        let Some(call) = (unsafe { Message::retain(message) }) else { return -libc::ENOMEM; };
        let authorization = service.authorize(&name).ok();
        let requested = authorization.is_some();
        state.pending.insert(name.clone(), Pending { authorization, uid, calls: vec![call] });
        if requested { state.idle = None; } else { state.release(&name, service); }
        1
    })
}

unsafe extern "C" fn authorized(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    // Copy the sender before resolve() removes the owning async slot and its cookie.
    let (service, sender) = {
        let cookie = unsafe { &*data.cast::<Cookie>() };
        (cookie.service, cookie.sender.clone())
    };
    let (mut allowed, mut challenge): (c_int, c_int) = (0, 0);
    let accepted = unsafe {
        sd_bus_message_is_method_error(message, ptr::null()) == 0
            && sd_bus_message_has_signature(message, c"(bba{ss})".as_ptr()) > 0
            && sd_bus_message_enter_container(message, b'r' as c_char, c"bba{ss}".as_ptr()) > 0
            && sd_bus_message_read(message, c"bb".as_ptr(), &mut allowed as *mut c_int, &mut challenge as *mut c_int) > 0
    };
    with_state(service, |service, state| {
        state.resolve(sender, accepted && allowed != 0 && challenge == 0, service);
        0
    })
}

unsafe extern "C" fn release(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    with_state(data, |service, state| {
        let sent = unsafe { sd_bus_reply_method_return(message, c"".as_ptr()) };
        if let Some(sender) = sender(message) { state.release(&sender, service); }
        sent
    })
}

unsafe extern "C" fn owner_changed(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    let mut name: *const c_char = ptr::null();
    let mut previous: *const c_char = ptr::null();
    let mut next: *const c_char = ptr::null();
    if unsafe { sd_bus_message_read(message, c"sss".as_ptr(), &mut name as *mut *const c_char,
        &mut previous as *mut *const c_char, &mut next as *mut *const c_char) } <= 0
        || name.is_null() || previous.is_null() || next.is_null()
    {
        return 0;
    }
    let unique = unsafe { CStr::from_ptr(name) };
    if unique.to_bytes().starts_with(b":") && unsafe { *previous != 0 && *next == 0 } {
        return with_state(data, |service, state| { state.release(unique, service); 0 });
    }
    0
}

unsafe extern "C" fn sleep_changed(message: Handle, data: Handle, _: *mut BusError) -> c_int {
    let mut suspended: c_int = 0;
    if unsafe { sd_bus_message_read(message, c"b".as_ptr(), &mut suspended as *mut c_int) } > 0 {
        return with_state(data, |service, state| { state.suspend(suspended != 0, service); 0 });
    }
    0
}

unsafe extern "C" fn sensor_ready(_: Handle, _: c_int, events: u32, data: Handle) -> c_int {
    with_state(data, |service, state| {
        let mut changes = Vec::new();
        let ready = state.sensor.read_ready(events, &mut changes);
        for sample in changes { state.publish(sample, service); }
        if !ready {
            state.stop_sensor();
            state.publish(None, service);
        } else if state.sensor.current().is_some() {
            if let (Some(expiry), Some(deadline)) = (&state.expiry, state.sensor.deadline()) {
                if expiry.reschedule(deadline).is_err() {
                    state.stop_sensor();
                    state.publish(None, service);
                }
            }
        }
        0
    })
}

unsafe extern "C" fn sample_expired(_: Handle, _: u64, data: Handle) -> c_int {
    with_state(data, |service, state| {
        if state.sensor.expire() { state.publish(None, service); }
        0
    })
}

unsafe extern "C" fn idle(_: Handle, _: u64, data: Handle) -> c_int {
    with_state(data, |service, state| { state.unused(service); 0 })
}

unsafe extern "C" fn session_changed(_: Handle, _: c_int, _: u32, data: Handle) -> c_int {
    with_state(data, |service, state| {
        if let Some(login) = &service.login { login.flush(); }
        state.revalidate(service);
        0
    })
}

unsafe extern "C" fn terminate(_: Handle, _: *const libc::signalfd_siginfo, data: Handle) -> c_int {
    with_state(data, |service, state| { state.stop(service); service.event.exit(); 0 })
}

pub(super) fn serve() -> io::Result<()> {
    if unsafe { libc::geteuid() } != 0 || !event::watchdog_is_bounded() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "A bounded systemd watchdog is required"));
    }
    let _signals = SignalMask::block_termination()?;
    iio::recover()?;
    let bus = Bus::open(false).ok_or_else(|| io::Error::other("System bus unavailable"))?;
    serve_bus(&bus, Some(LoginMonitor::open()?), login::active_local_display)
}

fn serve_bus(bus: &Bus, login: Option<LoginMonitor>, active: fn(libc::uid_t) -> bool) -> io::Result<()> {
    let event = Event::open()?;
    bus.set_timeout(Duration::from_millis(500))?;
    let _attachment = event.attach_bus(bus)?;
    let service = Service { event: &event, bus, login, active, state: RefCell::new(State::default()) };
    let table = [Vtable::start(), Vtable::method_with_result(c"Claim", c"", c"bdt", claim),
        Vtable::method_with_result(c"Release", c"", c"", release), Vtable::signal(POSTURE, c"bdt"), Vtable::end()];
    let _object = Slot::register(|out| unsafe { sd_bus_add_object_vtable(bus.raw(), out,
        PATH.as_ptr(), NAME.as_ptr(), table.as_ptr(), service.raw()) })?;
    let _owner = service.watch_bus(c"org.freedesktop.DBus", c"/org/freedesktop/DBus", c"org.freedesktop.DBus",
        c"NameOwnerChanged", owner_changed)?;
    let _sleep = service.watch_bus(c"org.freedesktop.login1", c"/org/freedesktop/login1", c"org.freedesktop.login1.Manager",
        c"PrepareForSleep", sleep_changed)?;
    // The callbacks and handles are all nested inside the service's lifetime.
    let _login = if let Some(login) = &service.login {
        let (fd, flags) = login.fd_and_events()?;
        Some(unsafe { event.io(fd, flags, session_changed, service.raw()) }?)
    } else { None };
    let _term = unsafe { event.signal(libc::SIGTERM, terminate, service.raw()) }?;
    let _int = unsafe { event.signal(libc::SIGINT, terminate, service.raw()) }?;
    service.state.borrow_mut().idle = Some(unsafe { event.timer(true, 3_000_000, idle, service.raw()) }?);
    event::result(unsafe { sd_bus_request_name(bus.raw(), NAME.as_ptr(), 0) })?;
    if service.login.is_some() {
        event.enable_watchdog()?;
        event.announce_ready();
    }
    let result = event.run();
    service.state.borrow_mut().stop(&service);
    unsafe { sd_bus_flush(bus.raw()); }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Argument;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::rc::Rc;
    use std::time::Instant;

    fn private_bus() {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("Private D-Bus session required");
        assert!(address.starts_with("unix:path=/tmp/"));
    }

    struct Process(Child);

    impl Drop for Process {
        fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
    }

    #[test]
    #[ignore = "child process of the private Motion1 D-Bus test"]
    fn motion_server_test_process() {
        private_bus();
        assert_eq!(std::env::var("UKE_MOTION_TEST_SERVER").as_deref(), Ok("1"));
        let _mask = SignalMask::block_termination().unwrap();
        let bus = Bus::open(true).unwrap();
        serve_bus(&bus, None, |uid| uid == unsafe { libc::geteuid() }).unwrap();
    }

    fn pause() { std::thread::sleep(Duration::from_millis(15)); }

    #[test]
    #[ignore = "requires the native PolicyKit stub on a private D-Bus session"]
    fn private_bus_preserves_claim_authorization_and_unicast() {
        private_bus();
        let fixture = std::env::var_os("UKE_MOTION_BUS_FIXTURE").expect("Motion1 test endpoint required");
        let mut fixture = Process(Command::new(fixture).stdout(Stdio::piped()).spawn().unwrap());
        let mut ready = String::new();
        BufReader::new(fixture.0.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready, "ready\n");
        let mut server = Process(Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "motion::broker::tests::motion_server_test_process", "--ignored", "--nocapture"])
            .env("UKE_MOTION_TEST_SERVER", "1").spawn().unwrap());
        let client = Bus::open(true).unwrap();
        let observer = Bus::open(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while client.owner(NAME, deadline).is_none() {
            assert!(Instant::now() < deadline, "Motion1 did not acquire the bus name");
            pause();
        }

        let count = Rc::new(Cell::new(0));
        let unexpected = Rc::new(Cell::new(0));
        let count_signals = |counter: Rc<Cell<u32>>| move |message: &mut Message| {
            assert_eq!(message.basic(b'b').unwrap().as_bool(), Some(false));
            assert_eq!(message.basic(b'd').unwrap().as_f64(), Some(0.0));
            assert_eq!(message.basic(b't').unwrap().as_u64(), Some(0));
            counter.set(counter.get() + 1);
        };
        let rule = c"type='signal',interface='org.senemos.Uke.Motion1',member='PostureChanged'";
        let _client_subscription = client.subscribe(rule, count_signals(Rc::clone(&count))).unwrap();
        let _observer_subscription = observer.subscribe(rule, count_signals(Rc::clone(&unexpected))).unwrap();

        // Two calls on the same lease return the same signature and need one authorization.
        for _ in 0..2 {
            let mut answer = client.call_activating(NAME, PATH, NAME, c"Claim", &[], "Motion claim failed").unwrap();
            assert_eq!(answer.basic(b'b').unwrap().as_bool(), Some(false));
            assert_eq!(answer.basic(b'd').unwrap().as_f64(), Some(0.0));
            assert_eq!(answer.basic(b't').unwrap().as_u64(), Some(0));
        }
        let denied = observer.call_activating(NAME, PATH, NAME, c"Claim", &[], "Motion claim failed");
        assert!(matches!(denied, Err(message) if message.contains("active local session")));

        let fixture_destination = c"org.freedesktop.PolicyKit1";
        let fixture_path = c"/org/freedesktop/PolicyKit1/Authority";
        let fixture_interface = c"org.freedesktop.PolicyKit1.Authority";
        let mut calls = client.call_activating(fixture_destination, fixture_path, fixture_interface,
            c"AuthorizationCount", &[], "Authorization count missing").unwrap();
        assert_eq!(calls.unsigned(), Some(2));
        client.call_activating(fixture_destination, fixture_path, fixture_interface, c"EmitSleep",
            &[Argument::Boolean(true)], "Test sleep signal failed").unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while count.get() == 0 {
            assert!(Instant::now() < deadline, "No targeted suspended notification");
            client.process().unwrap();
            observer.process().unwrap();
            pause();
        }
        while observer.process().unwrap() {}
        assert_eq!(count.get(), 1);
        assert_eq!(unexpected.get(), 0);
        client.call_activating(NAME, PATH, NAME, c"Release", &[], "Motion release failed").unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(status) = server.0.try_wait().unwrap() { assert!(status.success()); break; }
            assert!(Instant::now() < deadline, "Motion service stayed open without leases");
            pause();
        }
        println!("Rust Motion1 native wire: authorization, challenge refusal, unicast and idle exit passed");
    }
}
