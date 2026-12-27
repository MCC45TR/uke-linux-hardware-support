// SPDX-License-Identifier: MIT
mod adb;
mod gadget;
mod manager;
mod mtp;
mod native_profile;
mod profile;
mod trust;
mod watcher;
use profile::{Profile, MODES};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawFd, FromRawFd},
        net::{UnixDatagram, UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn ensure(condition: bool, why: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(why.to_string().into())
    }
}
fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
fn check(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(denied())
    }
}
fn read(p: impl AsRef<Path>) -> Result<String> {
    Ok(fs::read_to_string(p)?.trim().to_owned())
}
fn output(program: &str, args: &[&str]) -> Result<String> {
    let out = Command::new("/usr/bin/timeout")
        .arg("6")
        .arg(program)
        .args(args)
        .output()?;
    ensure(out.status.success(), &format!("{program} failed"))?;
    Ok(String::from_utf8(out.stdout)?.trim().into())
}
const SOCKET: &str = "/run/uke-usb-events/control";
const INSTALLED: &str = "/usr/libexec/uke-control/usb-session";
fn replaced() -> bool {
    let Ok(installed) = fs::symlink_metadata(INSTALLED) else {
        return false;
    };
    installed.is_file()
        && installed.uid() == 0
        && installed.mode() & 0o6022 == 0
        && installed.mode() & 0o001 != 0
        && fs::metadata("/proc/self/exe")
            .is_ok_and(|old| (old.dev(), old.ino()) != (installed.dev(), installed.ino()))
}
fn execute() -> Result<()> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--watch"] {
        return watcher::run();
    }
    if args == ["--serve"] {
        ensure(
            unsafe { libc::geteuid() } == 0
                && std::env::var("LISTEN_PID")? == std::process::id().to_string()
                && std::env::var("LISTEN_FDS")? == "1",
            "Expected systemd socket activation",
        )?;
        unsafe {
            libc::umask(0o077);
            libc::fcntl(3, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        return manager::serve(unsafe { UnixListener::from_raw_fd(3) });
    }
    args.retain(|s| s != "--json");
    if args == ["capabilities"] {
        println!(
            "{}",
            json!({"functions":MODES.iter().map(|v|v.0).collect::<Vec<_>>(),"max_functions":4,"wireless_adb":false,"adb_isolated":true,"requires":"single_connection","session_access":true,"lock_policy":["continue","pause"],"availability":"validated on bind"})
        );
        return Ok(());
    }
    ensure(
        args.len() <= 4 && args.iter().all(|a| a.len() <= 128),
        "Invalid request",
    )?;
    let v = request(args)?;
    println!("{v}");
    Ok(())
}
fn request(args: Vec<String>) -> Result<Value> {
    let mut socket = UnixStream::connect(SOCKET)?;
    socket.set_read_timeout(Some(Duration::from_secs(115)))?;
    socket.write_all(&serde_json::to_vec(&args)?)?;
    socket.shutdown(std::net::Shutdown::Write)?;
    let v: Value = serde_json::from_reader(socket.take(65536))?;
    if let Some(err) = v["error"].as_str() {
        return Err(err.to_owned().into());
    }
    Ok(v)
}
fn main() {
    if let Err(e) = execute() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
