// SPDX-License-Identifier: MIT

#[path = "cover.rs"]
mod cover;
#[path = "transfer.rs"]
mod transfer;

use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};
use std::rc::Rc;
use std::time::Duration;

use crate::bus::{Bus, Message, NOTIFICATION_PATH, NOTIFICATION_SERVICE};
use crate::login;
use crate::service_event::{self, Event, Handle, Source};

use super::controller::{Controller, Environment, Notice};
use super::layout::{self, Layout};
use super::{mutter, plasma};

const DRM: &str = "/sys/class/drm";
const BUS_TIMEOUT: Duration = Duration::from_secs(2);
const SETTLE_USEC: u64 = 350_000;
const RESUME_USEC: u64 = 650_000;

type MonitorCallback = unsafe extern "C" fn(Handle, Handle, Handle) -> c_int;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_device_monitor_new(out: *mut Handle) -> c_int;
    fn sd_device_monitor_unref(monitor: Handle) -> Handle;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(
        monitor: Handle, subsystem: *const c_char, devtype: *const c_char,
    ) -> c_int;
    fn sd_device_monitor_attach_event(monitor: Handle, event: Handle) -> c_int;
    fn sd_device_monitor_start(monitor: Handle, callback: MonitorCallback, data: Handle) -> c_int;
}

struct DeviceMonitor<'session> {
    handle: NonNull<std::ffi::c_void>,
    _session: &'session Session,
}

impl<'session> DeviceMonitor<'session> {
    fn open(session: &'session Session) -> io::Result<Self> {
        let mut monitor = ptr::null_mut();
        service_event::result(unsafe { sd_device_monitor_new(&mut monitor) })?;
        let handle = NonNull::new(monitor).ok_or_else(|| io::Error::other("Missing DRM monitor"))?;
        let monitor = Self { handle, _session: session };
        let raw = monitor.handle.as_ptr();
        unsafe {
            service_event::result(sd_device_monitor_filter_add_match_subsystem_devtype(raw, c"drm".as_ptr(), ptr::null()))?;
            service_event::result(sd_device_monitor_attach_event(raw, session.event.raw()))?;
            service_event::result(sd_device_monitor_start(raw, topology, session.raw()))?;
        }
        Ok(monitor)
    }
}

impl Drop for DeviceMonitor<'_> {
    fn drop(&mut self) {
        unsafe { sd_device_monitor_unref(self.handle.as_ptr()); }
    }
}

struct Session {
    timer: RefCell<Option<Source>>,
    event: Event,
    system: Bus,
    user: Bus,
    controller: RefCell<Controller>,
    cover: cover::Restore,
    transfer: transfer::Guard,
    plasma: bool,
}

impl Session {
    fn raw(&self) -> Handle { (self as *const Self).cast_mut().cast() }

    fn schedule(&self, usec: u64) -> io::Result<()> {
        let mut timer = self.timer.borrow_mut();
        if let Some(timer) = timer.as_ref() {
            return timer.reschedule_relative(usec);
        }
        // The timer is retired before the session and its event loop can drop.
        *timer = Some(unsafe { self.event.monotonic_timer(usec, 25_000, timer_ready, self.raw()) }?);
        Ok(())
    }

    fn signal(&self, usec: u64) {
        if let Err(error) = self.schedule(usec) {
            eprintln!("Uke display dock: could not schedule an update: {error}");
        }
    }

    fn lid_changed(&self, message: &mut Message) {
        if !message.signature_is(c"sa{sv}as") || message.skip(c"s").is_none()
            || message.enter(b'a', c"{sv}") != Ok(true)
        {
            return;
        }
        while message.enter(b'e', c"sv") == Ok(true) {
            let Some(property) = message.string(b's') else { break; };
            if matches!(property.as_str(), "LidClosed" | "LidIsClosed" | "LidIsPresent") {
                self.signal(SETTLE_USEC);
                break;
            }
            if message.skip_variant().is_err() || message.exit().is_err() {
                break;
            }
        }
    }
}

unsafe extern "C" fn topology(_: Handle, _: Handle, data: Handle) -> c_int {
    let session = unsafe { &*data.cast::<Session>() };
    session.signal(SETTLE_USEC);
    0
}

unsafe extern "C" fn timer_ready(_: Handle, _: u64, data: Handle) -> c_int {
    let session = unsafe { &*data.cast::<Session>() };
    if let Ok(mut controller) = session.controller.try_borrow_mut() {
        controller.evaluate(session);
        if !controller.sleeping { session.cover.finish(session); }
    }
    0
}

fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path).ok()?.take(limit + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= limit).then_some(data)
}

fn is_uke() -> bool {
    read_bounded(Path::new("/proc/device-tree/compatible"), 8192).is_some_and(|bytes| {
        bytes.split(|byte| *byte == 0).any(|item| item == b"xiaomi,uke")
    })
}

fn property(
    bus: &Bus, service: &CStr, path: &CStr, interface: &CStr, name: &CStr,
) -> Option<bool> {
    let mut request = bus.request(service, path, c"org.freedesktop.DBus.Properties", c"Get")?;
    request.append_string(interface)?;
    request.append_string(name)?;
    let mut reply = bus.send(&request, BUS_TIMEOUT)?;
    reply.signature_is(c"v").then_some(())?;
    reply.variant(b'b').ok()?.as_bool()
}

fn texts(notice: Notice, tr: bool) -> (&'static CStr, &'static CStr) {
    let title = if tr { c"Harici ekranlar" } else { c"External displays" };
    let body = match (notice, tr) {
        (Notice::CloseCover, true) => c"Kılıfı kapatarak daha fazla ekrana görüntü verebilirsiniz. Devam etmek için kılıfı kapatın.",
        (Notice::CloseCover, false) => c"Closing the cover lets you use more external displays. Close the cover to continue.",
        (Notice::Ready, true) => c"İki monitör hazır. Kılıfı açınca tablet ekranı geri gelir.",
        (Notice::Ready, false) => c"Both monitors are ready. Open the cover to return to the tablet display.",
        (Notice::Fallback, true) => c"Bağlantı iki yüksek çözünürlüklü kipi kabul etmedi. Kullanılabilen ekran düzeni etkin.",
        (Notice::Fallback, false) => c"The link could not run both high-resolution modes. A compatible display layout is active.",
        (Notice::Rejected, true) => c"Bağlantı iki yüksek çözünürlüklü kipi kabul etmedi. Gerekirse tablet ekranı için kılıfı açın.",
        (Notice::Rejected, false) => c"The link could not run both high-resolution modes. Open the cover if you need the tablet display.",
    };
    (title, body)
}

impl Environment for Session {
    fn active_desktop(&self) -> bool { login::active_local_wayland_display() }

    fn two_connected_dp_outputs(&self) -> bool {
        let Ok(entries) = fs::read_dir(DRM) else { return false; };
        entries.flatten().filter(|entry| {
            let file = entry.file_name();
            file.to_str().is_some_and(|name| name.starts_with("card") && name.contains("-DP-"))
                && read_bounded(&entry.path().join("status"), 64).is_some_and(|status| {
                    status.split(|byte| byte.is_ascii_whitespace()).find(|field| !field.is_empty())
                        .is_some_and(|field| field == b"connected")
                })
        }).take(2).count() == 2
    }

    fn lid(&self) -> Option<bool> {
        let upower = c"org.freedesktop.UPower";
        if !property(&self.system, upower, c"/org/freedesktop/UPower", upower, c"LidIsPresent")? {
            return None;
        }
        property(&self.system, c"org.freedesktop.login1", c"/org/freedesktop/login1",
            c"org.freedesktop.login1.Manager", c"LidClosed")
    }

    fn read(&self) -> Option<Layout> {
        if self.plasma { plasma::read(&self.user, Path::new(DRM)) } else { mutter::read(&self.user) }
    }

    fn apply(&self, current: &Layout, desired: &Layout) -> bool {
        if !layout::same_outputs(current, desired) || !desired.outputs.iter().any(|output| output.enabled) {
            return false;
        }
        if self.plasma {
            plasma::apply(&self.user, Path::new(DRM), desired)
        } else {
            mutter::apply(&self.user, current.serial, desired)
        }
    }

    fn notify(&self, previous: u32, notice: Notice) -> Option<u32> {
        let tr = ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"].into_iter().find_map(|name| {
            std::env::var_os(name).filter(|value| !value.is_empty())
        }).is_some_and(|locale| locale.as_bytes().starts_with(b"tr"));
        let (title, body) = texts(notice, tr);
        let prompt = notice == Notice::CloseCover;
        let mut request = self.user.request(NOTIFICATION_SERVICE, NOTIFICATION_PATH, NOTIFICATION_SERVICE, c"Notify")?;
        request.forbid_activation()?;
        request.append_string(c"Uke Control")?;
        request.append_u32(previous)?;
        request.append_string(c"video-display")?;
        request.append_string(title)?;
        request.append_string(body)?;
        request.open(b'a', c"s")?;
        if prompt {
            request.append_string(c"skip")?;
            request.append_string(if tr { c"Otomatik geçişi atla" } else { c"Skip automatic switch" })?;
        }
        request.close()?;
        request.open(b'a', c"{sv}")?;
        request.close()?;
        request.append_i32(if prompt { 0 } else { 7500 })?;
        let mut reply = self.user.send(&request, BUS_TIMEOUT)?;
        if !reply.signature_is(c"u") { return None; }
        reply.unsigned().filter(|id| *id != 0)
    }

    fn close_notice(&self, previous: u32) {
        if let Some(mut request) = self.user.request(
            NOTIFICATION_SERVICE, NOTIFICATION_PATH, NOTIFICATION_SERVICE, c"CloseNotification",
        ) {
            if request.append_u32(previous).is_some() {
                let _ = self.user.send(&request, BUS_TIMEOUT);
            }
        }
    }
}

fn start(plasma: bool, gnome: bool) -> io::Result<()> {
    let session = Rc::new(Session {
        timer: RefCell::new(None),
        event: Event::open()?,
        system: Bus::open(false).ok_or_else(|| io::Error::other("System bus unavailable"))?,
        user: Bus::open(true).ok_or_else(|| io::Error::other("Session bus unavailable"))?,
        controller: RefCell::new(Controller::default()),
        cover: cover::Restore::default(),
        transfer: transfer::Guard::default(),
        plasma,
    });
    session.system.set_timeout(BUS_TIMEOUT)?;
    session.user.set_timeout(BUS_TIMEOUT)?;
    let _system = session.event.attach_bus(&session.system)?;
    let _user = session.event.attach_bus(&session.user)?;
    let _drm = DeviceMonitor::open(&session)?;
    let lid_changed = |session: Rc<Session>| move |message: &mut Message| session.lid_changed(message);
    let _lid = session.system.subscribe(c"type='signal',sender='org.freedesktop.login1',path='/org/freedesktop/login1',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
        lid_changed(Rc::clone(&session)))?;
    let _presence = session.system.subscribe(c"type='signal',sender='org.freedesktop.UPower',path='/org/freedesktop/UPower',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged'",
        lid_changed(Rc::clone(&session)))?;
    let state = Rc::clone(&session);
    let _sleep = session.system.subscribe(c"type='signal',sender='org.freedesktop.login1',path='/org/freedesktop/login1',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'", move |message| {
        if message.signature_is(c"b") {
            if let (Some(sleeping), Ok(mut controller)) = (message.basic(b'b').and_then(|value| value.as_bool()), state.controller.try_borrow_mut()) {
                controller.sleeping = sleeping;
                state.transfer.restart(&state, sleeping);
                if state.plasma { state.cover.prepare(sleeping); }
                if !sleeping { state.signal(RESUME_USEC); }
            }
        }
    })?;
    let state = Rc::clone(&session);
    let _skip = session.user.subscribe(c"type='signal',sender='org.freedesktop.Notifications',path='/org/freedesktop/Notifications',interface='org.freedesktop.Notifications',member='ActionInvoked'", move |message| {
        if message.signature_is(c"us") {
            if let (Some(id), Some(name), Ok(mut controller)) =
                (message.unsigned(), message.string(b's'), state.controller.try_borrow_mut())
            {
                controller.action(id, &name, &*state);
            }
        }
    })?;
    let state = Rc::clone(&session);
    let _notification_owner = session.user.subscribe(c"type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.Notifications'", move |_| {
        if let Ok(mut controller) = state.controller.try_borrow_mut() {
            controller.notification_owner_changed();
        }
        state.signal(SETTLE_USEC);
    })?;
    let changed = |session: Rc<Session>| move |_: &mut Message| session.signal(SETTLE_USEC);
    let _gnome = if gnome {
        Some(session.user.subscribe(c"type='signal',sender='org.gnome.Mutter.DisplayConfig',path='/org/gnome/Mutter/DisplayConfig',interface='org.gnome.Mutter.DisplayConfig',member='MonitorsChanged'",
            changed(Rc::clone(&session)))?)
    } else { None };
    let _plasma = if plasma {
        Some(session.user.subscribe(c"type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.KWin'",
            changed(Rc::clone(&session)))?)
    } else { None };
    let mut transfer_signals = Vec::new();
    if plasma {
        for rule in [
            c"type='signal',sender='org.freedesktop.ScreenSaver',interface='org.freedesktop.ScreenSaver',member='ActiveChanged'",
            c"type='signal',sender='org.kde.Solid.PowerManagement',interface='org.kde.Solid.PowerManagement',member='profileChanged'",
            c"type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.Solid.PowerManagement'",
        ] {
            let state = Rc::clone(&session);
            transfer_signals.push(session.user.subscribe(rule, move |_| {
                let sleeping = state.controller.try_borrow().map_or(true, |c| c.sleeping);
                state.transfer.restart(&state, sleeping);
            })?);
        }
        session.transfer.restart(&session, false);
    }
    session.schedule(RESUME_USEC)?;
    let result = session.event.run();
    session.transfer.stop();
    drop(session.timer.borrow_mut().take());
    result
}

pub(super) fn run() -> u8 {
    if unsafe { libc::geteuid() } == 0 || !is_uke() {
        return 0;
    }
    let Some(desktop) = std::env::var_os("XDG_CURRENT_DESKTOP") else { return 0; };
    let desktop = desktop.as_bytes();
    let plasma = desktop == b"KDE" || desktop.starts_with(b"KDE:");
    let gnome = desktop == b"GNOME" || desktop.starts_with(b"GNOME:") || desktop.ends_with(b":GNOME");
    if !plasma && !gnome {
        return 0;
    }
    match start(plasma, gnome) {
        Ok(()) => 0,
        Err(error) => { eprintln!("Uke display dock: {error}"); 1 }
    }
}
