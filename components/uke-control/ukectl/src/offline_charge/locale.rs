// SPDX-License-Identifier: MIT

use std::ffi::CStr;

const DOMAIN: &CStr = c"uke-offline-charge";

extern "C" {
    fn bindtextdomain(domain: *const libc::c_char, directory: *const libc::c_char) -> *mut libc::c_char;
    fn bind_textdomain_codeset(domain: *const libc::c_char, codeset: *const libc::c_char) -> *mut libc::c_char;
    fn dgettext(domain: *const libc::c_char, message: *const libc::c_char) -> *mut libc::c_char;
}

pub(super) fn initialize() {
    // The system service inherits the system language from locale.conf.
    // Select messages and the matching Unicode font language before the sampler starts.
    unsafe {
        libc::setlocale(libc::LC_MESSAGES, c"".as_ptr());
        libc::setlocale(libc::LC_CTYPE, c"".as_ptr());
        bindtextdomain(DOMAIN.as_ptr(), c"/usr/share/locale".as_ptr());
        bind_textdomain_codeset(DOMAIN.as_ptr(), c"UTF-8".as_ptr());
    }
}

pub(super) fn translate(message: &'static CStr) -> &'static str {
    let result = unsafe { dgettext(DOMAIN.as_ptr(), message.as_ptr()) };
    if !result.is_null() {
        if let Ok(text) = unsafe { CStr::from_ptr(result) }.to_str() {
            return text;
        }
    }
    message.to_str().unwrap_or("")
}
