// SPDX-License-Identifier: MIT
// This desktop client can request only the profile saved by the current user.
// The system broker checks the actual foreground seat and asks polkit for files.
use super::*;
use std::ffi::c_void;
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
    fn sd_bus_attach_event(bus: Ptr, e: Ptr, priority: i64) -> i32;
    fn sd_bus_set_exit_on_disconnect(bus: Ptr, enabled: i32) -> i32;
}
unsafe extern "C" fn update(_: Ptr, _: Ptr, data: Ptr) -> i32 {
    unsafe { *data.cast::<bool>() = true };
    0
}
pub fn run() -> Result<()> {
    if unsafe { libc::geteuid() } < 1000 || !Path::new("/sys/firmware/uke").is_dir() {
        return Ok(());
    }
    let mut changed = Box::new(true);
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
    }
    trust::start()?;
    let mut seen = None;
    loop {
        if *changed {
            *changed = false;
            let current = fs::metadata(manager::PARTNER)
                .ok()
                .map(|m| (m.dev(), m.ino()));
            if current.is_none() {
                seen = None
            } else if seen != current && request(vec!["auto".into()]).is_ok() {
                seen = current
            }
        }
        check(unsafe { sd_event_run(event, u64::MAX) } >= 0)?;
    }
}
