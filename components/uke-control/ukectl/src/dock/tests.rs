// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsStr};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use crate::bus::{Argument, Bus};

use super::{layout, mutter, plasma};

struct Fixture(Child);

impl Fixture {
    fn start() -> Self {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").expect("Private D-Bus session required");
        assert!(address.starts_with("unix:path=/tmp/"));
        let executable = std::env::var_os("UKE_DISPLAY_DOCK_FIXTURE").expect("Display dock fixture required");
        let mut fixture = Self(Command::new(executable).stdout(Stdio::piped()).spawn().unwrap());
        let reader = fixture.0.stdout.take().unwrap();
        let mut ready = String::new();
        BufReader::new(reader).read_line(&mut ready).unwrap();
        assert_eq!(ready, "ready\n");
        fixture
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Runtime(PathBuf);

impl Runtime {
    fn new() -> Self {
        let mut path = *b"/tmp/uke-dock.XXXXXX\0";
        assert!(!unsafe { libc::mkdtemp(path.as_mut_ptr().cast()) }.is_null());
        let path = CStr::from_bytes_with_nul(&path).unwrap().to_bytes();
        Self(Path::new(OsStr::from_bytes(path)).into())
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "requires a private compositor and user manager D-Bus fixture"]
fn private_bus_preserves_mutter_serial_verification_and_plasma_socket_admission() {
    let _fixture = Fixture::start();
    let bus = Bus::open(true).unwrap();
    let current = mutter::read(&bus).unwrap();
    assert_eq!(current.serial, 77);
    assert_eq!(current.layout_mode, 1);
    assert!(current.outputs[0].builtin && current.outputs[0].enabled);
    assert_eq!(current.outputs[1].underscan, Some(false));
    assert_eq!(current.outputs[1].color_mode, Some(1));
    assert!(!current.outputs[1].modes.iter().any(|mode| mode.id == "interlaced"));

    let set_policy = |lease, mirror| {
        let service = c"org.gnome.Mutter.DisplayConfig";
        bus.call_activating(service, c"/org/gnome/Mutter/DisplayConfig", service, c"SetFixturePolicy",
            &[Argument::Boolean(lease), Argument::Boolean(mirror)], "Missing test policy").unwrap();
    };
    set_policy(true, false);
    assert!(mutter::read(&bus).is_none());
    set_policy(false, true);
    assert!(mutter::read(&bus).is_none());
    set_policy(false, false);
    let target = layout::plan(&current).unwrap().target;
    assert!(mutter::apply(&bus, current.serial, &target));
    let live = mutter::read(&bus).unwrap();
    assert_eq!(live.serial, 78);
    assert!(layout::same_configuration(&live, &target));
    assert!(!mutter::apply(&bus, current.serial, &target));
    assert_eq!(mutter::read(&bus).unwrap().serial, 78);

    let runtime = Runtime::new();
    let inherited = Some(OsStr::new("wayland-old"));
    assert!(plasma::display(&bus, &runtime.0, inherited).is_none());
    let socket = runtime.0.join("wayland-1");
    let listener = UnixListener::bind(&socket).unwrap();
    assert_eq!(plasma::display(&bus, &runtime.0, inherited).as_deref(), Some(OsStr::new("wayland-1")));
    let old_path = runtime.0.join("wayland-old");
    let _old_listener = UnixListener::bind(&old_path).unwrap();
    assert_eq!(plasma::display(&bus, &runtime.0, inherited).as_deref(), Some(OsStr::new("wayland-1")));
    drop(listener);
    fs::remove_file(&socket).unwrap();
    symlink(&old_path, &socket).unwrap();
    assert_eq!(plasma::display(&bus, &runtime.0, inherited).as_deref(), Some(OsStr::new("wayland-old")));
    assert!(plasma::display(&bus, &runtime.0, Some(OsStr::new("../wayland-old"))).is_none());
    println!("Rust display dock native wire: Mutter verify and temporary apply, stale serial and local Wayland socket guards passed");
}
