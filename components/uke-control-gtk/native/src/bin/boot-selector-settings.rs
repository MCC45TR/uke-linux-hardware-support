// SPDX-License-Identifier: MIT
#[path = "../../../shared/system.rs"]
mod system;
use std::{
    ffi::CString,
    fs::OpenOptions,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    ptr::null,
};
fn valid(a: &[String]) -> bool {
    let system = |s: &str| matches!(s, "android" | "fedora");
    let number = |s: &str, min: u64, max: u64| {
        s.parse::<u64>()
            .is_ok_and(|n| (min..=max).contains(&n) && n.to_string() == s)
    };
    a.len() == 6
        && number(&a[0], 1, u64::MAX)
        && matches!(a[1].as_str(), "menu" | "cover")
        && system(&a[2])
        && number(&a[3], 0, 60)
        && number(&a[4], 0, 1)
        && system(&a[5])
}
fn run() -> Option<u8> {
    let a: Vec<_> = std::env::args().skip(1).collect();
    if !valid(&a) {
        return Some(64);
    }
    if unsafe { libc::geteuid() } != 0 {
        return Some(77);
    }
    let path = format!("/usr/lib/modules/{}/uke-boot-selector", system::release()?);
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(&path)
        .ok()?;
    let m = file.metadata().ok()?;
    if !m.is_file() || m.uid() != 0 || m.mode() & 0o122 != 0o100 {
        return None;
    }
    let words: Vec<_> = [path, "configure-active".into()]
        .into_iter()
        .chain(a)
        .map(CString::new)
        .collect::<Result<_, _>>()
        .ok()?;
    let argv: Vec<_> = words.iter().map(|s| s.as_ptr()).chain([null()]).collect();
    // Use the checked file and keep words alive through exec.
    unsafe {
        libc::fexecve(file.as_raw_fd(), argv.as_ptr(), [null()].as_ptr());
    }
    None
}
fn main() -> std::process::ExitCode {
    run().unwrap_or(69).into()
}
#[test]
fn validate_generation_and_timeout() {
    let mut a = ["4", "menu", "fedora", "60", "0", "android"].map(String::from);
    assert!(valid(&a));
    for bad in ["-1", "61", "001", "+2"] {
        a[3] = bad.into();
        assert!(!valid(&a))
    }
}
