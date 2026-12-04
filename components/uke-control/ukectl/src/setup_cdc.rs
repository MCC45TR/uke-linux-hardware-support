// SPDX-License-Identifier: MIT

use crate::{boot, cdc, process, state};
use serde_json::{json, Value};
use std::ffi::{CStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const SETUP: &str = "/run/uke-control-setup";
const MANAGER: &str = "/run/senemos-uke";
const UDC: &str = "/sys/kernel/config/usb_gadget/uke_debug/UDC";
const CONSOLE: &str = "uke-control-setup-console.service";
const SETUP_SERVICE: &str = "uke-control-setup-cdc.service";
const FINISH_PATH: &str = "uke-control-setup-cdc-finish.path";
const COMMANDS: &[&str] = &["help", "status", "logs", "reboot bootloader"];

fn complete() -> Result<bool, String> {
    match fs::symlink_metadata("/etc/plasma-setup-done") {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("Cannot inspect setup state".into()),
    }
}

fn directory(path: &str, optional: bool) -> Result<Option<File>, String> {
    let error = "Untrusted setup state directory";
    let file = match OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path) {
        Ok(file) => file,
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(error.into()),
    };
    if !file.metadata().is_ok_and(|info| info.is_dir() && info.uid() == 0 && info.mode() & 0o022 == 0) {
        return Err(error.into());
    }
    Ok(Some(file))
}

fn open_at(directory: &File, name: &CStr, flags: libc::c_int, mode: libc::mode_t) -> io::Result<File> {
    // Fixed relative names are opened under the checked directory descriptor.
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, mode) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(fd) })
}

fn exact(parent: &File, name: &CStr, expected: &[u8], optional: bool) -> Result<bool, String> {
    let error = "Untrusted setup state file";
    let file = match open_at(parent, name, libc::O_RDONLY | libc::O_NONBLOCK, 0) {
        Ok(file) => file,
        Err(error) if optional && error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(error.into()),
    };
    if !file.metadata().is_ok_and(|info| info.is_file() && info.uid() == 0 && info.nlink() == 1
        && info.mode() & 0o022 == 0 && info.len() == expected.len() as u64)
    {
        return Err(error.into());
    }
    let mut contents = Vec::new();
    file.take(32).read_to_end(&mut contents).map_err(|_| "Invalid setup state contents")?;
    if contents != expected { return Err("Invalid setup state contents".into()); }
    Ok(true)
}

fn guard() -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 { return Err("Setup CDC requires root".into()); }
    boot::require_board().map_err(|_| "Setup CDC requires Uke/SM7675")?;
    let parent = directory("/etc/uke-control", false)?.ok_or("Untrusted setup state directory")?;
    exact(&parent, c"first-setup-cdc", b"v1\n", false)?;
    Ok(())
}

fn policy_lock() -> Result<File, String> {
    let error = "Cannot lock CDC policy";
    let parent = directory(state::DIRECTORY, false)?.ok_or(error)?;
    let lock = open_at(&parent, c"cdc-policy.lock", libc::O_RDWR | libc::O_CREAT | libc::O_NONBLOCK, 0o600)
        .map_err(|_| error)?;
    if !lock.metadata().is_ok_and(|info| info.is_file() && info.uid() == 0 && info.nlink() == 1
        && info.mode() & 0o777 == 0o600)
    {
        return Err(error.into());
    }
    loop {
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) } == 0 { return Ok(lock); }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted { return Err(error.into()); }
    }
}

fn saved() -> Result<bool, String> {
    cdc::saved(&Path::new(state::DIRECTORY).join("cdc-on"))
}

fn claimed() -> Result<bool, String> {
    let Some(parent) = directory(SETUP, true)? else { return Ok(false) };
    exact(&parent, c"cdc-owned", b"v1\n", true)
}

fn claim() -> Result<(), String> {
    if let Err(error) = DirBuilder::new().mode(0o700).create(SETUP) {
        if error.kind() != io::ErrorKind::AlreadyExists { return Err("Cannot create setup runtime".into()); }
    }
    let parent = directory(SETUP, false)?.ok_or("Untrusted setup state directory")?;
    let name = c"cdc-owned";
    let mut record = match open_at(&parent, name, libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY, 0o600) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && exact(&parent, name, b"v1\n", true)? => return Ok(()),
        Err(_) => return Err("Cannot create temporary CDC ownership".into()),
    };
    if record.write_all(b"v1\n").is_err() {
        unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0); }
        return Err("Cannot record temporary CDC ownership".into());
    }
    Ok(())
}

fn udc() -> Result<Vec<u8>, String> {
    state::read_bounded(Path::new(UDC), 128).map_err(|_| "Invalid setup controller".into())
}

fn ready() -> Result<bool, String> {
    if complete()? { return Ok(false); }
    let Some(parent) = directory(MANAGER, true)? else { return Ok(false) };
    if !exact(&parent, c"usb-gadget-profile", b"manual-acm\n", true)? { return Ok(false); }
    Ok(udc().is_ok_and(|value| !matches!(value.as_slice(), b"" | b"\n" | b"unavailable\n")))
}

fn run_command(program: &str, args: &[&str], seconds: u64, limit: usize) -> process::Report {
    process::bounded_report(Command::new(program).args(args), Duration::from_secs(seconds), limit)
}

fn finish() -> Result<u8, String> {
    if !complete()? { return Err("Plasma setup has not completed".into()); }
    let systemctl = "/usr/bin/systemctl";
    let status = run_command(systemctl, &["stop", CONSOLE], 20, 4096).status;
    if status != 0 { return Ok(status); }
    {
        let _lock = policy_lock()?;
        if claimed()? {
            if !saved()? {
                let (status, output) = cdc::one_shot(false, true)?;
                if status != 0 { eprint!("{output}"); return Ok(status); }
            }
            fs::remove_file(Path::new(SETUP).join("cdc-owned")).map_err(|_| "Cannot release setup CDC claim")?;
        }
    }
    let status = run_command(systemctl, &["disable", SETUP_SERVICE, FINISH_PATH], 20, 4096).status;
    if status != 0 { return Ok(status); }
    let status = run_command(systemctl, &["--no-block", "stop", SETUP_SERVICE, FINISH_PATH], 5, 4096).status;
    if status != 0 { return Ok(status); }
    println!("{}", json!({"setup_cdc":"finished", "saved_policy_changed": false}));
    Ok(0)
}

fn apply() -> Result<u8, String> {
    if complete()? { return finish(); }
    let _lock = policy_lock()?;
    if !saved()? { claim()?; }
    let (status, output) = cdc::one_shot(true, true)?;
    if status == 69 {
        println!("{}", json!({"setup_cdc":"waiting_for_device_role", "saved_policy_changed": false}));
        return Ok(0);
    }
    println!("{output}");
    Ok(status)
}

fn poll(file: &File, events: libc::c_short, timeout: libc::c_int) -> io::Result<libc::c_short> {
    let mut target = libc::pollfd { fd: file.as_raw_fd(), events, revents: 0 };
    if unsafe { libc::poll(&mut target, 1, timeout) } < 0 { return Err(io::Error::last_os_error()); }
    Ok(target.revents)
}

fn wait_configured(file: &mut File) -> Result<(), String> {
    let mut state = [0; 64];
    loop {
        file.rewind().map_err(|_| "Cannot seek UDC state")?;
        let count = match file.read(&mut state) {
            Ok(count) if (1..state.len()).contains(&count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            _ => return Err("Cannot read UDC state".into()),
        };
        if &state[..count] == b"configured\n" { return Ok(()); }
        loop {
            match poll(file, libc::POLLPRI, -1) {
                Ok(events) if events != 0 && events & libc::POLLNVAL == 0 => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                _ => return Err("Cannot wait for USB configuration".into()),
            }
        }
    }
}

fn response(file: &mut File, value: Value) -> Result<(), String> {
    let output = format!("{value}\n");
    let mut remaining = output.as_bytes();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !remaining.is_empty() {
        let time = deadline.saturating_duration_since(Instant::now()).as_millis() as libc::c_int;
        if time == 0 { return Err("Setup host stopped reading".into()); }
        match poll(file, libc::POLLOUT, time) {
            Ok(events) if events != 0 && events & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) == 0 => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            _ => return Err("Setup USB write disconnected".into()),
        }
        match file.write(remaining) {
            Ok(count) if count != 0 => remaining = &remaining[count..],
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => continue,
            _ => return Err("Cannot write setup response".into()),
        }
    }
    Ok(())
}

fn controller(input: &[u8]) -> Option<&str> {
    let input = std::str::from_utf8(input.strip_suffix(b"\n")?).ok()?;
    (!input.is_empty() && input.len() < 64 && !matches!(input, "." | "..")
        && input.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte))).then_some(input)
}

fn terminal() -> Result<File, String> {
    let error = "Untrusted setup CDC terminal";
    let tty = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOCTTY | libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open("/dev/ttyGS0").map_err(|_| error)?;
    let fd = tty.as_raw_fd();
    let info = tty.metadata().map_err(|_| error)?;
    if !info.file_type().is_char_device() || info.uid() != 0 || info.nlink() != 1 || info.mode() & 0o002 != 0
        || unsafe { libc::isatty(fd) } != 1
    {
        return Err(error.into());
    }
    let identity = state::read_bounded(Path::new("/sys/class/tty/ttyGS0/dev"), 64).map_err(|_| "Invalid setup terminal identity")?;
    let number = |number: &str| state::decimal(number).ok().and_then(|number| u32::try_from(number).ok());
    let (major, minor) = std::str::from_utf8(&identity).ok().and_then(|line| line.strip_suffix('\n'))
        .and_then(|line| line.split_once(':')).ok_or("Invalid setup terminal identity")?;
    let (major, minor) = number(major).zip(number(minor)).ok_or("Setup terminal differs from its kernel device")?;
    if info.rdev() != libc::makedev(major, minor) {
        return Err("Setup terminal differs from its kernel device".into());
    }
    let mut mode = MaybeUninit::<libc::termios>::uninit();
    unsafe {
        if libc::tcgetattr(fd, mode.as_mut_ptr()) != 0 { return Err("Cannot inspect setup terminal".into()); }
        libc::cfmakeraw(mode.as_mut_ptr());
        if libc::tcsetattr(fd, libc::TCSANOW, mode.as_ptr()) != 0 { return Err("Cannot configure setup terminal".into()); }
    }
    Ok(tty)
}

#[derive(Debug, PartialEq, Eq)]
enum Request { Help, Status, Logs, Bootloader, Invalid }

fn request(input: &[u8]) -> Request {
    match input {
        b"help" => Request::Help,
        b"status" => Request::Status,
        b"logs" => Request::Logs,
        b"reboot bootloader" => Request::Bootloader,
        _ => Request::Invalid,
    }
}

fn console() -> Result<u8, String> {
    if !ready()? { return Err("The first-setup CDC endpoint is not owned and ready".into()); }
    let selection = udc()?;
    let name = controller(&selection).ok_or("Invalid setup controller name")?;
    let path = Path::new("/sys/class/udc").join(name).join("state");
    let mut state = File::open(path).map_err(|_| "Cannot open setup UDC state")?;
    wait_configured(&mut state)?;
    if !ready()? { return Err("Setup CDC ownership changed".into()); }

    let mut tty = terminal()?;
    response(&mut tty, json!({"schema":"org.uke.setup-cdc.v1", "commands": COMMANDS, "root_shell": false}))?;
    let mut input = Vec::with_capacity(63);
    let mut byte = [0];
    loop {
        match poll(&tty, libc::POLLIN, -1) {
            Ok(events) if events & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 => return Ok(0),
            Ok(events) if events != 0 => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            _ => return Err("Cannot wait for setup input".into()),
        }
        match tty.read(&mut byte) {
            Ok(0) => return Ok(0),
            Ok(_) => {}
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => continue,
            Err(_) => return Ok(0),
        }
        if !matches!(byte[0], b'\r' | b'\n') {
            if !(32..=126).contains(&byte[0]) || input.len() == 63 { return Ok(65); }
            input.push(byte[0]);
            continue;
        }
        if input.is_empty() { continue; }
        if !ready()? { return Err("First-setup CDC ownership or completion changed".into()); }
        let reply = match request(&input) {
            Request::Help => json!({"commands": COMMANDS}),
            Request::Status => {
                let mut name = MaybeUninit::<libc::utsname>::uninit();
                if unsafe { libc::uname(name.as_mut_ptr()) } != 0 { return Err("Cannot read kernel identity".into()); }
                let name = unsafe { name.assume_init() };
                let release = unsafe { CStr::from_ptr(name.release.as_ptr()) }.to_string_lossy();
                json!({"setup_active": true, "kernel": release})
            }
            Request::Logs => {
                let report = run_command("/usr/bin/journalctl", &["-b", "-k", "-n", "128", "--no-pager", "-o", "short-monotonic"], 5, 16384);
                json!({"status":report.status, "truncated":report.truncated, "kernel_log":String::from_utf8_lossy(&report.output)})
            }
            Request::Bootloader => {
                response(&mut tty, json!({"requested": "reboot bootloader"}))?;
                let report = run_command("/usr/bin/systemctl", &["--no-block", "--reboot-argument=bootloader", "reboot"], 8, 4096);
                if report.status != 0 {
                    response(&mut tty, json!({"status": report.status, "error": String::from_utf8_lossy(&report.output)}))?;
                }
                return Ok(report.status);
            }
            Request::Invalid => json!({"error": "unknown_command"}),
        };
        response(&mut tty, reply)?;
        input.clear();
    }
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    let [operation] = args else { return Err("Expected setup-cdc apply, finish, ready or console".into()) };
    let operation = operation.to_str().filter(|value| matches!(*value, "apply" | "finish" | "ready" | "console"))
        .ok_or("Unknown setup CDC operation")?;
    guard()?;
    match operation {
        "apply" => apply(),
        "finish" => finish(),
        "ready" => Ok(u8::from(!ready()?)),
        "console" => console(),
        _ => Err("Unknown setup CDC operation".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_existing_setup_commands_and_valid_udc_names() {
        assert_eq!(request(b"help"), Request::Help);
        assert_eq!(request(b"status"), Request::Status);
        assert_eq!(request(b"logs"), Request::Logs);
        assert_eq!(request(b"reboot bootloader"), Request::Bootloader);
        for command in [&b"sh"[..], b"help;sh", b"reboot", b"reboot bootloader ", b"logs --all"] {
            assert_eq!(request(command), Request::Invalid);
        }
        assert_eq!(controller(b"a600000.dwc3\n"), Some("a600000.dwc3"));
        for path in [&b"../udc\n"[..], b"..\n", b"udc\ninvalid\n", b"udc"] {
            assert_eq!(controller(path), None);
        }
    }
}
