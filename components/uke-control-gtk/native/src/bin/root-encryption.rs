// SPDX-License-Identifier: MIT
//! Fixed Polkit entry point. Only the running kernel owns disk conversion.
#[path = "../../../shared/secret.rs"]
mod secret;
#[path = "../../../shared/system.rs"]
mod system;
use secret::{Secret, MAX};
use std::{
    ffi::{c_char, c_void},
    io::{self, Read, Write},
    os::{fd::OwnedFd, unix::process::CommandExt},
    process::{Command, ExitCode},
    ptr,
};

#[repr(C)]
struct Message {
    style: i32,
    text: *const c_char,
}
#[repr(C)]
struct Response {
    text: *mut c_char,
    code: i32,
}
#[repr(C)]
struct Conversation {
    callback:
        unsafe extern "C" fn(i32, *const *const Message, *mut *mut Response, *mut c_void) -> i32,
    data: *mut c_void,
}
#[link(name = "pam")]
extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        context: *const Conversation,
        handle: *mut *mut c_void,
    ) -> i32;
    fn pam_authenticate(handle: *mut c_void, flags: i32) -> i32;
    fn pam_acct_mgmt(handle: *mut c_void, flags: i32) -> i32;
    fn pam_end(handle: *mut c_void, status: i32) -> i32;
}
struct Input {
    password: *const c_char,
    used: bool,
}
const PAM_SILENT: i32 = 0x8000;
const PAM_DISALLOW_NULL_AUTHTOK: i32 = 1;
const PAM_PROMPT_ECHO_OFF: i32 = 1;
const PAM_CONV_ERR: i32 = 19;
const PAM_BUF_ERR: i32 = 5;
// libpam owns and frees successful replies. Only one hidden prompt is allowed.
unsafe extern "C" fn answer(
    n: i32,
    msg: *const *const Message,
    out: *mut *mut Response,
    data: *mut c_void,
) -> i32 {
    let input = &mut *data.cast::<Input>();
    if input.used
        || n != 1
        || msg.is_null()
        || (*msg).is_null()
        || out.is_null()
        || (**msg).style != PAM_PROMPT_ECHO_OFF
    {
        return PAM_CONV_ERR;
    }
    input.used = true;
    let reply = libc::calloc(1, size_of::<Response>()).cast::<Response>();
    if reply.is_null() {
        return PAM_BUF_ERR;
    }
    (*reply).text = libc::strdup(input.password);
    if (*reply).text.is_null() {
        libc::free(reply.cast());
        return PAM_BUF_ERR;
    }
    *out = reply;
    0
}
fn confirm(uid: u32, password: &mut Secret) -> bool {
    let mut input = Input {
        password: password.bytes().as_ptr().cast(),
        used: false,
    };
    let ctx = Conversation {
        callback: answer,
        data: ptr::from_mut(&mut input).cast(),
    };
    let mut pam = ptr::null_mut();
    // Synchronous calls in this single-threaded helper. ctx and input outlive pam_end.
    unsafe {
        let user = libc::getpwuid(uid);
        if user.is_null()
            || pam_start(
                c"uke-gtk-root-encryption".as_ptr(),
                (*user).pw_name,
                &ctx,
                &mut pam,
            ) != 0
        {
            return false;
        }
        let mut rc = pam_authenticate(pam, PAM_SILENT | PAM_DISALLOW_NULL_AUTHTOK);
        if rc == 0 {
            rc = pam_acct_mgmt(pam, PAM_SILENT)
        }
        pam_end(pam, rc) == 0 && rc == 0 && input.used
    }
}
fn execute() -> Option<u8> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 1
        || !matches!(args[0].as_str(), "encrypt" | "decrypt")
        || unsafe { libc::geteuid() != 0 || libc::isatty(0) != 0 }
    {
        return None;
    }
    let uid = std::env::var("PKEXEC_UID").ok()?;
    if !uid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let uid = uid
        .parse::<u32>()
        .ok()
        .filter(|n| *n >= 1000 && *n != 65534)?;
    let tool = format!("/usr/libexec/senemos-uke/{}/root-setup", system::release()?);
    if !std::path::Path::new(&tool).is_file() {
        return Some(70);
    }
    let limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    if unsafe {
        libc::setrlimit(libc::RLIMIT_CORE, &limit) != 0
            || libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) != 0
    } {
        return None;
    }
    let mut secret = Secret::new()?;
    let mut len = 0;
    // Read directly from fd 0 to avoid a second, buffered copy of the secret.
    let mut stdin = unsafe { std::fs::File::from_raw_fd(0) };
    while len <= MAX {
        match stdin.read(&mut secret.bytes()[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            _ => return None,
        }
    }
    let minimum = if args[0] == "decrypt" { 6 } else { 12 };
    if !(minimum..=MAX).contains(&len) || secret.bytes()[..len].contains(&0) {
        return Some(75);
    }
    if args[0] == "encrypt" && !confirm(uid, &mut secret) {
        return Some(75);
    }
    let (reader, mut writer) = io::pipe().ok()?;
    writer.write_all(&secret.bytes()[..len]).ok()?;
    drop(writer);
    drop(secret);
    let _ = Command::new(tool)
        .arg(&args[0])
        .stdin(OwnedFd::from(reader))
        .env_clear()
        .exec();
    None
}
use std::os::fd::FromRawFd;
fn main() -> ExitCode {
    execute().unwrap_or(1).into()
}
