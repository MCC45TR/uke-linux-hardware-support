// SPDX-License-Identifier: MIT

use crate::{lights, signals::{self, RestoreSignals}, torch};
use crate::bus::{server::Vtable, BusError};
use crate::led_pattern::{Pattern, Pulse};
use std::time::{Duration, Instant};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::ptr::{self, NonNull};

const RGB_ABI: u32 = 1;
const RGB_LIMIT: u32 = 8;
const TEST_DURATION_MS: u32 = 10_000;
const STATUS: u32 = 0x8038_b700;
const SET: u32 = 0x4010_b701;
const TEST_COLORS: u32 = 0xb702;
const AUTOMATIC: u32 = 0xb703;

#[repr(C)]
#[derive(Default)]
struct KernelStatus {
    abi: u32,
    mode: u32,
    rgb: u32,
    brightness: u32,
    brightness_limit: u32,
    requested_rgb: u32,
    requested_percent: u32,
    battery_percent: u32,
    battery_valid: u32,
    test_remaining_ms: u32,
    camera_active: u32,
    camera_source_seen: u32,
    last_io_error: i32,
    reserved: u32,
}

impl KernelStatus {
    fn report(&self) -> Result<Value, String> {
        const MODES: &[&str] = &["off", "manual", "low-battery", "critical-battery", "front-camera", "test", "charge-complete"];
        const INVALID: &str = "Kernel RGB status failed ABI validation";
        let mode = MODES.get(self.mode as usize).ok_or(INVALID)?;
        if self.abi != RGB_ABI || self.rgb > 0xff_ffff || self.brightness_limit != RGB_LIMIT
            || self.brightness > RGB_LIMIT || self.requested_rgb > 0xff_ffff || self.requested_percent > 100
            || self.battery_valid > 1 || (self.battery_valid != 0 && self.battery_percent > 100)
            || self.test_remaining_ms > TEST_DURATION_MS || self.camera_active > 1 || self.camera_source_seen > 1
            || !(-4095..=0).contains(&self.last_io_error) || self.reserved != 0
        {
            return Err(INVALID.into());
        }
        Ok(json!({"schema": "org.uke.control.rgb.v1", "broker_version": env!("CARGO_PKG_VERSION"),
            "available": true, "physical_acceptance": null, "mode": mode,
            "color": format!("#{:06x}", self.rgb), "brightness_percent": (self.brightness * 100 + 4) / RGB_LIMIT,
            "test_remaining_ms": self.test_remaining_ms, "battery_valid": self.battery_valid != 0,
            "camera_integration_available": self.camera_source_seen != 0, "kernel_io_error": self.last_io_error, "reason": null}))
    }
}

#[repr(C)]
struct KernelColor { abi: u32, rgb: u32, brightness_percent: u32, reserved: u32 }
const _: () = assert!(std::mem::size_of::<KernelStatus>() == 56 && std::mem::size_of::<KernelColor>() == 16);

enum State { Rgb(File, Option<(Pulse, Instant)>), Torch(torch::Actuator) }

fn kernel_status(file: &File) -> Result<KernelStatus, String> {
    let mut value = KernelStatus::default();
    // The versioned UAPI writes exactly one KernelStatus.
    if unsafe { libc::ioctl(file.as_raw_fd(), STATUS as _, &mut value) } != 0 {
        return Err("Kernel RGB status unavailable".into());
    }
    Ok(value)
}

fn frame(file: &File, rgb: u32, brightness_percent: u32) -> Result<(), String> {
    // SET at zero releases only the manual layer. AUTOMATIC would also cancel
    // a hardware colour test. Closing the broker fd releases the layer on error.
    let value = KernelColor { abi: RGB_ABI, rgb, brightness_percent, reserved: 0 };
    if unsafe { libc::ioctl(file.as_raw_fd(), SET as _, &value) } < 0 {
        return Err("Kernel refused notification light".into());
    }
    Ok(())
}

impl State {
    fn rgb() -> Result<Self, String> {
        const INVALID: &str = "Kernel RGB device lacks the admitted ownership or label";
        let file = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open("/dev/uke-rgb").map_err(|_| INVALID)?;
        let info = file.metadata().map_err(|_| INVALID)?;
        if !info.file_type().is_char_device() || info.uid() != 0 || info.gid() != unsafe { libc::getegid() }
            || info.mode() & 0o777 != 0o660 || !torch::device_label(&file)
        {
            return Err(INVALID.into());
        }
        Ok(Self::Rgb(file, None))
    }

    fn advance(&mut self) -> Result<Option<Duration>, String> {
        let Self::Rgb(file, active) = self else { return Ok(None) };
        let Some((pulse, next)) = active else { return Ok(None) };
        let now = Instant::now();
        if now < *next { return Ok(Some(*next - now)); }
        if let Some((level, delay)) = pulse.frame(now) {
            frame(file, pulse.rgb, level)?;
            *next = now + delay;
            Ok(Some(delay))
        } else {
            frame(file, 0, 0)?;
            *active = None;
            Ok(None)
        }
    }

    fn status(&self) -> Result<Value, String> {
        match self {
            Self::Torch(torch) => torch.status(),
            Self::Rgb(file, _) => kernel_status(file)?.report(),
        }
    }

    fn change(&mut self, message: &Incoming, method: &CStr) -> Result<(), RequestError> {
        use RequestError::{Denied, Failure};
        if signals::stopped() { return Err(Failure("LED broker is stopping".into())); }
        match self {
            Self::Torch(torch) => {
                let (value, set_brightness) = match method.to_bytes() {
                    b"SetBrightness" => (message.percent("Invalid torch percentage")?, true),
                    b"SetEnabled" => (u32::from(message.boolean().ok_or("Invalid torch request")?), false),
                    _ => return Err(Failure("Invalid torch request".into())),
                };
                if !message.authorized(c"org.senemos.uke.torch.control") {
                    return Err(Denied(c"Only an active local user may request torch changes"));
                }
                if signals::stopped() { return Err(Failure("LED broker is stopping".into())); }
                if set_brightness { torch.set(value)?; } else { torch.enable(value != 0)?; }
            }
            Self::Rgb(file, active) => {
                if !message.authorized(c"org.senemos.uke.rgb.control") {
                    return Err(Denied(c"Only an active local user may request RGB changes"));
                }
                if signals::stopped() { return Err(Failure("LED broker is stopping".into())); }
                if method == c"CancelNotification" {
                    if active.is_some() {
                        frame(file, 0, 0)?;
                        *active = None;
                    }
                    return Ok(());
                }
                if method == c"Notify" {
                    const INVALID: &str = "Invalid notification light request";
                    let [r,g,b] = lights::hex(std::ffi::OsStr::new(message.string().ok_or(INVALID)?))?;
                    let pattern = Pattern::parse(message.string().ok_or(INVALID)?).ok_or(INVALID)?;
                    let level = message.percent(INVALID)?;
                    let seconds = message.percent(INVALID)?;
                    let now = Instant::now();
                    let pulse = Pulse::new(u32::from_be_bytes([0,r,g,b]), pattern, level, seconds, now)
                        .ok_or(INVALID)?;
                    // Do not displace a manual setting, a test or a kernel indication.
                    let status = kernel_status(file)?;
                    status.report()?;
                    if active.is_some() || status.mode != 0 || status.last_io_error != 0 {
                        return Err(Failure("Notification light is busy".into()));
                    }
                    let (percent, delay) = pulse.frame(now).ok_or(INVALID)?;
                    frame(file, pulse.rgb, percent)?;
                    *active = Some((pulse, now + delay));
                    return Ok(());
                }
                let mut value = None;
                let command = match method.to_bytes() {
                    b"SetColor" => {
                        let text = message.string().ok_or("Invalid RGB request")?;
                        let brightness_percent = message.percent("Invalid RGB request")?;
                        let [r, g, b] = lights::hex(std::ffi::OsStr::new(text))?;
                        value = Some(KernelColor { abi: RGB_ABI,
                            rgb: u32::from_be_bytes([0, r, g, b]), brightness_percent, reserved: 0 });
                        SET
                    }
                    b"TestColors" => TEST_COLORS,
                    b"Automatic" => AUTOMATIC,
                    _ => return Err(Failure("Unknown RGB method".into())),
                };
                if command == TEST_COLORS && active.is_some() {
                    frame(file, 0, 0)?;
                    *active = None;
                }
                let argument = value.as_ref().map_or(ptr::null(), |value| value as *const KernelColor);
                if unsafe { libc::ioctl(file.as_raw_fd(), command as _, argument) } < 0 {
                    return Err(Failure(format!("Kernel RGB request refused: {}", io::Error::last_os_error())));
                }
                *active = None;
            }
        }
        Ok(())
    }
}

type Handle = *mut c_void;

#[link(name = "systemd")]
extern "C" {
    fn sd_bus_open_system(bus: *mut Handle) -> c_int;
    fn sd_bus_unref(bus: Handle) -> Handle;
    fn sd_bus_message_unref(message: Handle) -> Handle;
    fn sd_bus_creds_unref(creds: Handle) -> Handle;
    fn sd_bus_set_method_call_timeout(bus: Handle, usec: u64) -> c_int;
    fn sd_bus_add_object_vtable(bus: Handle, slot: *mut Handle, path: *const c_char, interface: *const c_char,
        vtable: *const Vtable, userdata: Handle) -> c_int;
    fn sd_bus_request_name(bus: Handle, name: *const c_char, flags: u64) -> c_int;
    fn sd_bus_process(bus: Handle, message: *mut Handle) -> c_int;
    fn sd_bus_get_fd(bus: Handle) -> c_int;
    fn sd_bus_get_events(bus: Handle) -> c_int;
    fn sd_bus_message_get_member(message: Handle) -> *const c_char;
    fn sd_bus_message_get_sender(message: Handle) -> *const c_char;
    fn sd_bus_message_get_bus(message: Handle) -> Handle;
    fn sd_bus_query_sender_creds(message: Handle, mask: u64, creds: *mut Handle) -> c_int;
    fn sd_bus_creds_get_euid(creds: Handle, uid: *mut libc::uid_t) -> c_int;
    fn sd_bus_call_method(bus: Handle, name: *const c_char, path: *const c_char, interface: *const c_char,
        member: *const c_char, error: *mut BusError, reply: *mut Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_message_enter_container(message: Handle, kind: c_char, signature: *const c_char) -> c_int;
    fn sd_bus_message_read_basic(message: Handle, kind: c_char, value: Handle) -> c_int;
    fn sd_bus_reply_method_return(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_error_set(error: *mut BusError, name: *const c_char, message: *const c_char) -> c_int;
    fn sd_bus_error_set_const(error: *mut BusError, name: *const c_char, message: *const c_char) -> c_int;
}

struct Incoming(Handle);

impl Incoming {
    // The vtable checks the complete signature before dispatch. sd-bus borrows
    // message strings for the callback and writes scalar values of the stated type.
    fn string(&self) -> Option<&str> {
        let mut text: *const c_char = ptr::null();
        let found = unsafe { sd_bus_message_read_basic(self.0, b's' as c_char, (&mut text as *mut *const c_char).cast()) };
        if found <= 0 || text.is_null() { return None; }
        unsafe { CStr::from_ptr(text) }.to_str().ok()
    }

    fn percent(&self, invalid: &'static str) -> Result<u32, RequestError> {
        let mut value = 0u32;
        let found = unsafe { sd_bus_message_read_basic(self.0, b'u' as c_char, (&mut value as *mut u32).cast()) };
        if found <= 0 || value > 100 { return Err(invalid.into()); }
        Ok(value)
    }

    fn boolean(&self) -> Option<bool> {
        let mut value = 0 as c_int;
        let found = unsafe { sd_bus_message_read_basic(self.0, b'b' as c_char, (&mut value as *mut c_int).cast()) };
        (found > 0).then_some(value != 0)
    }

    fn authorized(&self, action: &CStr) -> bool {
        // Resolve the effective UID using the sender metadata. Polkit evaluates
        // the same unique sender and the existing active-local-user rule.
        unsafe {
            let mut creds = ptr::null_mut();
            if sd_bus_query_sender_creds(self.0, 1 << 4, &mut creds) < 0 || creds.is_null() { return false; }
            let mut uid = 0;
            let valid = sd_bus_creds_get_euid(creds, &mut uid) >= 0 && uid != 0;
            sd_bus_creds_unref(creds);
            let sender = sd_bus_message_get_sender(self.0);
            if !valid || sender.is_null() || CStr::from_ptr(sender).to_bytes().first() != Some(&b':') { return false; }
            let mut answer = ptr::null_mut();
            let mut error = BusError::empty();
            let result = sd_bus_call_method(sd_bus_message_get_bus(self.0), c"org.freedesktop.PolicyKit1".as_ptr(),
                c"/org/freedesktop/PolicyKit1/Authority".as_ptr(), c"org.freedesktop.PolicyKit1.Authority".as_ptr(),
                c"CheckAuthorization".as_ptr(), &mut error, &mut answer, c"(sa{sv})sa{ss}us".as_ptr(),
                c"system-bus-name".as_ptr(), 1 as c_int, c"name".as_ptr(), c"s".as_ptr(), sender,
                action.as_ptr(), 0 as c_int, 0 as c_uint, c"".as_ptr());
            let mut allowed = 0 as c_int;
            let mut challenge = 0 as c_int;
            let permitted = result >= 0 && !answer.is_null()
                && sd_bus_message_enter_container(answer, b'r' as c_char, c"bba{ss}".as_ptr()) > 0
                && sd_bus_message_read_basic(answer, b'b' as c_char, (&mut allowed as *mut c_int).cast()) > 0
                && sd_bus_message_read_basic(answer, b'b' as c_char, (&mut challenge as *mut c_int).cast()) > 0
                && allowed == 1 && challenge == 0;
            sd_bus_message_unref(answer);
            permitted
        }
    }
}

enum RequestError { Denied(&'static CStr), Failure(String) }
impl From<&str> for RequestError { fn from(value: &str) -> Self { Self::Failure(value.into()) } }
impl From<String> for RequestError { fn from(value: String) -> Self { Self::Failure(value) } }

unsafe extern "C" fn request(message: Handle, data: Handle, error: *mut BusError) -> c_int {
    let incoming = Incoming(message);
    let state = &*data.cast::<RefCell<State>>();
    let result = (|| -> Result<CString, RequestError> {
        let member = sd_bus_message_get_member(message);
        if member.is_null() { return Err("Unknown LED method".into()); }
        let method = CStr::from_ptr(member);
        let mut state = state.try_borrow_mut().map_err(|_| "LED broker is handling another request")?;
        if method != c"Status" { state.change(&incoming, method)?; }
        CString::new(state.status()?.to_string()).map_err(|_| "Invalid LED response".into())
    })();
    match result {
        Ok(status) => sd_bus_reply_method_return(message, c"s".as_ptr(), status.as_ptr()),
        Err(RequestError::Denied(text)) => sd_bus_error_set_const(error, c"org.freedesktop.DBus.Error.AccessDenied".as_ptr(), text.as_ptr()),
        Err(RequestError::Failure(text)) => {
            let text = CString::new(text).unwrap_or_else(|_| c"Invalid LED request".into());
            sd_bus_error_set(error, c"org.senemos.Uke.Rgb.Error".as_ptr(), text.as_ptr())
        }
    }
}

struct Bus(NonNull<c_void>);
impl Drop for Bus { fn drop(&mut self) { unsafe { sd_bus_unref(self.0.as_ptr()); } } }

// The broker has no outstanding asynchronous calls. Its only deadline is a
// change of brightness. Block termination across the check and release it
// atomically in ppoll so shutdown cannot be lost just before an idle wait.
fn wait_for_request(raw: Handle, delay: Option<Duration>) -> Result<(), String> {
    let fd = unsafe { sd_bus_get_fd(raw) };
    let events = unsafe { sd_bus_get_events(raw) };
    if fd < 0 || events < 0 { return Err("LED bus disconnected".into()); }
    let mut poll = libc::pollfd { fd, events: events as i16, revents: 0 };
    let timeout = delay.map(|d| libc::timespec {
        tv_sec: d.as_secs() as _, tv_nsec: d.subsec_nanos().into(),
    });
    let timeout = timeout.as_ref().map_or(ptr::null(), ptr::from_ref);
    let mask = crate::service_event::SignalMask::block_termination()
        .map_err(|_| "Cannot block termination during LED wait")?;
    if signals::stopped() { return Ok(()); }
    // poll, timeout and the original signal mask live for the entire wait.
    let result = unsafe { libc::ppoll(&mut poll, 1, timeout, mask.previous()) };
    if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
        return Err("Cannot wait for LED requests".into());
    }
    Ok(())
}

pub fn run(mode: Option<&std::ffi::OsStr>) -> Result<(), String> {
    let (torch_mode, off) = match mode {
        None => (false, false),
        Some(mode) if mode == "--torch" => (true, false),
        Some(mode) if mode == "--torch-off" => (true, true),
        _ => return Err("Unknown LED service mode".into()),
    };
    torch::require_confinement()?;
    let _signals = RestoreSignals::install("Cannot handle LED broker termination")?;
    let state = if torch_mode { State::Torch(torch::Actuator::open()?) } else { State::rgb()? };
    if off { return Ok(()); }
    state.status()?;
    let mut table = vec![Vtable::start(), Vtable::method(c"Status", c"", request)];
    let (name, path, interface) = if torch_mode {
        table.extend([Vtable::method(c"SetEnabled", c"b", request), Vtable::method(c"SetBrightness", c"u", request)]);
        (c"org.senemos.Uke.Torch", c"/org/senemos/Uke/Torch", c"org.senemos.Uke.Torch1")
    } else {
        table.extend([Vtable::method(c"SetColor", c"su", request), Vtable::method(c"TestColors", c"", request),
            Vtable::method(c"Notify", c"ssuu", request), Vtable::method(c"CancelNotification", c"", request),
            Vtable::method(c"Automatic", c"", request)]);
        (c"org.senemos.Uke.Rgb", c"/org/senemos/Uke/Rgb", c"org.senemos.Uke.Rgb1")
    };
    table.push(Vtable::end());
    let mut state = RefCell::new(state);
    let mut raw = ptr::null_mut();
    // The bus releases its floating slot before the table and callback state drop.
    if unsafe { sd_bus_open_system(&mut raw) } < 0 { return Err("System bus unavailable".into()); }
    let _bus = Bus(NonNull::new(raw).ok_or("System bus unavailable")?);
    if unsafe { sd_bus_set_method_call_timeout(raw, 2_000_000) } < 0 { return Err("Cannot bound LED bus calls".into()); }
    if unsafe { sd_bus_add_object_vtable(raw, ptr::null_mut(), path.as_ptr(), interface.as_ptr(), table.as_ptr(),
        (&mut state as *mut RefCell<State>).cast()) } < 0 { return Err("Cannot register LED interface".into()); }
    if unsafe { sd_bus_request_name(raw, name.as_ptr(), 0) } < 0 { return Err("Another LED broker owns the interface".into()); }
    while !signals::stopped() {
        let mut drained = false;
        for _ in 0..32 {
            if signals::stopped() { break; }
            match unsafe { sd_bus_process(raw, ptr::null_mut()) } {
                result if result < 0 => return Err("RGB bus disconnected".into()),
                0 => { drained = true; break; }
                _ => (),
            }
        }
        if signals::stopped() { break; }
        let delay = state.borrow_mut().advance()?;
        if drained { wait_for_request(raw, delay)?; }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_rgb_kernel_status_before_reporting() {
        let mut status = KernelStatus { abi: 1, mode: 4, rgb: 0x112233, brightness: 4, brightness_limit: 8,
            battery_valid: 1, battery_percent: 100, camera_active: 1, camera_source_seen: 1,
            last_io_error: -5, ..KernelStatus::default() };
        let value = status.report().unwrap();
        assert_eq!(value["mode"], "front-camera");
        assert_eq!(value["color"], "#112233");
        assert_eq!(value["brightness_percent"], 50);
        status.battery_percent = 101;
        assert!(status.report().is_err());
        status.battery_percent = 100;
        status.brightness = 9;
        assert!(status.report().is_err());
        status.brightness = 8;
        status.reserved = 1;
        assert!(status.report().is_err());
    }
}
