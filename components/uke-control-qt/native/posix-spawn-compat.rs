// SPDX-License-Identifier: MIT
#![no_std]

use core::ffi::{c_char, c_int, c_void};

extern "C" {
    fn posix_spawn_file_actions_addchdir_np(
        actions: *mut c_void,
        path: *const c_char,
    ) -> c_int;
}

/// # Safety
/// The caller supplies an initialized glibc file-actions object and a path
/// under the same contract as either of glibc's aliases.
#[no_mangle]
pub unsafe extern "C" fn __wrap_posix_spawn_file_actions_addchdir(
    actions: *mut c_void,
    path: *const c_char,
) -> c_int {
    unsafe { posix_spawn_file_actions_addchdir_np(actions, path) }
}
