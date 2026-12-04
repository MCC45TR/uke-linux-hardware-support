// SPDX-License-Identifier: MIT

use super::{Bus, BusError, BusSlot};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::ptr::{self, NonNull};

type Handle = *mut c_void;
pub(crate) type Callback = unsafe extern "C" fn(Handle, Handle, *mut BusError) -> c_int;

// Mirrors the public SD_BUS_* vtable macros on Fedora's 64-bit little-endian ABI.
// The RPM tests compare field offsets and entry sizes with the distribution header.
#[cfg(not(all(target_pointer_width = "64", target_endian = "little")))]
compile_error!("Uke sd-bus servers require a verified 64-bit little-endian ABI");

#[repr(C)]
pub(crate) struct Vtable { type_and_flags: u64, fields: VtableFields }
#[repr(C)]
union VtableFields { start: VtableStart, method: VtableMethod, signal: VtableSignal, empty: [usize; 6] }
#[repr(C)]
#[derive(Copy, Clone)]
struct VtableStart { size: usize, features: u64, format: *const c_uint, unused: [usize; 3] }
#[repr(C)]
#[derive(Copy, Clone)]
struct VtableMethod { name: *const c_char, signature: *const c_char, result: *const c_char,
    handler: Callback, offset: usize, names: *const c_char }
#[repr(C)]
#[derive(Copy, Clone)]
struct VtableSignal { name: *const c_char, signature: *const c_char, names: *const c_char, unused: [usize; 3] }
const _: () = assert!(std::mem::size_of::<Vtable>() == 56 && std::mem::offset_of!(Vtable, fields) == 8);

impl Vtable {
    pub(crate) fn start() -> Self {
        Self { type_and_flags: u64::from(b'<'), fields: VtableFields { start: VtableStart {
            size: std::mem::size_of::<Self>(), features: 1,
            format: ptr::addr_of!(sd_bus_object_vtable_format), unused: [0; 3],
        } } }
    }

    pub(crate) fn method(name: &'static CStr, signature: &'static CStr, handler: Callback) -> Self {
        Self::method_with_result(name, signature, c"s", handler)
    }

    pub(crate) fn method_with_result(name: &'static CStr, signature: &'static CStr, result: &'static CStr, handler: Callback) -> Self {
        const UNPRIVILEGED: u64 = 1 << (8 + 2);
        Self { type_and_flags: u64::from(b'M') | UNPRIVILEGED, fields: VtableFields { method: VtableMethod {
            name: name.as_ptr(), signature: signature.as_ptr(), result: result.as_ptr(), handler,
            offset: 0, names: c"".as_ptr(),
        } } }
    }

    pub(crate) fn signal(name: &'static CStr, signature: &'static CStr) -> Self {
        Self { type_and_flags: u64::from(b'S'), fields: VtableFields { signal: VtableSignal {
            name: name.as_ptr(), signature: signature.as_ptr(), names: c"".as_ptr(), unused: [0; 3],
        } } }
    }

    pub(crate) fn end() -> Self { Self { type_and_flags: u64::from(b'>'), fields: VtableFields { empty: [0; 6] } } }
}

#[link(name = "systemd")]
extern "C" {
    static sd_bus_object_vtable_format: c_uint;
    fn sd_bus_add_object_vtable(bus: Handle, slot: *mut Handle, path: *const c_char, interface: *const c_char,
        table: *const Vtable, userdata: Handle) -> c_int;
    fn sd_bus_request_name(bus: Handle, name: *const c_char, flags: u64) -> c_int;
    fn sd_bus_reply_method_return(message: Handle, signature: *const c_char, ...) -> c_int;
    fn sd_bus_error_set(error: *mut BusError, name: *const c_char, message: *const c_char) -> c_int;
}

struct StringMethod<F> { observe: F, error_name: &'static CStr }

impl Bus {
    pub(crate) fn serve_string<F: Fn() -> Result<String, String>>(&self, service: &'static CStr,
        path: &'static CStr, method: &'static CStr, error_name: &'static CStr, observe: F) -> Result<(), &'static str>
    {
        unsafe extern "C" fn dispatch<F: Fn() -> Result<String, String>>(
            message: Handle, data: Handle, error: *mut BusError,
        ) -> c_int {
            // The slot does not outlive this server's table or callback state.
            let state = unsafe { &*data.cast::<StringMethod<F>>() };
            let result = (state.observe)().and_then(|text| CString::new(text).map_err(|_| "Invalid response".into()));
            match result {
                Ok(text) => unsafe { sd_bus_reply_method_return(message, c"s".as_ptr(), text.as_ptr()) },
                Err(message) => {
                    let text = CString::new(message).ok();
                    let text = text.as_deref().unwrap_or(c"Cannot read state");
                    unsafe { sd_bus_error_set(error, state.error_name.as_ptr(), text.as_ptr()) }
                }
            }
        }

        let table = [Vtable::start(), Vtable::method(method, c"", dispatch::<F>), Vtable::end()];
        let state = StringMethod { observe, error_name };
        let mut raw_slot = ptr::null_mut();
        let raw = self.0.as_ptr();
        let data = (&state as *const StringMethod<F>).cast_mut().cast();
        if unsafe { sd_bus_add_object_vtable(raw, &mut raw_slot, path.as_ptr(), service.as_ptr(), table.as_ptr(), data) } < 0 {
            return Err("Cannot acquire USB observer interface");
        }
        let _slot = BusSlot(NonNull::new(raw_slot).ok_or("Cannot register D-Bus object")?);
        if unsafe { sd_bus_request_name(raw, service.as_ptr(), 0) } < 0 {
            return Err("Cannot acquire USB observer interface");
        }
        loop {
            if !self.process().map_err(|_| "System bus disconnected")?
                && unsafe { super::sd_bus_wait(raw, u64::MAX) } < 0
            {
                return Err("System bus wait failed");
            }
        }
    }
}
