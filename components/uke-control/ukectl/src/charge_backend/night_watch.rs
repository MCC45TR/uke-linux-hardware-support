// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr, CString};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::ptr::{self, NonNull};
use std::time::Duration;

use crate::bus::{Bus, Message};
use crate::charge_night::Settings;
use crate::login;
use crate::service_event::{self, Event, Handle, SignalMask, Source};

use super::night_alarm;
use super::night_desktop_alarm;
use super::night_hold;
use super::night_schedule::{self, FallbackWindow, FullSample, LocalTime, RechargeAllowance, ReleaseTiming, Session};
use super::platform::{self, Sysfs};
use super::session::IoResult;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Observation {
    Input,
    Screen,
    NightStart,
    TimeZone,
}

#[derive(Clone, Copy)]
struct Moment {
    unix: u64,
    boottime_ns: u64,
    local: LocalTime,
}

impl Moment {
    fn now() -> IoResult<Self> {
        let unix = night_alarm::unix_seconds()?;
        let timestamp = libc::time_t::try_from(unix).map_err(|_| "night_local_time_unavailable")?;
        let mut local = MaybeUninit::<libc::tm>::uninit();
        if unsafe { libc::localtime_r(&timestamp, local.as_mut_ptr()) }.is_null() {
            return Err("night_local_time_unavailable".into());
        }
        let local = unsafe { local.assume_init() };
        let day_seconds = i64::from(local.tm_hour * 3600 + local.tm_min * 60 + local.tm_sec);
        let local = LocalTime::new(day_seconds * 1000).ok_or("night_local_time_unavailable")?;
        Ok(Self { unix, boottime_ns: platform::now()?, local })
    }

    fn session_since(self, start: Self, full: Option<Self>) -> Option<Session> {
        let duration = self.boottime_ns.checked_sub(start.boottime_ns)? / 60_000_000_000;
        let duration_mins = u16::try_from(duration).ok()?;
        let ended_unix_ms = i64::try_from(self.unix).ok()?.checked_mul(1000)?;
        let full = full.filter(|sample| (start.boottime_ns..=self.boottime_ns).contains(&sample.boottime_ns))
            .and_then(|sample| u16::try_from((self.boottime_ns - sample.boottime_ns) / 60_000_000_000).ok()
                .map(|minutes_to_detach| FullSample { local: sample.local, minutes_to_detach }));
        let session = Session { ended_unix_ms, start_local: start.local, end_local: self.local, duration_mins, full };
        session.recordable().then_some(session)
    }

    fn deadline(self, delay_ms: i64) -> Option<u64> {
        // Convert the predicted local clock reading as a civil time so that a
        // daylight-saving change does not silently shift the planned release.
        let unix = libc::time_t::try_from(self.unix).ok()?;
        let mut tm = MaybeUninit::<libc::tm>::uninit();
        if unsafe { libc::localtime_r(&unix, tm.as_mut_ptr()) }.is_null() {
            return None;
        }
        let mut tm = unsafe { tm.assume_init() };
        tm.tm_sec += i32::try_from(delay_ms / 1000).ok()?;
        tm.tm_isdst = -1;
        let deadline = u64::try_from(unsafe { libc::mktime(&mut tm) }).ok()?;
        (deadline > self.unix).then_some(deadline)
    }
}

struct Observer {
    io: Sysfs,
    online: Option<bool>,
    started: Option<Moment>,
    full: Option<Moment>,
    capacity: Option<u8>,
    history: Vec<Session>,
    wake: Option<LocalTime>,
    follow_alarm: bool,
    prediction: bool,
}

impl Observer {
    fn open(io: Sysfs) -> IoResult<Self> {
        let Settings { wake, prediction } = Settings::read()?;
        let follow_alarm = wake.as_deref() == Some("alarm");
        let wake = wake.as_deref().filter(|_| !follow_alarm).map(|wake| LocalTime::parse(wake).ok_or("night_wake_time_invalid"))
            .transpose()?;
        let history = platform::night_history()?.as_deref().map(serde_json::from_slice)
            .transpose().map_err(|_| "night_history_invalid")?.unwrap_or_default();
        Ok(Self { io, online: None, started: None, full: None, capacity: None, history, wake, follow_alarm, prediction })
    }

    fn plan(&self, at: Moment, window: Option<&FallbackWindow>, now_ms: i64,
        allowance: RechargeAllowance) -> Option<(u64, ReleaseTiming)> {
        if self.prediction {
            let predicted = night_schedule::prediction_end(&self.history, now_ms)
                .zip(self.wake).and_then(|(end, alarm)| {
                    night_schedule::predicted_release_ms(at.local, end, alarm)
                });
            if let Some(deadline) = predicted.and_then(|delay| at.deadline(delay)) {
                return Some((deadline, ReleaseTiming::Prediction));
            }
        }

        let delay = match window {
            Some(window) => night_schedule::learned_release_ms(at.local, window, self.wake, allowance),
            None => self.wake.and_then(|wake| night_schedule::history_release_ms(at.local, wake, self.wake, allowance)),
        }?;
        Some((at.deadline(delay)?, ReleaseTiming::History(allowance)))
    }

    fn observe_capacity(&mut self, capacity: u8) -> IoResult<()> {
        if self.online == Some(true) && self.started.is_some()
            && self.capacity.replace(capacity) != Some(capacity) && capacity == 100
        {
            self.full = Some(Moment::now()?);
        }
        Ok(())
    }

    fn observe(&mut self, observation: Observation) -> IoResult<Option<u64>> {
        if observation == Observation::TimeZone {
            // A session spanning two different wall-time bases cannot teach a
            // consistent bedtime. Release an existing vote before replanning.
            self.started = None;
            self.full = None;
            self.capacity = None;
            if let Err(reason) = night_hold::stop_owned(&mut self.io) {
                eprintln!("Uke night timezone release: {reason}");
            }
        }
        let online = match self.io.attribute(c"power_supply/qcom-battmgr-usb/online")?.as_str() {
            "0\n" => false,
            "1\n" => true,
            _ => return Err("night_input_state_invalid".into()),
        };
        let changed = Some(online) != self.online;
        if !changed && observation == Observation::Input {
            night_hold::stop_if_wired_source_changed(&mut self.io)?;
            return Ok(None);
        }
        let at = Moment::now()?;
        let previous = self.online.replace(online);
        if online {
            // A running charger observed at service startup can be scheduled,
            // while learned history starts with a witnessed attachment.
            if changed {
                self.started = (previous == Some(false)).then_some(at);
                self.full = None;
                self.capacity = self.io.attribute(c"power_supply/qcom-battmgr-bat/capacity").ok()
                    .and_then(|value| value.trim().parse::<u8>().ok()).filter(|value| *value <= 100);
            }
            let now_ms = i64::try_from(at.unix).ok().and_then(|unix| unix.checked_mul(1000))
                .ok_or("night_local_time_unavailable")?;
            night_schedule::prune_history(&mut self.history, now_ms);
            let window = night_schedule::fallback_window(&self.history);
            // Resolve the alarm at each scheduling event, including the final
            // hold decision. No polling and no saved alarm from a prior login.
            let alarm = if self.follow_alarm && at.local.during_night() {
                night_desktop_alarm::next(at.unix)
            } else { None };
            if self.follow_alarm {
                self.wake = alarm.and_then(|t| gstreamer::glib::DateTime::from_unix_local(t as i64).ok())
                    .and_then(|dt| LocalTime::new(i64::from(dt.hour() * 60 + dt.minute()) * 60000));
            }
            if !self.follow_alarm && window.is_none() && self.wake.is_none() {
                return Ok(None);
            }

            let start_local = window.as_ref().map_or(LocalTime::DEFAULT_START, |window| window.start);
            let start = at.deadline(at.local.until_next_night_ms(start_local))
                .ok_or("night_local_time_unavailable")?;
            let mut next_check = start;
            if let Some((deadline, timing)) = self.plan(at, window.as_ref(), now_ms, RechargeAllowance::TwoHours) {
                match observation {
                    Observation::NightStart => {
                        let fast = if matches!(timing, ReleaseTiming::History(_)) {
                            self.plan(at, window.as_ref(), now_ms, RechargeAllowance::OneHour)
                        } else {
                            None
                        };
                        if let Err(reason) = night_hold::begin_automatic(&mut self.io, || {
                            let alarm = if self.follow_alarm { alarm } else { night_desktop_alarm::next(at.unix) };
                            let deadline = timing.limit_with_alarm(at.unix, deadline, alarm)?;
                            let fast_deadline = fast.and_then(|(later, mode)| {
                                mode.limit_with_alarm(at.unix, later, alarm)
                            }).filter(|later| *later > deadline);
                            Some(night_hold::ReleasePlan { deadline, fast_deadline })
                        }) {
                            eprintln!("Uke night hold: {reason}");
                        }
                    }
                    Observation::Input | Observation::Screen => {
                        if self.io.attribute(c"uke_charge_screen").is_ok_and(|value| night_hold::confirmed_screen_blank(&value)) {
                            next_check = night_recheck(at.unix, start, deadline, night_hold::release_pending());
                        }
                    }
                    Observation::TimeZone => {}
                }
            }
            return next_check.checked_mul(1_000_000).map(Some).ok_or_else(|| "night_local_time_unavailable".into());
        } else if changed && observation != Observation::TimeZone {
            let release = night_hold::stop_owned(&mut self.io);
            let full = self.full.take();
            let session = self.started.take().and_then(|start| at.session_since(start, full));
            self.capacity = None;
            if let Some(session) = session {
                self.history.push(session);
                night_schedule::prune_history(&mut self.history, session.ended_unix_ms);
                let data = serde_json::to_vec(&self.history).map_err(|_| "night_history_invalid")?;
                platform::set_night_history(&data)?;
            }
            release?;
        }
        Ok(None)
    }
}

fn night_recheck(now: u64, next_start: u64, release: u64, release_pending: bool) -> u64 {
    const RECHECK_SECONDS: u64 = 15 * 60;
    if release_pending { return next_start; }
    now.checked_add(RECHECK_SECONDS).filter(|recheck| *recheck < release)
        .map_or(next_start, |recheck| next_start.min(recheck))
}

struct Watch<'event> {
    event: &'event Event,
    observer: RefCell<Observer>,
    night_start: RefCell<Option<Source>>,
}

impl Watch<'_> {
    fn raw(&self) -> Handle { (self as *const Self).cast_mut().cast() }

    fn release_on_unlock(&self) -> IoResult<()> {
        let mut observer = self.observer.try_borrow_mut().map_err(|_| "night_observation_busy")?;
        night_hold::stop_owned(&mut observer.io)
    }

    fn update(&self, observation: Observation) -> IoResult<()> {
        if observation == Observation::TimeZone {
            self.night_start.borrow_mut().take();
        }
        let mut observer = self.observer.try_borrow_mut().map_err(|_| "night_observation_busy")?;
        let update = observer.observe(observation);
        if !observer.online.unwrap_or(false) {
            self.night_start.borrow_mut().take();
        }
        if let Some(next_night) = update? {
            let mut source = self.night_start.borrow_mut();
            if let Some(timer) = source.as_ref() {
                timer.reschedule(next_night).map_err(|_| "night_start_timer_failed")?;
            } else {
                *source = Some(unsafe { self.event.realtime_alarm(next_night, start_of_night, self.raw()) }
                    .map_err(|_| "night_start_timer_failed")?);
            }
        }
        Ok(())
    }
}

const SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";
const SESSION_CHANGES: &CStr = c"type='signal',sender='org.freedesktop.login1',path_namespace='/org/freedesktop/login1/session',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.freedesktop.login1.Session'";

fn locked_hint_change(message: &mut Message) -> Option<bool> {
    if !message.signature_is(c"sa{sv}as") || message.string(b's').as_deref() != Some(SESSION_INTERFACE)
        || !message.enter(b'a', c"{sv}").ok()?
    {
        return None;
    }
    let mut locked = None;
    while message.enter(b'e', c"sv").ok()? {
        if message.string(b's')? == "LockedHint" {
            if locked.is_some() { return None; }
            locked = Some(message.variant(b'b').ok()?.as_bool()?);
        } else {
            message.skip_variant().ok()?;
        }
        message.exit().ok()?;
    }
    message.exit().ok()?;
    locked
}

fn foreground_unlocked(message: &mut Message, active_path: impl FnOnce() -> Option<CString>) -> bool {
    locked_hint_change(message) == Some(false)
        && active_path().as_deref().is_some_and(|active| message.path() == Some(active))
}

fn read_screen_event(fd: c_int) -> bool {
    let mut value = [0u8; 128];
    // Reading after seeking to zero consumes the kernfs notification.
    unsafe {
        libc::lseek(fd, 0, libc::SEEK_SET) == 0
            && libc::read(fd, value.as_mut_ptr().cast(), value.len()) > 0
    }
}

unsafe extern "C" fn screen_changed(_: Handle, fd: c_int, _: u32, data: Handle) -> c_int {
    let watch = unsafe { &*data.cast::<Watch<'_>>() };
    if !read_screen_event(fd) {
        return -libc::EIO;
    }
    if let Err(reason) = watch.update(Observation::Screen) {
        eprintln!("Uke night display observation: {reason}");
    }
    0
}

unsafe extern "C" fn start_of_night(_: Handle, _: u64, data: Handle) -> c_int {
    let watch = unsafe { &*data.cast::<Watch<'_>>() };
    if let Err(reason) = watch.update(Observation::NightStart) {
        eprintln!("Uke night schedule: {reason}");
    }
    0
}

type DeviceHandler = unsafe extern "C" fn(Handle, Handle, Handle) -> c_int;

#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_device_monitor_new(out: *mut Handle) -> c_int;
    fn sd_device_monitor_unref(monitor: Handle) -> Handle;
    fn sd_device_monitor_filter_add_match_subsystem_devtype(
        monitor: Handle, subsystem: *const c_char, devtype: *const c_char) -> c_int;
    fn sd_device_monitor_attach_event(monitor: Handle, event: Handle) -> c_int;
    fn sd_device_monitor_start(monitor: Handle, callback: DeviceHandler, data: Handle) -> c_int;
    fn sd_device_get_sysname(device: Handle, sysname: *mut *const c_char) -> c_int;
    fn sd_device_get_property_value(device: Handle, key: *const c_char, value: *mut *const c_char) -> c_int;
}

struct Monitor(NonNull<std::ffi::c_void>);

impl Monitor {
    fn attach(watch: &Watch<'_>) -> io::Result<Self> {
        let mut monitor = ptr::null_mut();
        service_event::result(unsafe { sd_device_monitor_new(&mut monitor) })?;
        let monitor = Self(NonNull::new(monitor).ok_or_else(|| io::Error::other("Missing power supply monitor"))?);
        let raw = monitor.0.as_ptr();
        unsafe {
            service_event::result(sd_device_monitor_filter_add_match_subsystem_devtype(raw,
                c"power_supply".as_ptr(), ptr::null()))?;
            service_event::result(sd_device_monitor_attach_event(raw, watch.event.raw()))?;
            service_event::result(sd_device_monitor_start(raw, usb_event, watch.raw()))?;
        }
        Ok(monitor)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) { unsafe { sd_device_monitor_unref(self.0.as_ptr()); } }
}

unsafe extern "C" fn usb_event(_: Handle, device: Handle, data: Handle) -> c_int {
    let mut name = ptr::null();
    if unsafe { sd_device_get_sysname(device, &mut name) } < 0 || name.is_null() {
        return 0;
    }
    let watch = unsafe { &*data.cast::<Watch<'_>>() };
    match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"qcom-battmgr-usb" => {
            if let Err(reason) = watch.update(Observation::Input) {
                eprintln!("Uke night observation: {reason}");
            }
        }
        b"qcom-battmgr-bat" => {
            let mut value = ptr::null();
            if unsafe { sd_device_get_property_value(device, c"POWER_SUPPLY_CAPACITY".as_ptr(), &mut value) } >= 0
                && !value.is_null()
            {
                let capacity = unsafe { CStr::from_ptr(value) }.to_str().ok()
                    .and_then(|text| text.parse::<u8>().ok()).filter(|value| *value <= 100);
                if let (Ok(mut observer), Some(capacity)) = (watch.observer.try_borrow_mut(), capacity) {
                    if let Err(reason) = observer.observe_capacity(capacity) {
                        eprintln!("Uke night capacity observation: {reason}");
                    }
                }
            }
        }
        _ => {}
    }
    0
}

unsafe extern "C" {
    fn tzset();
}

unsafe extern "C" fn timezone_event(_: Handle, change: *const libc::inotify_event, data: Handle) -> c_int {
    let Some(header) = (unsafe { change.as_ref() }) else { return 0; };
    let lost_events = header.mask & libc::IN_Q_OVERFLOW != 0;
    let length = header.len as usize;
    let localtime_changed = (1..=4096).contains(&length) && {
        let name = unsafe { std::slice::from_raw_parts(change.add(1).cast::<u8>(), length) };
        CStr::from_bytes_until_nul(name).is_ok_and(|name| name == c"localtime")
    };
    if lost_events || localtime_changed {
        // The service uses the system timezone. The reentrant conversion
        // functions can retain libc's cached rules across file replacement.
        unsafe { tzset(); }
        let watch = unsafe { &*data.cast::<Watch<'_>>() };
        if let Err(reason) = watch.update(Observation::TimeZone) {
            eprintln!("Uke night timezone observation: {reason}");
        }
    }
    0
}

unsafe extern "C" fn terminate(_: Handle, _: *const libc::signalfd_siginfo, data: Handle) -> c_int {
    unsafe { &*data.cast::<Event>() }.exit();
    0
}

pub(super) fn run(io: Sysfs) -> IoResult<()> {
    let _signals = SignalMask::block_termination().map_err(|_| "night_signal_mask_failed")?;
    let event = Event::open().map_err(|_| "night_event_open_failed")?;
    let watch = Watch { event: &event, observer: RefCell::new(Observer::open(io)?),
        night_start: RefCell::new(None) };
    let _monitor = Monitor::attach(&watch).map_err(|_| "night_monitor_attach_failed")?;
    let screen = watch.observer.borrow().io.screen_event_file()?;
    let screen_fd = screen.as_raw_fd();
    if !read_screen_event(screen_fd) { return Err("night_screen_initial_read_failed".into()); }
    let _screen = unsafe { event.io(screen_fd, libc::EPOLLPRI as u32, screen_changed, watch.raw()) }
        .map_err(|_| "night_screen_monitor_attach_failed")?;
    // Watch the containing directory so timedated's atomic rename remains
    // visible after it replaces the original timezone file or symlink.
    let timezone_changes = libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_CLOSE_WRITE
        | libc::IN_CREATE | libc::IN_DELETE;
    let _timezone = unsafe { event.inotify(c"/etc", timezone_changes, timezone_event, watch.raw()) }
        .map_err(|_| "night_timezone_watch_failed")?;
    let user = (&event as *const Event).cast_mut().cast();
    let _terminate = unsafe { event.signal(libc::SIGTERM, terminate, user) }
        .map_err(|_| "night_signal_attach_failed")?;
    let _interrupt = unsafe { event.signal(libc::SIGINT, terminate, user) }
        .map_err(|_| "night_signal_attach_failed")?;
    let system_bus = Bus::open(false);
    let unlock_watch = system_bus.as_ref().and_then(|bus| {
        bus.set_timeout(Duration::from_secs(1)).ok()?;
        let attachment = event.attach_bus(bus).ok()?;
        let data = watch.raw();
        // logind's Unlock signal is a request. The desktop reports the actual
        // lock transition through LockedHint, which logind emits when it changes.
        let subscription = bus.subscribe(SESSION_CHANGES, move |message| {
            if foreground_unlocked(message, login::active_graphical_seat_path) {
                // The subscription is dropped before the stack-owned Watch.
                let watch = unsafe { &*data.cast::<Watch<'_>>() };
                if let Err(reason) = watch.release_on_unlock() {
                    eprintln!("Uke night unlock release: {reason}");
                }
            }
        }).ok()?;
        Some((subscription, attachment))
    });
    if unlock_watch.is_none() {
        eprintln!("Uke night unlock monitor unavailable");
    }
    event.announce_ready();
    if let Err(reason) = watch.update(Observation::Input) {
        eprintln!("Uke night observation: {reason}");
    }
    let event_result = event.run().map_err(|_| "night_event_loop_failed");
    let cleanup = night_hold::stop_owned(&mut watch.observer.borrow_mut().io);
    event_result?;
    cleanup
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::{fd::IntoRawFd, unix::net::UnixStream};

    #[link(name = "systemd")]
    unsafe extern "C" {
        fn sd_bus_new(bus: *mut Handle) -> c_int;
        fn sd_bus_set_fd(bus: Handle, input: c_int, output: c_int) -> c_int;
        fn sd_bus_start(bus: Handle) -> c_int;
        fn sd_bus_unref(bus: Handle) -> Handle;
        fn sd_bus_message_new_signal(bus: Handle, message: *mut Handle, path: *const c_char,
            interface: *const c_char, member: *const c_char) -> c_int;
        fn sd_bus_message_seal(message: Handle, serial: u64, timeout: u64) -> c_int;
    }

    const PRIMARY_SESSION: &CStr = c"/org/freedesktop/login1/session/_31";

    fn state_change(path: &CStr, properties: &[(&CStr, Option<bool>)], invalidated: &[&CStr]) -> Message {
        let (connection, _peer) = UnixStream::pair().unwrap();
        let fd = connection.into_raw_fd();
        let mut bus = ptr::null_mut();
        let mut message = ptr::null_mut();
        unsafe {
            assert!(sd_bus_new(&mut bus) >= 0);
            assert!(sd_bus_set_fd(bus, fd, fd) >= 0);
            assert!(sd_bus_start(bus) >= 0);
            assert!(sd_bus_message_new_signal(bus, &mut message, path.as_ptr(),
                c"org.freedesktop.DBus.Properties".as_ptr(), c"PropertiesChanged".as_ptr()) >= 0);
            sd_bus_unref(bus);
        }
        let mut message = unsafe { Message::owned(message) }.unwrap();
        message.append_string(c"org.freedesktop.login1.Session").unwrap();
        message.open(b'a', c"{sv}").unwrap();
        for &(key, value) in properties {
            message.open(b'e', c"sv").unwrap();
            message.append_string(key).unwrap();
            if let Some(value) = value {
                message.open(b'v', c"b").unwrap();
                message.append_bool(value).unwrap();
            } else {
                message.open(b'v', c"s").unwrap();
                message.append_string(c"false").unwrap();
            }
            message.close().unwrap();
            message.close().unwrap();
        }
        message.close().unwrap();
        message.open(b'a', c"s").unwrap();
        for name in invalidated { message.append_string(name).unwrap(); }
        message.close().unwrap();
        assert!(unsafe { sd_bus_message_seal(message.raw(), 1, 0) } >= 0);
        message
    }

    #[test]
    fn only_an_explicit_unlock_for_the_current_graphical_session_releases() {
        let active = || Some(PRIMARY_SESSION.to_owned());
        let unlock = [(c"IdleHint", Some(true)), (c"LockedHint", Some(false))];
        assert!(foreground_unlocked(&mut state_change(PRIMARY_SESSION, &unlock, &[]), active));
        assert!(!foreground_unlocked(&mut state_change(PRIMARY_SESSION, &unlock, &[]), || None));
        let background = c"/org/freedesktop/login1/session/c2";
        assert!(!foreground_unlocked(&mut state_change(background, &unlock, &[]), active));
        let alias = c"/org/freedesktop/login1/session/auto";
        assert!(!foreground_unlocked(&mut state_change(alias, &unlock, &[]), active));

        let not_checked = || panic!("only a complete unlock should resolve the active session");
        let lock = [(c"LockedHint", Some(true))];
        assert!(!foreground_unlocked(&mut state_change(PRIMARY_SESSION, &lock, &[]), not_checked));
        assert!(!foreground_unlocked(&mut state_change(PRIMARY_SESSION, &[], &[c"LockedHint"]), not_checked));
        let wrong_type = [(c"LockedHint", None)];
        assert!(!foreground_unlocked(&mut state_change(PRIMARY_SESSION, &wrong_type, &[]), not_checked));
        let ambiguous = [(c"LockedHint", Some(false)), (c"LockedHint", Some(true))];
        assert!(!foreground_unlocked(&mut state_change(PRIMARY_SESSION, &ambiguous, &[]), not_checked));
    }

    #[test]
    fn a_blank_panel_or_an_attachment_in_the_window_defers_the_recheck() {
        assert_eq!(night_recheck(100, 2000, 1800, false), 1000);
        assert_eq!(night_recheck(100, 2000, 1000, false), 2000);
        assert_eq!(night_recheck(100, 900, 1800, false), 900);
        assert_eq!(night_recheck(u64::MAX, 2000, 1800, false), 2000);
        assert_eq!(night_recheck(100, 2000, 1800, true), 2000);
    }

    #[test]
    fn session_duration_is_based_on_elapsed_time_and_requires_a_real_window() {
        let start = Moment { unix: 1_000_000, boottime_ns: 1, local: LocalTime::parse("23:00").unwrap() };
        let end = Moment { unix: 1_010_000, boottime_ns: 180 * 60_000_000_000 + 1,
            local: LocalTime::parse("02:00").unwrap() };
        assert_eq!(end.session_since(start, None).unwrap().duration_mins, 180);
        assert!(start.session_since(end, None).is_none());
        assert!(Moment { boottime_ns: end.boottime_ns - 1, ..end }.session_since(start, None).is_none());
    }
}
