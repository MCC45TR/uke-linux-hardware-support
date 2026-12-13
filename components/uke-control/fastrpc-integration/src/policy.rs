// SPDX-License-Identifier: MIT

use std::ffi::CStr;

pub const LISTENER: &CStr = c"libadsp_default_listener.so.1";
pub const REGISTER: &CStr = c"adsp_default_listener_register";
pub const REGISTER_ONE: &CStr = c"adsp_default_listener1_register";

pub fn scoped() -> bool {
    let mode = unsafe { libc::getenv(c"UKE_FASTRPC_NOTIFY".as_ptr()) };
    let socket = unsafe { libc::getenv(c"NOTIFY_SOCKET".as_ptr()) };
    !mode.is_null()
        && unsafe { CStr::from_ptr(mode) } == c"listener-v1"
        && !socket.is_null()
        && matches!(unsafe { *socket } as u8, b'/' | b'@')
}
