// SPDX-License-Identifier: MIT
// Service and CLI admission from the retained Uke authentication helper.

use std::ffi::{c_char, c_int, CStr, OsString};
use std::fs::OpenOptions;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::time::Instant;

use crate::managed_firmware::read_pogo_auth_image;
use crate::pogo_desktop::authentication_bridge_attached;

use super::bridge::{board, Bridge};
use super::protocol::{self, require, Bridge as _, Outcome};
use super::runtime::{published_unstable_release, stopped, StopWakeup};
use super::tee::Transport;

const USAGE: &str = "Usage: uke-pogo-auth --check [KERNEL_RELEASE] | --serve | --once | --bridge-attached";
const TEE_IOC_VERSION: libc::c_ulong = 0x800c_a400;
const TEE_IMPL_ID_QTEE: u32 = 4;
const TEE_GEN_CAP_OBJREF: u32 = 1 << 4;

#[repr(C)]
struct TeeVersion { impl_id: u32, impl_caps: u32, gen_caps: u32 }

#[link(name = "systemd")]
extern "C" {
    fn sd_notify(unset: c_int, state: *const c_char) -> c_int;
}

fn current_release() -> io::Result<String> {
    let mut value = MaybeUninit::<libc::utsname>::uninit();
    require(unsafe { libc::uname(value.as_mut_ptr()) } == 0, "Cannot identify the running kernel")?;
    let value = unsafe { value.assume_init() };
    Ok(unsafe { CStr::from_ptr(value.release.as_ptr()) }.to_string_lossy().into_owned())
}

fn release_name(release: &str) -> io::Result<()> {
    require(release.len() < 128 && published_unstable_release(release),
        "Authentication candidates require an -unstable kernel ABI")
}

fn tee_identity() -> io::Result<()> {
    let tee = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open("/dev/tee0")?;
    let info = tee.metadata()?;
    require(info.file_type().is_char_device() && info.uid() == 0 && info.mode() & 0o022 == 0,
        "Protected TEE character device required")?;
    let mut version = TeeVersion { impl_id: 0, impl_caps: 0, gen_caps: 0 };
    require(unsafe { libc::ioctl(tee.as_raw_fd(), TEE_IOC_VERSION, &mut version) } == 0
        && version.impl_id == TEE_IMPL_ID_QTEE && version.gen_caps & TEE_GEN_CAP_OBJREF != 0,
        "The selected TEE is not QTEE with object-reference support")
}

fn serve(release: &str, once: bool) -> io::Result<i32> {
    require(unsafe { libc::geteuid() == 0 && libc::getuid() == 0 }, "Administrator authentication is required")?;
    release_name(release)?;
    let mut bridge = Bridge::open()?;
    if once { require(bridge.current()?.is_some(), "No pending kernel authentication challenge")?; }
    let wake = StopWakeup::install()?;
    let image = read_pogo_auth_image(release)?;
    tee_identity()?;
    let transport = Transport::open(&image)?;
    require(unsafe { sd_notify(0, c"READY=1".as_ptr()) } >= 0, "Cannot announce authentication provider readiness")?;
    println!("Uke authentication provider ready; waiting for the current kernel challenge");
    while !stopped() {
        if let Some(request) = bridge.current()? {
            let outcome = protocol::process(&request, |request| transport.issue(request), &mut bridge, Instant::now)?;
            match outcome {
                Outcome::Submitted => println!("Current token submitted; accessory acceptance is a separate result"),
                Outcome::Replaced if !once => continue,
                _ => println!("Expired or changed challenge discarded"),
            }
            if once { return Ok(i32::from(outcome != Outcome::Submitted)); }
        } else if once {
            return Err(io::Error::other("No pending kernel authentication challenge"));
        }
        bridge.wait(wake.fd())?;
    }
    Ok(0)
}

fn run(args: &[OsString]) -> io::Result<i32> {
    if matches!(args, [mode] if mode == "--bridge-attached") {
        return Ok(if authentication_bridge_attached() { 0 } else { 255 });
    }
    let mode = args.first().ok_or_else(|| io::Error::other(USAGE))?;
    board()?;
    let current = current_release()?;
    if mode == "--check" {
        require(args.len() <= 2, "Invalid firmware check arguments")?;
        let release = if let Some(release) = args.get(1) {
            release.to_str().ok_or_else(|| io::Error::other("Authentication candidates require an -unstable kernel ABI"))?
        } else { &current };
        release_name(release)?;
        read_pogo_auth_image(release)?;
        println!("Exact versioned Uke authentication image verified; no TEE object was opened");
        return Ok(0);
    }
    require(args.len() == 1 && (mode == "--once" || mode == "--serve"), "Unknown authentication operation")?;
    serve(&current, mode == "--once")
}

pub fn run_cli(args: &[OsString]) -> i32 {
    match run(args) {
        Ok(status) => status,
        Err(_) if stopped() => 0,
        Err(error) => { eprintln!("uke-pogo-auth: {error}"); 1 }
    }
}
