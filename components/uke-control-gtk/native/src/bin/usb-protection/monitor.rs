// SPDX-License-Identifier: MIT
//! One systemd event loop per service process. Never poll the device.
use super::{restrict, Policy};
use std::{
    ffi::{c_char, c_void, CStr},
    ptr::{null, null_mut},
};
type Handle = *mut c_void;
type Str = *const c_char;
#[link(name = "systemd")]
extern "C" {
    fn sd_event_default(event: *mut Handle) -> i32;
    fn sd_event_loop(event: Handle) -> i32;
    fn sd_event_exit(event: Handle, code: i32) -> i32;
    fn sd_bus_open_system(bus: *mut Handle) -> i32;
    fn sd_bus_attach_event(bus: Handle, event: Handle, priority: i64) -> i32;
    fn sd_bus_set_exit_on_disconnect(bus: Handle, b: i32) -> i32;
    fn sd_bus_add_match(
        bus: Handle,
        slot: *mut Handle,
        rule: Str,
        callback: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        user: Handle,
    ) -> i32;
    fn sd_bus_get_property(
        bus: Handle,
        dest: Str,
        path: Str,
        interface: Str,
        name: Str,
        error: Handle,
        reply: *mut Handle,
        kind: Str,
    ) -> i32;
    fn sd_bus_get_property_string(
        bus: Handle,
        dest: Str,
        path: Str,
        interface: Str,
        name: Str,
        error: Handle,
        value: *mut *mut c_char,
    ) -> i32;
    fn sd_bus_get_property_trivial(
        bus: Handle,
        dest: Str,
        path: Str,
        interface: Str,
        name: Str,
        error: Handle,
        kind: c_char,
        value: *mut i32,
    ) -> i32;
    fn sd_bus_message_read(message: Handle, format: Str, ...) -> i32;
    fn sd_bus_message_unref(message: Handle) -> Handle;
    fn sd_device_monitor_new(devices: *mut Handle) -> i32;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(
        devices: Handle,
        subsystem: Str,
        kind: Str,
    ) -> i32;
    fn sd_device_monitor_attach_event(devices: Handle, event: Handle) -> i32;
    fn sd_device_monitor_start(
        devices: Handle,
        callback: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        user: Handle,
    ) -> i32;
    fn sd_notify(unset: i32, state: Str) -> i32;
}
struct Watch {
    policy: Policy,
    bits: String,
    bus: Handle,
    event: Handle,
}
impl Watch {
    unsafe fn unlocked(&self) -> bool {
        let dest = c"org.freedesktop.login1".as_ptr();
        let session = c"org.freedesktop.login1.Session".as_ptr();
        let mut reply = null_mut();
        if sd_bus_get_property(
            self.bus,
            dest,
            c"/org/freedesktop/login1/seat/seat0".as_ptr(),
            c"org.freedesktop.login1.Seat".as_ptr(),
            c"ActiveSession".as_ptr(),
            null_mut(),
            &mut reply,
            c"(so)".as_ptr(),
        ) < 0
        {
            return false;
        }
        let mut id: Str = null();
        let mut path: Str = null();
        let mut class = null_mut();
        let parsed = sd_bus_message_read(reply, c"(so)".as_ptr(), &mut id, &mut path) > 0;
        let flag = |key: &CStr, expected| {
            let mut n = -1;
            sd_bus_get_property_trivial(
                self.bus,
                dest,
                path,
                session,
                key.as_ptr(),
                null_mut(),
                b'b' as c_char,
                &mut n,
            ) >= 0
                && n == expected
        };
        let ok = parsed
            && !id.is_null()
            && *id != 0
            && !path.is_null()
            && sd_bus_get_property_string(
                self.bus,
                dest,
                path,
                session,
                c"Class".as_ptr(),
                null_mut(),
                &mut class,
            ) >= 0
            && !class.is_null()
            && CStr::from_ptr(class) == c"user"
            && flag(c"Active", 1)
            && flag(c"LockedHint", 0);
        libc::free(class.cast());
        sd_bus_message_unref(reply);
        ok
    }
    fn refresh(&self) -> bool {
        let open = self.bits == "10" && unsafe { self.unlocked() };
        self.policy
            .apply(restrict(&self.bits, open))
            .map_err(|err| eprintln!("{err}"))
            .is_ok()
    }
}
unsafe extern "C" fn changed(_: Handle, user: Handle, _: Handle) -> i32 {
    let state = &*user.cast::<Watch>();
    if !state.refresh() {
        sd_event_exit(state.event, 1);
    }
    0
}
unsafe extern "C" fn device(_: Handle, _: Handle, user: Handle) -> i32 {
    changed(null_mut(), user, null_mut())
}
pub(super) fn watch(policy: Policy, bits: String) -> u8 {
    let mut state = Watch {
        policy,
        bits,
        bus: null_mut(),
        event: null_mut(),
    };
    let mut signals = null_mut();
    let mut devices = null_mut();
    // Resources live for this foreground process. All callbacks are dispatched
    // synchronously inside sd_event_loop, while state remains at this address.
    unsafe {
        if sd_event_default(&mut state.event) < 0
            || sd_bus_open_system(&mut signals) < 0
            || sd_bus_open_system(&mut state.bus) < 0
            || sd_bus_attach_event(signals, state.event, 0) < 0
            || sd_bus_set_exit_on_disconnect(signals, 1) < 0
        {
            return 1;
        }
        let user = std::ptr::from_ref(&state).cast_mut().cast();
        if state.bits == "10" {
            for rule in [c"type='signal',sender='org.freedesktop.login1',path_namespace='/org/freedesktop/login1'",c"type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.login1'"]{
                if sd_bus_add_match(signals,null_mut(),rule.as_ptr(),changed,user)<0{return 1}
            }
        }
        if sd_device_monitor_new(&mut devices) < 0 {
            return 1;
        }
        for (subsystem, kind) in [
            (c"usb", c"usb_device".as_ptr()),
            (c"udc", null()),
            (c"gadget", null()),
        ] {
            if sd_device_monitor_filter_add_match_subsystem_devtype(
                devices,
                subsystem.as_ptr(),
                kind,
            ) < 0
            {
                return 1;
            }
        }
        if sd_device_monitor_attach_event(devices, state.event) < 0
            || sd_device_monitor_start(devices, device, user) < 0
            || !state.refresh()
        {
            return 1;
        }
        sd_notify(0, c"READY=1".as_ptr());
        u8::from(sd_event_loop(state.event) != 0)
    }
}
