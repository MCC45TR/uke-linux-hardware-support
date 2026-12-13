// SPDX-License-Identifier: MIT

use serde_json::Value;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::io;
use std::marker::PhantomData;
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

pub(crate) mod server;

#[link(name = "systemd")]
extern "C" {
    fn sd_bus_open_system(bus: *mut *mut c_void) -> c_int;
    fn sd_bus_open_user(bus: *mut *mut c_void) -> c_int;
    fn sd_bus_is_open(bus: *mut c_void) -> c_int;
    fn sd_bus_unref(bus: *mut c_void) -> *mut c_void;
    fn sd_bus_set_method_call_timeout(bus: *mut c_void, timeout: u64) -> c_int;
    fn sd_bus_set_allow_interactive_authorization(bus: *mut c_void, enabled: c_int) -> c_int;
    fn sd_bus_add_match(bus: *mut c_void, slot: *mut *mut c_void, rule: *const c_char,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> c_int,
        data: *mut c_void) -> c_int;
    fn sd_bus_slot_unref(slot: *mut c_void) -> *mut c_void;
    fn sd_bus_process(bus: *mut c_void, message: *mut *mut c_void) -> c_int;
    fn sd_bus_wait(bus: *mut c_void, timeout: u64) -> c_int;
    fn sd_bus_get_fd(bus: *mut c_void) -> c_int;
    fn sd_bus_get_events(bus: *mut c_void) -> c_int;
    fn sd_bus_error_free(error: *mut BusError);
    fn sd_bus_message_ref(message: *mut c_void) -> *mut c_void;
    fn sd_bus_message_unref(message: *mut c_void) -> *mut c_void;
    fn sd_bus_message_new_method_call(bus: *mut c_void, message: *mut *mut c_void,
        destination: *const c_char, path: *const c_char, interface: *const c_char, method: *const c_char) -> c_int;
    fn sd_bus_message_set_auto_start(message: *mut c_void, enabled: c_int) -> c_int;
    fn sd_bus_message_append_basic(message: *mut c_void, kind: c_char, value: *const c_void) -> c_int;
    fn sd_bus_message_open_container(message: *mut c_void, kind: c_char, signature: *const c_char) -> c_int;
    fn sd_bus_message_close_container(message: *mut c_void) -> c_int;
    fn sd_bus_call(bus: *mut c_void, request: *mut c_void, timeout: u64,
        error: *mut c_void, reply: *mut *mut c_void) -> c_int;
    fn sd_bus_message_read_basic(message: *mut c_void, kind: c_char, result: *mut c_void) -> c_int;
    fn sd_bus_message_enter_container(message: *mut c_void, kind: c_char, signature: *const c_char) -> c_int;
    fn sd_bus_message_exit_container(message: *mut c_void) -> c_int;
    fn sd_bus_message_skip(message: *mut c_void, signature: *const c_char) -> c_int;
    fn sd_bus_message_get_path(message: *mut c_void) -> *const c_char;
    fn sd_bus_message_has_signature(message: *mut c_void, signature: *const c_char) -> c_int;
    fn sd_bus_message_at_end(message: *mut c_void, complete: c_int) -> c_int;
    fn sd_bus_message_peek_type(message: *mut c_void, kind: *mut c_char, signature: *mut *const c_char) -> c_int;
}

pub struct Bus(NonNull<c_void>);
pub struct Message(NonNull<c_void>);

pub struct Subscription<'bus, F> {
    _slot: BusSlot,
    _callback: Box<F>,
    _bus: PhantomData<&'bus Bus>,
}

struct BusSlot(NonNull<c_void>);

impl Drop for BusSlot {
    fn drop(&mut self) {
        // Remove the match before its callback storage can be released.
        unsafe { sd_bus_slot_unref(self.0.as_ptr()); }
    }
}

fn bus_status(code: c_int) -> io::Result<c_int> {
    if code < 0 { Err(io::Error::from_raw_os_error(-code)) } else { Ok(code) }
}

#[repr(C)]
pub(crate) struct BusError {
    name: *const c_char,
    message: *const c_char,
    need_free: c_int,
}

impl Drop for BusError {
    fn drop(&mut self) { unsafe { sd_bus_error_free(self); } }
}

impl BusError {
    pub(crate) fn empty() -> Self {
        Self { name: ptr::null(), message: ptr::null(), need_free: 0 }
    }

    fn has_name(&self, name: &CStr) -> bool {
        !self.name.is_null() && unsafe { CStr::from_ptr(self.name) } == name
    }
}

pub const NOTIFICATION_SERVICE: &CStr = c"org.freedesktop.Notifications";
pub const NOTIFICATION_PATH: &CStr = c"/org/freedesktop/Notifications";

pub struct DesktopNotification<'a> {
    pub previous: u32,
    pub icon: &'a CStr,
    pub title: &'a CStr,
    pub body: &'a CStr,
    pub actions: &'a [(&'a CStr, &'a CStr)],
    pub urgency: u8,
    pub resident: bool,
    pub timeout_ms: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NotificationError {
    Request,
    Throttled,
    Delivery,
    InvalidId,
}

pub enum Argument<'a> {
    String(&'a CStr),
    Unsigned(u32),
    Boolean(bool),
}

impl Drop for Bus {
    fn drop(&mut self) { unsafe { sd_bus_unref(self.0.as_ptr()); } }
}

impl Drop for Message {
    fn drop(&mut self) { unsafe { sd_bus_message_unref(self.0.as_ptr()); } }
}

impl Bus {
    pub(crate) fn raw(&self) -> *mut c_void { self.0.as_ptr() }

    pub fn open(user: bool) -> Option<Self> {
        let mut raw = ptr::null_mut();
        // The selected function transfers one reference on success.
        let code = unsafe { if user { sd_bus_open_user(&mut raw) } else { sd_bus_open_system(&mut raw) } };
        (code >= 0).then(|| NonNull::new(raw).map(Self)).flatten()
    }

    pub fn call(&self, destination: &CStr, path: &CStr, interface: &CStr, method: &CStr,
        argument: Option<&CStr>, deadline: Instant) -> Option<Message> {
        self.call_bounded(destination, path, interface, method, argument.as_slice(), deadline, Duration::from_millis(250))
    }

    pub fn is_open(&self) -> bool {
        unsafe { sd_bus_is_open(self.0.as_ptr()) > 0 }
    }

    pub fn set_timeout(&self, timeout: Duration) -> io::Result<()> {
        bus_status(unsafe { sd_bus_set_method_call_timeout(self.0.as_ptr(), timeout.as_micros() as u64) })?;
        Ok(())
    }

    pub fn subscribe<F: Fn(&mut Message) + 'static>(&self, rule: &CStr, handler: F) -> io::Result<Subscription<'_, F>> {
        unsafe extern "C" fn dispatch<F: Fn(&mut Message)>(raw: *mut c_void, data: *mut c_void, _: *mut c_void) -> c_int {
            // sd-bus lends the message. Take a reference for the scoped Rust wrapper.
            if let Some(message) = NonNull::new(unsafe { sd_bus_message_ref(raw) }) {
                let callback = unsafe { &*data.cast::<F>() };
                callback(&mut Message(message));
            }
            0
        }

        let callback = Box::new(handler);
        let mut slot = ptr::null_mut();
        let data = (&*callback as *const F).cast_mut().cast();
        // The boxed callback keeps a stable address until the match is removed.
        bus_status(unsafe { sd_bus_add_match(self.0.as_ptr(), &mut slot, rule.as_ptr(), dispatch::<F>, data) })?;
        let slot = NonNull::new(slot).ok_or_else(|| io::Error::other("No D-Bus subscription"))?;
        Ok(Subscription { _slot: BusSlot(slot), _callback: callback, _bus: PhantomData })
    }

    pub fn process(&self) -> io::Result<bool> {
        bus_status(unsafe { sd_bus_process(self.0.as_ptr(), ptr::null_mut()) }).map(|count| count != 0)
    }

    pub fn wait(&self, timeout: Duration) -> io::Result<()> {
        bus_status(unsafe { sd_bus_wait(self.0.as_ptr(), timeout.as_micros() as u64) })?;
        Ok(())
    }

    pub fn poll_fd(&self) -> io::Result<libc::pollfd> {
        let fd = bus_status(unsafe { sd_bus_get_fd(self.0.as_ptr()) })?;
        let events = bus_status(unsafe { sd_bus_get_events(self.0.as_ptr()) })?;
        Ok(libc::pollfd { fd, events: events as libc::c_short, revents: 0 })
    }

    pub fn call_bounded(&self, destination: &CStr, path: &CStr, interface: &CStr, method: &CStr,
        arguments: &[&CStr], deadline: Instant, per_call: Duration) -> Option<Message> {
        if Instant::now() >= deadline { return None; }
        let mut request = self.request(destination, path, interface, method)?;
        request.forbid_activation()?;
        for argument in arguments {
            request.append_string(argument)?;
        }
        self.send(&request, deadline.saturating_duration_since(Instant::now()).min(per_call))
    }

    pub(crate) fn request(&self, destination: &CStr, path: &CStr, interface: &CStr, method: &CStr) -> Option<Message> {
        let mut request = ptr::null_mut();
        // Each address string is NUL-terminated and valid during the call.
        if unsafe { sd_bus_message_new_method_call(self.0.as_ptr(), &mut request, destination.as_ptr(),
            path.as_ptr(), interface.as_ptr(), method.as_ptr()) } < 0 { return None; }
        Some(Message(NonNull::new(request)?))
    }

    pub(crate) fn send(&self, request: &Message, timeout: Duration) -> Option<Message> {
        if timeout.is_zero() { return None; }
        // Zero timeout selects systemd's default, so sub-microsecond durations use one microsecond.
        self.send_with_timeout(request, (timeout.as_micros() as u64).max(1))
    }

    pub(crate) fn property(
        &self, destination: &CStr, path: &CStr, interface: &CStr, name: &CStr,
        kind: u8, timeout: Duration,
    ) -> Option<Value> {
        let mut request = self.request(destination, path, c"org.freedesktop.DBus.Properties", c"Get")?;
        request.append_string(interface)?;
        request.append_string(name)?;
        let mut reply = self.send(&request, timeout)?;
        if !reply.signature_is(c"v") { return None; }
        let value = reply.variant(kind).ok()?;
        (reply.at_end() && !value.is_null()).then_some(value)
    }

    fn send_with_timeout(&self, request: &Message, microseconds: u64) -> Option<Message> {
        let mut reply = ptr::null_mut();
        if unsafe { sd_bus_call(self.0.as_ptr(), request.0.as_ptr(), microseconds,
            ptr::null_mut(), &mut reply) } < 0 { return None; }
        Some(Message(NonNull::new(reply)?))
    }

    pub fn charging_notification(&self, previous: u32, title: &CStr, body: &CStr, cleared: bool) -> Option<u32> {
        self.desktop_notification(&DesktopNotification {
            previous, icon: c"dialog-warning", title, body, actions: &[],
            urgency: if cleared { 1 } else { 2 }, resident: false,
            timeout_ms: if cleared { 8000 } else { 0 },
        }, Duration::from_secs(2)).ok()
    }

    pub fn desktop_notification(&self, notification: &DesktopNotification<'_>, timeout: Duration)
        -> Result<u32, NotificationError>
    {
        let mut request = self.request(NOTIFICATION_SERVICE, NOTIFICATION_PATH, NOTIFICATION_SERVICE, c"Notify")
            .ok_or(NotificationError::Request)?;
        request.append_notification(notification).ok_or(NotificationError::Request)?;

        let mut raw_reply = ptr::null_mut();
        let mut error = BusError::empty();
        let code = unsafe { sd_bus_call(self.0.as_ptr(), request.0.as_ptr(), timeout.as_micros() as u64,
            (&mut error as *mut BusError).cast(), &mut raw_reply) };
        let reply = NonNull::new(raw_reply).map(Message);
        if error.has_name(c"org.freedesktop.Notifications.Error.ExcessNotificationGeneration") {
            return Err(NotificationError::Throttled);
        }
        if code < 0 { return Err(NotificationError::Delivery); }
        reply.and_then(|mut message| message.unsigned()).filter(|&id| id != 0)
            .ok_or(NotificationError::InvalidId)
    }

    pub fn close_notification(&self, id: u32) {
        if let Some(mut request) = self.request(NOTIFICATION_SERVICE, NOTIFICATION_PATH, NOTIFICATION_SERVICE, c"CloseNotification") {
            if unsafe { request.append_basic(b'u', (&id as *const u32).cast()) }.is_some() {
                self.send(&request, Duration::from_secs(5));
            }
        }
    }

    pub fn request_reboot(&self) -> Option<()> {
        if unsafe { sd_bus_set_allow_interactive_authorization(self.0.as_ptr(), 1) } < 0 {
            return None;
        }
        let mut request = self.request(c"org.freedesktop.login1", c"/org/freedesktop/login1",
            c"org.freedesktop.login1.Manager", c"Reboot")?;
        let interactive: c_int = 1;
        unsafe { request.append_basic(b'b', (&interactive as *const c_int).cast()) }?;
        self.send_with_timeout(&request, 0).map(|_| ())
    }

    pub fn call_activating(&self, destination: &CStr, path: &CStr, interface: &CStr, method: &CStr,
        arguments: &[Argument<'_>], fallback: &str) -> Result<Message, String> {
        let mut request = self.request(destination, path, interface, method).ok_or(fallback)?;
        for argument in arguments {
            match argument {
                Argument::String(value) => request.append_string(value),
                // The value outlives the synchronous append and has the corresponding D-Bus width.
                Argument::Unsigned(value) => unsafe { request.append_basic(b'u', (value as *const u32).cast()) },
                Argument::Boolean(value) => {
                    let value = c_int::from(*value);
                    unsafe { request.append_basic(b'b', (&value as *const c_int).cast()) }
                }
            }.ok_or(fallback)?;
        }
        let mut reply = ptr::null_mut();
        let mut error = BusError::empty();
        let code = unsafe { sd_bus_call(self.0.as_ptr(), request.0.as_ptr(), 3_000_000,
            (&mut error as *mut BusError).cast(), &mut reply) };
        if code < 0 {
            if !error.message.is_null() {
                return Err(unsafe { CStr::from_ptr(error.message) }.to_string_lossy().into_owned());
            }
            return Err(fallback.into());
        }
        NonNull::new(reply).map(Message).ok_or_else(|| fallback.into())
    }

    pub(crate) fn systemd_unit_path(&self, unit: &CStr) -> Result<Option<CString>, &'static str> {
        const MISSING_PATH: &str = "Missing service identity";
        const FAILED: &str = "Cannot locate the power-profile service";
        let mut request = self.request(c"org.freedesktop.systemd1", c"/org/freedesktop/systemd1",
            c"org.freedesktop.systemd1.Manager", c"GetUnit").ok_or(FAILED)?;
        request.append_string(unit).ok_or(FAILED)?;
        let mut raw_reply = ptr::null_mut();
        let mut error = BusError::empty();
        // The request and error storage stay valid until the bounded call returns.
        let code = unsafe { sd_bus_call(self.0.as_ptr(), request.0.as_ptr(), 3_000_000,
            (&mut error as *mut BusError).cast(), &mut raw_reply) };
        let reply = NonNull::new(raw_reply).map(Message);
        if error.has_name(c"org.freedesktop.systemd1.NoSuchUnit") {
            return Ok(None);
        }
        if code < 0 {
            return Err(FAILED);
        }
        let path = reply.and_then(|mut message| message.string(b'o')).ok_or(MISSING_PATH)?;
        CString::new(path).map(Some).map_err(|_| MISSING_PATH)
    }

    pub fn owner(&self, service: &CStr, deadline: Instant) -> Option<CString> {
        let mut reply = self.call(c"org.freedesktop.DBus", c"/org/freedesktop/DBus", c"org.freedesktop.DBus",
            c"GetNameOwner", Some(service), deadline)?;
        let name = reply.string(b's')?;
        if !name.starts_with(':') { return None; }
        CString::new(name).ok()
    }
}

impl Message {
    pub(crate) fn raw(&self) -> *mut c_void { self.0.as_ptr() }

    // The supplied pointer must be an owned sd-bus message reference.
    pub(crate) unsafe fn owned(raw: *mut c_void) -> Option<Self> { NonNull::new(raw).map(Self) }

    // The supplied message reference remains valid for this call.
    pub(crate) unsafe fn retain(raw: *mut c_void) -> Option<Self> {
        unsafe { Self::owned(sd_bus_message_ref(raw)) }
    }

    pub(crate) fn path(&self) -> Option<&CStr> {
        let path = unsafe { sd_bus_message_get_path(self.raw()) };
        (!path.is_null()).then(|| unsafe { CStr::from_ptr(path) })
    }

    pub(crate) fn signature_is(&self, signature: &CStr) -> bool {
        unsafe { sd_bus_message_has_signature(self.raw(), signature.as_ptr()) > 0 }
    }

    pub(crate) fn at_end(&self) -> bool {
        unsafe { sd_bus_message_at_end(self.raw(), 0) > 0 }
    }

    pub(crate) fn forbid_activation(&self) -> Option<()> {
        (unsafe { sd_bus_message_set_auto_start(self.raw(), 0) } >= 0).then_some(())
    }

    pub(crate) fn skip(&mut self, signature: &CStr) -> Option<()> {
        (unsafe { sd_bus_message_skip(self.raw(), signature.as_ptr()) } >= 0).then_some(())
    }

    fn append_notification(&mut self, notification: &DesktopNotification<'_>) -> Option<()> {
        self.append_string(c"Uke Control")?;
        unsafe { self.append_basic(b'u', (&notification.previous as *const u32).cast()) }?;
        self.append_string(notification.icon)?;
        self.append_string(notification.title)?;
        self.append_string(notification.body)?;
        self.open(b'a', c"s")?;
        for (key, label) in notification.actions {
            self.append_string(key)?;
            self.append_string(label)?;
        }
        self.close()?;
        self.open(b'a', c"{sv}")?;
        self.open(b'e', c"sv")?;
        self.append_string(c"urgency")?;
        self.open(b'v', c"y")?;
        unsafe { self.append_basic(b'y', (&notification.urgency as *const u8).cast()) }?;
        self.close()?;
        self.close()?;
        if notification.resident {
            self.open(b'e', c"sv")?;
            self.append_string(c"resident")?;
            self.open(b'v', c"b")?;
            let resident: c_int = 1;
            unsafe { self.append_basic(b'b', (&resident as *const c_int).cast()) }?;
            self.close()?;
            self.close()?;
        }
        self.close()?;
        unsafe { self.append_basic(b'i', (&notification.timeout_ms as *const i32).cast()) }
    }

    pub fn unsigned(&mut self) -> Option<u32> {
        unsafe { self.read::<u32>(b'u', 0) }
    }

    pub(crate) fn owned_fd(&mut self) -> io::Result<OwnedFd> {
        // sd-bus owns 'h' values until the message is released.
        let borrowed = unsafe { self.read::<c_int>(b'h', -1) }
            .filter(|fd| *fd >= 0)
            .ok_or_else(|| io::Error::other("Missing D-Bus file descriptor"))?;
        let retained = unsafe { libc::fcntl(borrowed, libc::F_DUPFD_CLOEXEC, 3) };
        if retained < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(retained) })
    }

    unsafe fn append_basic(&mut self, kind: u8, value: *const c_void) -> Option<()> {
        (sd_bus_message_append_basic(self.0.as_ptr(), kind as c_char, value) >= 0).then_some(())
    }

    pub(crate) fn append_string(&mut self, value: &CStr) -> Option<()> {
        // systemd copies the NUL-terminated string.
        unsafe { self.append_basic(b's', value.as_ptr().cast()) }
    }

    pub(crate) fn append_i32(&mut self, value: i32) -> Option<()> {
        unsafe { self.append_basic(b'i', (&value as *const i32).cast()) }
    }

    pub(crate) fn append_u32(&mut self, value: u32) -> Option<()> {
        unsafe { self.append_basic(b'u', (&value as *const u32).cast()) }
    }

    pub(crate) fn append_u64(&mut self, value: u64) -> Option<()> {
        unsafe { self.append_basic(b't', (&value as *const u64).cast()) }
    }

    pub(crate) fn append_f64(&mut self, value: f64) -> Option<()> {
        unsafe { self.append_basic(b'd', (&value as *const f64).cast()) }
    }

    pub(crate) fn append_bool(&mut self, value: bool) -> Option<()> {
        let value = c_int::from(value);
        unsafe { self.append_basic(b'b', (&value as *const c_int).cast()) }
    }

    pub(crate) fn open(&mut self, kind: u8, signature: &CStr) -> Option<()> {
        (unsafe { sd_bus_message_open_container(self.0.as_ptr(), kind as c_char, signature.as_ptr()) } >= 0).then_some(())
    }

    pub(crate) fn close(&mut self) -> Option<()> {
        (unsafe { sd_bus_message_close_container(self.0.as_ptr()) } >= 0).then_some(())
    }

    pub fn enter(&mut self, kind: u8, signature: &CStr) -> Result<bool, ()> {
        match unsafe { sd_bus_message_enter_container(self.0.as_ptr(), kind as c_char, signature.as_ptr()) } {
            code if code < 0 => Err(()), code => Ok(code > 0),
        }
    }

    pub fn exit(&mut self) -> Result<(), ()> {
        if unsafe { sd_bus_message_exit_container(self.0.as_ptr()) } < 0 { Err(()) } else { Ok(()) }
    }

    pub fn skip_variant(&mut self) -> Result<(), ()> {
        self.skip(c"v").ok_or(())
    }

    pub fn string(&mut self, kind: u8) -> Option<String> {
        self.string_up_to(kind, 512)
    }

    pub fn string_up_to(&mut self, kind: u8, limit: usize) -> Option<String> {
        if !matches!(kind, b's' | b'o') { return None; }
        let raw = unsafe { self.read::<*const c_char>(kind, ptr::null())? };
        if raw.is_null() { return None; }
        // The string is borrowed from the message. Copy it before moving the cursor again.
        let text = unsafe { CStr::from_ptr(raw) }.to_str().ok()?;
        (text.len() <= limit).then(|| text.into())
    }

    pub fn basic(&mut self, kind: u8) -> Option<Value> {
        // sd_bus_message_read_basic expects four bytes for b/i/u and eight for x/t/d.
        unsafe {
            match kind {
                b's' => self.string(kind).map(Value::String),
                b'b' => self.read::<c_int>(kind, 0).map(|value| (value != 0).into()),
                b'i' => self.read::<i32>(kind, 0).map(Value::from),
                b'u' => self.read::<u32>(kind, 0).map(Value::from),
                b'x' => self.read::<i64>(kind, 0).map(Value::from),
                b't' => self.read::<u64>(kind, 0).map(Value::from),
                b'd' => self.read::<f64>(kind, f64::NAN)
                    .and_then(serde_json::Number::from_f64).map(Value::Number),
                _ => None,
            }
        }
    }

    pub fn variant(&mut self, expected: u8) -> Result<Value, ()> {
        let kind = self.variant_kind()?;
        if kind != Some(expected) {
            self.skip_variant()?;
            return Ok(Value::Null);
        }
        self.read_variant(expected)
    }

    pub fn sensor_variant(&mut self) -> Option<Value> {
        let kind = self.variant_kind().ok()??;
        if !matches!(kind, b'b' | b'd' | b's') { return None; }
        self.read_variant(kind).ok()
    }

    fn variant_kind(&mut self) -> Result<Option<u8>, ()> {
        let mut kind = 0;
        let mut signature = ptr::null();
        if unsafe { sd_bus_message_peek_type(self.0.as_ptr(), &mut kind, &mut signature) } <= 0
            || kind != b'v' as c_char || signature.is_null() { return Err(()); }
        let signature = unsafe { CStr::from_ptr(signature) }.to_bytes();
        Ok(match signature { [kind] => Some(*kind), _ => None })
    }

    fn read_variant(&mut self, expected: u8) -> Result<Value, ()> {
        // Enter using a local copy of the already checked basic type.
        let signature = [expected, 0];
        let signature = CStr::from_bytes_with_nul(&signature).map_err(|_| ())?;
        if !self.enter(b'v', signature)? { return Err(()); }
        let value = self.basic(expected).unwrap_or(Value::Null);
        self.exit()?;
        Ok(value)
    }

    // The caller must supply the type and storage corresponding to the D-Bus basic type.
    unsafe fn read<T>(&mut self, kind: u8, mut value: T) -> Option<T> {
        let code = sd_bus_message_read_basic(self.0.as_ptr(), kind as c_char, (&mut value as *mut T).cast());
        (code > 0).then_some(value)
    }
}

// A dedicated session connection becomes receive-only. Always return messages
// to the caller so sd-bus never generates replies on behalf of the desktop.
impl Bus {
    pub(crate) fn monitor_notifications(&self) -> Option<()> {
        let mut request = self.request(c"org.freedesktop.DBus", c"/org/freedesktop/DBus",
            c"org.freedesktop.DBus.Monitoring", c"BecomeMonitor")?;
        request.open(b'a', c"s")?;
        request.append_string(c"type='method_call',interface='org.freedesktop.Notifications',member='Notify',path='/org/freedesktop/Notifications'")?;
        request.append_string(c"type='method_call',interface='org.gtk.Notifications',member='AddNotification',path='/org/gtk/Notifications'")?;
        request.close()?;
        request.append_u32(0)?;
        self.send(&request, Duration::from_secs(3))?;
        Some(())
    }

    pub(crate) fn next_notification(&self) -> io::Result<bool> {
        loop {
            let mut raw = ptr::null_mut();
            let result = bus_status(unsafe { sd_bus_process(self.raw(), &mut raw) })?;
            if result == 0 {
                bus_status(unsafe { sd_bus_wait(self.raw(), u64::MAX) })?;
                continue;
            }
            // sd_bus_process transfers one reference. Inspect headers only.
            if let Some(message) = unsafe { Message::owned(raw) } {
                return Ok((message.path() == Some(NOTIFICATION_PATH) && message.signature_is(c"susssasa{sv}i"))
                    || (message.path() == Some(c"/org/gtk/Notifications") && message.signature_is(c"ssa{sv}")));
            }
        }
    }
}
