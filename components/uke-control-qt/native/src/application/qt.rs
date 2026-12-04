// SPDX-License-Identifier: MIT

use super::application_scope;
use crate::client::text;
use std::ffi::c_char;

/// The Qt caller owns the buffer of `length` bytes throughout this call.
#[no_mangle]
unsafe extern "C" fn uke_qt_application_scope(unit: *const c_char, length: usize) -> *mut c_char {
    if unit.is_null() { return text("{}".into()); }
    let bytes = unsafe { std::slice::from_raw_parts(unit.cast(), length) };
    let value = std::str::from_utf8(bytes).map_or_else(|_| "{}".into(), |unit| application_scope(unit).to_string());
    text(value)
}
