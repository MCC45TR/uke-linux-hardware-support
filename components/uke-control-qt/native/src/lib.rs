// SPDX-License-Identifier: MIT

use std::ffi::{c_char, CStr};

pub mod application;
mod brightness;
mod changelog;
mod charge;
mod client;
mod display;
pub mod display_balance;
mod display_cadence;
mod flashlight;
pub mod frequency;
mod guide;
mod hardware;
mod history;
mod kernel_read;
mod kernel_setting;
mod led;
pub mod miracast;
mod monitoring;
mod navigation;
mod ndef;
mod nfc;
mod observation;
mod overlay;
pub mod packages;
mod task_io;
#[cfg(test)]
mod plot;
pub mod resource;
mod session_launch;
mod session_report;
mod setting_actions;
mod settings_reads;
mod storage;
mod startup;
mod system_errors;
mod timeline;
mod usb;
pub mod waydroid;
pub mod wet_touch;

#[no_mangle]
pub extern "C" fn uke_qt_wet_touch_filter_value() -> i32 {
    wet_touch::device()
        .and_then(|path| wet_touch::read(&path))
        .map_or(-1, |enabled| enabled as i32)
}

/// # Safety
/// All three pointers refer to readable NUL-terminated strings throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_frequency_refusal(
    device: *const c_char,
    field: *const c_char,
    value: *const c_char,
) -> *mut c_char {
    let utf8 = |ptr: *const c_char| {
        if ptr.is_null() { None } else { unsafe { CStr::from_ptr(ptr) }.to_str().ok() }
    };
    let (Some(device), Some(field), Some(value)) = (utf8(device), utf8(field), utf8(value)) else {
        return client::text("invalid_field".into());
    };
    let refusal = serde_json::from_str(device).ok()
        .map_or("provider_not_supported", |device| frequency::refusal(&device, field, value));
    client::text(refusal.into())
}
