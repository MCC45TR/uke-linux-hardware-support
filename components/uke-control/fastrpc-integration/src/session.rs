// SPDX-License-Identifier: MIT

use std::ffi::{c_char, c_int, OsString};
use std::ptr;
use std::process::ExitCode;

mod policy;

type Start = unsafe extern "C" fn(c_int, *mut *mut c_char) -> c_int;

fn run(args: &[OsString]) -> u8 {
    let [session] = args else {
        eprintln!("Usage: uke-fastrpc-session root|sensors");
        return 64;
    };
    let (process, name) = if session == "root" {
        (b"rootpd\0".to_vec(), "root")
    } else if session == "sensors" {
        (b"sensorspd\0".to_vec(), "sensors")
    } else {
        eprintln!("Usage: uke-fastrpc-session root|sensors");
        return 64;
    };
    if !policy::scoped() {
        eprintln!("FastRPC session requires its scoped notify service.");
        return 78;
    }
    for symbol in [policy::REGISTER, policy::REGISTER_ONE] {
        if unsafe { libc::dlsym(libc::RTLD_DEFAULT, symbol.as_ptr()) }.is_null() {
            eprintln!("FastRPC session notification integration is unavailable.");
            return 78;
        }
    }
    let listener = unsafe { libc::dlopen(policy::LISTENER.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if listener.is_null() {
        eprintln!("Original Fedora ADSP listener is unavailable.");
        return 69;
    }
    let address = unsafe { libc::dlsym(listener, c"adsp_default_listener_start".as_ptr()) };
    if address.is_null() {
        unsafe { libc::dlclose(listener) };
        eprintln!("Original Fedora ADSP listener entry is unavailable.");
        return 69;
    }
    let start: Start = unsafe { std::mem::transmute(address) };
    let mut program = *b"uke-fastrpc-session\0";
    let mut process = process;
    let mut domain = *b"adsp\0";
    let mut arguments = [
        program.as_mut_ptr().cast(),
        process.as_mut_ptr().cast(),
        domain.as_mut_ptr().cast(),
        ptr::null_mut(),
    ];
    let result = unsafe { start(3, arguments.as_mut_ptr()) };
    unsafe { libc::dlclose(listener) };
    if result == 0 {
        eprintln!("FastRPC {name} session ended (status 0).");
    } else {
        eprintln!("FastRPC {name} session ended (status {:#x}).", result as u32);
    }
    75
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    run(&args).into()
}
