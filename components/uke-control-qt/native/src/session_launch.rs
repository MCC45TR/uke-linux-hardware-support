// SPDX-License-Identifier: MIT

use std::ffi::{c_char, CStr, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;

const MODULES: [&str; 6] = [
    "kcm_powerdevilprofilesconfig", "kcm_screenlocker", "kcm_kscreen",
    "kcm_pulseaudio", "kcm_networkmanagement", "kcm_bluetooth",
];

fn module(id: &str, plugins: &Path) -> Option<&'static str> {
    if !plugins.is_absolute() {
        return None;
    }
    let id = MODULES.into_iter().find(|candidate| *candidate == id)?;
    plugins.join("plasma/kcms/systemsettings").join(format!("{id}.so")).is_file().then_some(id)
}

fn module_command(id: &str) -> Command {
    let mut command = Command::new("/usr/bin/systemsettings");
    command.arg(id);
    command
}

fn overlay_command(executable: &Path) -> Option<Command> {
    if !executable.is_absolute() {
        return None;
    }
    let mut command = Command::new(executable);
    command.arg("--display-overlay");
    Some(command)
}

fn start(mut command: Command) -> io::Result<()> {
    let (send, receive) = mpsc::channel::<Child>();
    thread::Builder::new().name("uke-session-child".into()).spawn(move || {
        if let Ok(mut child) = receive.recv() {
            let _ = child.wait();
        }
    })?;
    command.stdin(Stdio::null());
    // The new session must outlive the caller and may not inherit GUI descriptors.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0
                || libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, libc::CLOSE_RANGE_CLOEXEC) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    send.send(child).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
}

unsafe fn available_module(id: *const u8, id_len: usize, plugins: *const c_char) -> Option<&'static str> {
    if id.is_null() || id_len > 32 || plugins.is_null() || !Path::new("/usr/bin/systemsettings").is_file() {
        return None;
    }
    let id = std::str::from_utf8(unsafe { std::slice::from_raw_parts(id, id_len) }).ok()?;
    let plugins = Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(plugins) }.to_bytes()));
    module(id, plugins)
}

/// # Safety
/// The ID must point to its stated number of readable bytes. The path is NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_native_module_available(id: *const u8, id_len: usize, plugins: *const c_char) -> bool {
    (unsafe { available_module(id, id_len, plugins) }).is_some()
}

/// # Safety
/// The ID must point to its stated number of readable bytes. The path is NUL-terminated.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_native_module_open(id: *const u8, id_len: usize, plugins: *const c_char) -> bool {
    (unsafe { available_module(id, id_len, plugins) }).is_some_and(|id| start(module_command(id)).is_ok())
}

pub(crate) fn open_overlay(executable: &Path) -> bool {
    overlay_command(executable).is_some_and(|command| start(command).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn opens_only_the_expected_module_and_the_absolute_overlay_application() {
        let root = std::env::temp_dir().join(format!("uke-qt-native-module-{}", std::process::id()));
        let plugins = root.join("plasma/kcms/systemsettings");
        fs::create_dir_all(&plugins).unwrap();
        fs::write(plugins.join("kcm_kscreen.so"), b"fixture").unwrap();
        let id = module("kcm_kscreen", &root).unwrap();
        assert!(module("kcm_bluetooth", &root).is_none());
        assert!(module("../kcm_kscreen", &root).is_none());
        assert!(module("kcm_kscreen", Path::new(".")).is_none());
        let settings = module_command(id);
        assert_eq!(settings.get_program(), "/usr/bin/systemsettings");
        assert!(settings.get_args().eq([OsStr::new(id)]));
        assert!(overlay_command(Path::new("uke-control-qt")).is_none());
        let overlay = overlay_command(Path::new("/path with spaces/uke-control-qt")).unwrap();
        assert_eq!(overlay.get_program(), "/path with spaces/uke-control-qt");
        assert!(overlay.get_args().eq([OsStr::new("--display-overlay")]));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn detached_child_uses_its_own_session_and_reports_spawn_failure() {
        assert_eq!(start(Command::new("/no-uke-qt-test-program")).unwrap_err().kind(), io::ErrorKind::NotFound);
        let root = std::env::temp_dir().join(format!("uke-qt-detached-child-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut process = Command::new("/usr/bin/bash");
        process.args(["-c", r#"read -r pid comm state ppid pgrp sid rest < /proc/self/stat
if [[ $pid == "$sid" ]]; then printf 'detached' > "$1"; fi"#, "test"]);
        let evidence = root.join("proof");
        process.arg(&evidence);
        start(process).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while fs::read(&evidence).ok().as_deref() != Some(b"detached") {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(std::time::Duration::from_millis(10));
        }
        fs::remove_dir_all(&root).unwrap();
    }
}
