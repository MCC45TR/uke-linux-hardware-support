// SPDX-License-Identifier: MIT

use super::{observe, rates, refusal, setting, Roots};
use crate::client::text;
use std::ffi::{c_char, CStr};
use std::path::Path;

unsafe fn read_str<'a>(value: *const c_char) -> Option<&'a str> {
    if value.is_null() { return None; }
    unsafe { CStr::from_ptr(value) }.to_str().ok()
}

unsafe fn read_bytes<'a>(value: *const c_char, length: usize) -> Option<&'a str> {
    if value.is_null() { return None; }
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(value.cast(), length) }).ok()
}

/// The Qt caller owns the NUL-terminated strings throughout each call.
#[no_mangle]
unsafe extern "C" fn uke_qt_resource_setting(id: *const c_char, length: usize, proc: *const c_char, sys: *const c_char) -> *mut c_char {
    let (Some(id), Some(proc), Some(sys)) = (unsafe { read_bytes(id, length) }, unsafe { read_str(proc) }, unsafe { read_str(sys) }) else {
        return text("{}".into());
    };
    text(setting(id, Roots { proc: Path::new(proc), sys: Path::new(sys) }).to_string())
}

#[no_mangle]
unsafe extern "C" fn uke_qt_resource_observations(domain: *const c_char, proc: *const c_char, sys: *const c_char) -> *mut c_char {
    let (Some(domain), Some(proc), Some(sys)) = (unsafe { read_str(domain) }, unsafe { read_str(proc) }, unsafe { read_str(sys) }) else {
        return text("{}".into());
    };
    text(observe::snapshot(domain, Roots { proc: Path::new(proc), sys: Path::new(sys) }).to_string())
}

#[no_mangle]
unsafe extern "C" fn uke_qt_resource_refusal(document: *const c_char, value: *const c_char, length: usize) -> *mut c_char {
    let answer = (|| {
        let document = serde_json::from_str(unsafe { read_str(document) }?).ok()?;
        Some(refusal(&document, unsafe { read_bytes(value, length) }?))
    })().unwrap_or("provider_unavailable");
    text(answer.into())
}

#[no_mangle]
unsafe extern "C" fn uke_qt_resource_rates(before: *const c_char, after: *const c_char, seconds: f64) -> *mut c_char {
    let json = (|| {
        let before = serde_json::from_str(unsafe { read_str(before) }?).ok()?;
        let after = serde_json::from_str(unsafe { read_str(after) }?).ok()?;
        Some(rates(&before, &after, seconds))
    })();
    text(json.map_or_else(|| "{}".into(), |result| result.to_string()))
}
