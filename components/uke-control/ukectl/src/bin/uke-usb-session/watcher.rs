// SPDX-License-Identifier: MIT
// This desktop client can request only the profile saved by the current user.
// The system broker checks the actual foreground seat and asks polkit for files.
use super::*;
use std::ffi::c_void;
use std::os::unix::process::CommandExt;
type Ptr = *mut c_void;
#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_device_monitor_new(ret: *mut Ptr) -> i32;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(
        m: Ptr,
        sub: *const libc::c_char,
        ty: *const libc::c_char,
    ) -> i32;
    fn sd_device_monitor_attach_event(m: Ptr, e: Ptr) -> i32;
    fn sd_device_monitor_start(
        m: Ptr,
        cb: unsafe extern "C" fn(Ptr, Ptr, Ptr) -> i32,
        data: Ptr,
    ) -> i32;
    fn sd_event_default(e: *mut Ptr) -> i32;
    fn sd_event_run(e: Ptr, timeout: u64) -> i32;
    fn sd_event_add_inotify(
        e: Ptr,
        source: *mut Ptr,
        path: *const libc::c_char,
        mask: u32,
        callback: unsafe extern "C" fn(Ptr, *const libc::inotify_event, Ptr) -> i32,
        data: Ptr,
    ) -> i32;
    fn sd_bus_attach_event(bus: Ptr, e: Ptr, priority: i64) -> i32;
    fn sd_bus_set_exit_on_disconnect(bus: Ptr, enabled: i32) -> i32;
}
unsafe extern "C" fn update(_: Ptr, _: Ptr, data: Ptr) -> i32 {
    unsafe { *data.cast::<bool>() = true };
    0
}
unsafe extern "C" fn installed(_: Ptr, event: *const libc::inotify_event, data: Ptr) -> i32 {
    // sd-event passes the variable-length name immediately after the header.
    let name =
        unsafe { std::slice::from_raw_parts(event.add(1).cast::<u8>(), (*event).len as usize) };
    if name.starts_with(b"usb-session\0") {
        unsafe { *data.cast::<bool>() = true };
    }
    0
}
fn refresh() {
    if replaced() {
        // Hold the dialog guard across exec. A pending request or an open
        // consent dialog must be handled by the original desktop client.
        if let Some(_idle) = trust::idle() {
            let err = Command::new(INSTALLED).arg("--watch").exec();
            eprintln!("Could not refresh USB preferences: {err}");
        }
    }
}
pub fn run() -> Result<()> {
    if unsafe { libc::geteuid() } < 1000 || !Path::new("/sys/firmware/uke").is_dir() {
        return Ok(());
    }
    let mut changed = Box::new(true);
    let mut upgrade = Box::new(false);
    let bus = manager::watch_bus(&mut changed)?;
    let mut event = std::ptr::null_mut();
    let mut monitor = std::ptr::null_mut();
    unsafe {
        check(
            sd_event_default(&mut event) >= 0
                && sd_bus_attach_event(bus, event, 0) >= 0
                && sd_bus_set_exit_on_disconnect(bus, 1) >= 0,
        )?;
        check(sd_device_monitor_new(&mut monitor) >= 0)?;
        for sub in [c"typec", c"usb_role"] {
            check(
                sd_device_monitor_filter_add_match_subsystem_devtype(
                    monitor,
                    sub.as_ptr(),
                    std::ptr::null(),
                ) >= 0,
            )?;
        }
        check(
            sd_device_monitor_attach_event(monitor, event) >= 0
                && sd_device_monitor_start(monitor, update, (&mut *changed as *mut bool).cast())
                    >= 0,
        )?;
        // An unavailable optional watch only defers the check until the
        // next cable event. It must never disable the actual USB monitor.
        let _ = sd_event_add_inotify(
            event,
            std::ptr::null_mut(),
            c"/usr/libexec/uke-control".as_ptr(),
            libc::IN_MOVED_TO | libc::IN_CLOSE_WRITE,
            installed,
            (&mut *upgrade as *mut bool).cast(),
        );
    }
    trust::start()?;
    let mut seen = None;
    loop {
        if *changed || *upgrade {
            let cable_event = std::mem::take(&mut *changed);
            let installed = std::mem::take(&mut *upgrade);
            match fs::metadata(manager::PARTNER) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if seen.take().is_some() || installed {
                        refresh();
                    }
                }
                Ok(m) if cable_event => {
                    let current = Some((m.dev(), m.ino()));
                    if seen != current {
                        refresh();
                        if request(vec!["auto".into()]).is_ok() {
                            seen = current;
                        }
                    }
                }
                _ => (),
            }
        }
        check(unsafe { sd_event_run(event, u64::MAX) } >= 0)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_exact_installation_event_requests_a_refresh() {
        #[repr(C)]
        struct Event {
            header: libc::inotify_event,
            name: [u8; 24],
        }
        for (name, want) in [
            ("usb-session", true),
            ("usb-session.rpmnew", false),
            ("usb-sessio", false),
            ("", false),
        ] {
            let mut event = Event {
                header: libc::inotify_event {
                    wd: 2,
                    mask: libc::IN_MOVED_TO,
                    cookie: 0,
                    len: if name.is_empty() { 0 } else { 24 },
                },
                name: [0; 24],
            };
            event.name[..name.len()].copy_from_slice(name.as_bytes());
            let mut changed = false;
            unsafe {
                installed(
                    std::ptr::null_mut(),
                    std::ptr::addr_of!(event).cast(),
                    (&mut changed as *mut bool).cast(),
                );
            }
            assert_eq!(changed, want);
        }
    }
}
