// SPDX-License-Identifier: MIT
#![no_std]

use core::ffi::{c_char, c_int, c_void};

extern "C" {
    fn uke_qt_toolkit_open(argc: *mut c_int, argv: *mut *mut c_char) -> *mut c_void;
    fn uke_qt_toolkit_callbacks() -> *const c_void;
    fn uke_qt_toolkit_close(context: *mut c_void);
    fn uke_qt_run(
        argc: c_int,
        argv: *const *const c_char,
        callbacks: *const c_void,
        context: *mut c_void,
    ) -> c_int;
}

/// # Safety
/// The C runtime supplies the normal mutable argv array and its count.
#[no_mangle]
pub unsafe extern "C" fn main(mut argc: c_int, argv: *mut *mut c_char) -> c_int {
    if argc <= 0 || argv.is_null() {
        return 64;
    }
    // QApplication keeps the address of argc and rewrites argv in place.
    // Both must remain live until the Qt application is destroyed.
    let context = unsafe { uke_qt_toolkit_open(&mut argc, argv) };
    if context.is_null() {
        return 70;
    }
    let status = unsafe { uke_qt_run(argc, argv.cast(), uke_qt_toolkit_callbacks(), context) };
    unsafe { uke_qt_toolkit_close(context) };
    status
}
