// SPDX-License-Identifier: MIT
// Native loader notification shim for the original Fedora listener.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

mod policy;

static NOTIFIED: AtomicBool = AtomicBool::new(false);

#[link(name = "systemd")]
extern "C" {
    fn sd_notify(unset_environment: c_int, state: *const c_char) -> c_int;
}

fn original(symbol: &CStr) -> *mut c_void {
    let listener = unsafe { libc::dlopen(policy::LISTENER.as_ptr(), libc::RTLD_NOW | libc::RTLD_NOLOAD) };
    if listener.is_null() {
        return ptr::null_mut();
    }
    let address = unsafe { libc::dlsym(listener, symbol.as_ptr()) };
    unsafe { libc::dlclose(listener) };
    address
}

fn unavailable() -> c_int {
    unsafe { *libc::__errno_location() = libc::ENOSYS };
    -libc::ENOSYS
}

fn ready(result: c_int) -> c_int {
    let errno = unsafe { *libc::__errno_location() };
    if result == 0 && policy::scoped() && !NOTIFIED.swap(true, Ordering::AcqRel) {
        if unsafe { sd_notify(0, c"READY=1".as_ptr()) } <= 0 {
            NOTIFIED.store(false, Ordering::Release);
        }
    }
    unsafe { *libc::__errno_location() = errno };
    result
}

#[no_mangle]
pub extern "C" fn adsp_default_listener_register() -> c_int {
    let address = original(policy::REGISTER);
    if address.is_null() || address == adsp_default_listener_register as *const () as *mut c_void {
        return unavailable();
    }
    let next: unsafe extern "C" fn() -> c_int = unsafe { std::mem::transmute(address) };
    ready(unsafe { next() })
}

#[no_mangle]
pub extern "C" fn adsp_default_listener1_register(listener: u64) -> c_int {
    let address = original(policy::REGISTER_ONE);
    if address.is_null() || address == adsp_default_listener1_register as *const () as *mut c_void {
        return unavailable();
    }
    let next: unsafe extern "C" fn(u64) -> c_int = unsafe { std::mem::transmute(address) };
    ready(unsafe { next(listener) })
}
