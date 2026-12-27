// SPDX-License-Identifier: GPL-2.0-or-later
//! Uke splash. All callbacks run on Plymouth's event loop. Drawing can be
//! synchronous, so the renderer holds its own copy of the frame (no alias
//! back into the mutably borrowed plugin during label or display updates).
mod challenge;
mod eta;
mod layout;
mod pad;
#[allow(dead_code)]
mod settings;
mod state;
use layout::*;
use state::{Mode, State};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    panic::{catch_unwind, AssertUnwindSafe},
    ptr::{null, null_mut},
};
type Ptr = *mut c_void;
type Tick = extern "C" fn(Ptr, Ptr);
type Exit = extern "C" fn(Ptr, i32, Ptr);
#[repr(C)]
struct Frame {
    offset: i32,
    length: i32,
    color: u32,
    opacity: f32,
    dots: bool,
    contrast: bool,
    prompt: bool,
}
unsafe extern "C" {
    fn uke_api() -> Ptr;
    fn uke_art(key: Ptr, brand: i32, aspect: *mut f64) -> Ptr;
    fn uke_free_art(a: Ptr);
    fn uke_outputs(
        d: Ptr,
        w: *mut i32,
        h: *mut i32,
        scale: *mut i32,
        rot: *mut bool,
        out: *mut Output,
        cap: i32,
    ) -> i32;
    fn uke_view(d: Ptr) -> Ptr;
    fn uke_hide(v: Ptr);
    fn uke_free_view(v: Ptr);
    fn uke_configure(v: Ptr, art: Ptr, layout: *const Layout, w: i32, h: i32, logo: bool);
    fn uke_frame(v: Ptr, f: *const Frame, text: *const c_char, secret: bool, full: bool);
    fn ply_event_loop_watch_for_timeout(l: Ptr, t: f64, cb: Tick, data: Ptr);
    fn ply_event_loop_stop_watching_for_timeout(l: Ptr, cb: Tick, data: Ptr);
    fn ply_event_loop_watch_for_exit(l: Ptr, cb: Exit, data: Ptr);
    fn ply_event_loop_stop_watching_for_exit(l: Ptr, cb: Exit, data: Ptr);
    fn ply_trigger_pull(t: Ptr, value: Ptr);
}
struct View {
    d: Ptr,
    handle: Ptr,
    panel: bool,
    size: (i32, i32),
    width: i32,
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe { uke_free_view(self.handle) }
    }
}
struct Plugin {
    art: Ptr,
    aspect: f64,
    brand: i32,
    pad: Option<pad::Pad>,
    views: Vec<View>,
    state: State,
    loop_ptr: Ptr,
    timer: bool,
    fast_timer: bool,
    showing_eta: bool,
    idle: bool,
}
fn brand(model: &str, compatible: &str) -> i32 {
    match (model, compatible) {
        ("POCO Pad X1", "xiaomi,uke") => 1,
        ("Xiaomi Pad 7", "xiaomi,uke") => 2,
        _ => 0,
    }
}
fn dt(field: &str) -> String {
    std::fs::File::open(format!("/proc/device-tree/{field}"))
        .and_then(|f| settings::bounded(f, 256))
        .unwrap_or_default()
        .split('\0')
        .next()
        .unwrap_or("")
        .into()
}
// The objects and strings handed to these trampolines are owned by Plymouth.
// No references to borrowed callback arguments survive the callback.
fn string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }
        .to_string_lossy()
        .chars()
        .take(4096)
        .collect()
}
impl Plugin {
    fn close_pad(&mut self) {
        if let Some(pad) = self.pad.take() {
            self.state.password(&pad.request.prompt, 0);
        }
    }
    fn password(&mut self, prompt: &str, n: i32) {
        if n == 0
            && self
                .pad
                .as_ref()
                .is_some_and(|p| p.request.prompt == prompt && p.request.live())
        {
            return;
        }
        self.close_pad();
        self.state.password(prompt, n.max(0) as usize);
        if n != 0
            || self.state.mode != Mode::Boot
            || self.loop_ptr.is_null()
            || self.idle
            || self.views.len() != 1
            || !self.views[0].panel
            || dt("compatible") != "xiaomi,uke"
            || std::path::Path::new("/run/systemd/seats/seat0").exists()
        {
            return;
        }
        let v = &self.views[0];
        let (w, h) = v.size;
        self.pad = pad::Pad::open(
            prompt,
            w,
            h,
            v.handle,
            self.loop_ptr,
            (self as *mut Plugin).cast(),
        );
    }
    fn configure(&mut self) {
        self.close_pad();
        if self.loop_ptr.is_null() {
            return;
        }
        for v in &mut self.views {
            let (mut w, mut h, mut scale, mut rot) = (0, 0, 0, false);
            let mut out = [Output::default(); 128];
            let n = unsafe {
                uke_outputs(
                    v.d,
                    &mut w,
                    &mut h,
                    &mut scale,
                    &mut rot,
                    out.as_mut_ptr(),
                    128,
                )
            };
            if !(1..=65535).contains(&w) || !(1..=65535).contains(&h) {
                unsafe { uke_hide(v.handle) };
                v.width = 0;
                v.panel = false;
                continue;
            }
            let d = density(w, h, scale, rot, &out[..n as usize]);
            v.panel = d.is_some_and(|x| x.2);
            let p = splash_layout(
                w,
                h,
                scale,
                d,
                self.brand,
                self.aspect,
                self.state.cfg.on("large"),
            );
            v.size = (w, h);
            v.width = p.bar.w;
            unsafe {
                uke_configure(
                    v.handle,
                    self.art,
                    &p,
                    w,
                    h,
                    self.state.cfg.get("logo") == "auto",
                )
            }
        }
        self.render(true, true);
    }
    fn cancel(&mut self) {
        if self.timer {
            self.timer = false;
            unsafe {
                ply_event_loop_stop_watching_for_timeout(
                    self.loop_ptr,
                    tick,
                    (self as *mut Self).cast(),
                )
            }
        }
    }
    fn render(&mut self, labels: bool, full: bool) {
        if self.loop_ptr.is_null() {
            return;
        }
        let s = &self.state;
        let panel = self.views.iter().any(|v| v.panel);
        for v in &self.views {
            if v.width == 0 {
                continue;
            }
            let (offset, length) = s.span(v.width);
            let frame = Frame {
                offset,
                length,
                color: s.color(),
                opacity: s.opacity(),
                dots: s.cfg.get("bar") == "dots",
                contrast: s.cfg.on("contrast"),
                prompt: s.prompt.is_some(),
            };
            // Without identifiable internal geometry expose details on a single
            // fallback display only, never on every external head.
            let private = v.panel
                || (!panel
                    && self
                        .views
                        .iter()
                        .find(|d| d.width > 0)
                        .is_some_and(|d| d.d == v.d));
            let text = if labels {
                CString::new(s.text(private)).ok()
            } else {
                None
            };
            unsafe {
                uke_frame(
                    v.handle,
                    &frame,
                    text.as_ref().map_or(null(), |t| t.as_ptr()),
                    s.secret && private,
                    full,
                )
            }
        }
        if labels {
            self.showing_eta = s.remaining().is_some();
        }
        let fading = s.fade() && s.step < 8 && matches!(s.mode, Mode::Boot | Mode::Shutdown);
        let animating = fading || s.animate();
        let slow = self.showing_eta || self.pad.is_some();
        let delay = if animating { 1. / 32. } else { 1. };
        if self.idle || self.views.is_empty() || !(animating || slow) {
            self.cancel();
            return;
        }
        // A previous ETA timer must not hold the next animation for a second.
        if self.timer && self.fast_timer != animating {
            self.cancel();
        }
        if !self.timer {
            self.fast_timer = animating;
            self.timer = true;
            unsafe {
                ply_event_loop_watch_for_timeout(
                    self.loop_ptr,
                    delay,
                    tick,
                    (self as *mut Self).cast(),
                )
            }
        }
    }
    fn stop(&mut self) {
        self.close_pad();
        self.cancel();
        if !self.loop_ptr.is_null() {
            unsafe {
                ply_event_loop_stop_watching_for_exit(
                    self.loop_ptr,
                    exited,
                    (self as *mut Self).cast(),
                )
            };
            self.loop_ptr = null_mut()
        }
        for v in &self.views {
            unsafe { uke_hide(v.handle) }
        }
        self.state.prompt = None;
        self.state.secret = false;
    }
}
impl Drop for Plugin {
    fn drop(&mut self) {
        self.stop();
        self.views.clear();
        unsafe { uke_free_art(self.art) }
    }
}
fn guarded<F: FnOnce(&mut Plugin)>(p: *mut Plugin, f: F) {
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| f(unsafe { &mut *p })));
    }
}
extern "C" fn tick(p: Ptr, l: Ptr) {
    guarded(p.cast(), |s| {
        if s.loop_ptr != l || !s.timer {
            return;
        }
        s.timer = false;
        if !s.idle {
            if let Some(pad) = &s.pad {
                let stale = !pad.request.live();
                if stale {
                    s.close_pad();
                }
                s.render(stale, stale);
                return;
            }
            s.state.advance();
            s.render(s.showing_eta && !s.fast_timer, false)
        }
    })
}
extern "C" fn exited(p: Ptr, _: i32, _: Ptr) {
    guarded(p.cast(), |s| {
        s.close_pad();
        s.loop_ptr = null_mut();
        s.timer = false;
        s.idle = true
    })
}
#[unsafe(no_mangle)]
extern "C" fn ply_boot_splash_plugin_get_interface() -> Ptr {
    unsafe { uke_api() }
}
#[unsafe(no_mangle)]
extern "C" fn uke_create(key: Ptr) -> *mut Plugin {
    catch_unwind(|| {
        let mut aspect = 1.;
        let brand = brand(&dt("model"), &dt("compatible"));
        let art = unsafe { uke_art(key, brand, &mut aspect) };
        if art.is_null() {
            return null_mut();
        }
        Box::into_raw(Box::new(Plugin {
            art,
            aspect,
            brand,
            pad: None,
            views: Vec::new(),
            state: State::default(),
            loop_ptr: null_mut(),
            timer: false,
            fast_timer: false,
            showing_eta: false,
            idle: false,
        }))
    })
    .unwrap_or(null_mut())
}
#[unsafe(no_mangle)]
extern "C" fn uke_destroy(p: *mut Plugin) {
    if !p.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(p) })));
    }
}
#[unsafe(no_mangle)]
extern "C" fn uke_add(p: *mut Plugin, d: Ptr) {
    guarded(p, |s| {
        if d.is_null() || s.views.iter().any(|v| v.d == d) {
            return;
        }
        let handle = unsafe { uke_view(d) };
        if !handle.is_null() {
            s.views.push(View {
                d,
                handle,
                panel: false,
                size: (0, 0),
                width: 0,
            });
            s.configure()
        }
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_remove(p: *mut Plugin, d: Ptr) {
    guarded(p, |s| {
        s.close_pad();
        s.views.retain(|v| v.d != d);
        s.configure()
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_show(p: *mut Plugin, l: Ptr, _: Ptr, m: i32) -> bool {
    let mut ok = false;
    guarded(p, |s| {
        s.stop();
        if l.is_null() {
            return;
        }
        s.state.start(Mode::from_id(m));
        s.loop_ptr = l;
        s.idle = false;
        unsafe { ply_event_loop_watch_for_exit(l, exited, (s as *mut Plugin).cast()) }
        s.configure();
        ok = s.views.iter().any(|v| v.width > 0);
    });
    ok
}
#[unsafe(no_mangle)]
extern "C" fn uke_stop(p: *mut Plugin, _: Ptr) {
    guarded(p, Plugin::stop)
}
#[unsafe(no_mangle)]
extern "C" fn uke_root(p: *mut Plugin) {
    guarded(p, |s| {
        s.state.refresh();
        s.state.resume_event();
        s.configure()
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_progress(p: *mut Plugin, _: f64, v: f64) {
    guarded(p, |s| {
        s.state.boot(v);
        s.render(s.state.secret, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_update(p: *mut Plugin, v: i32) {
    guarded(p, |s| {
        s.state.update(v);
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_status(p: *mut Plugin, t: *const c_char) {
    guarded(p, |s| {
        s.state.status(&string(t), false);
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_message(p: *mut Plugin, t: *const c_char) {
    guarded(p, |s| {
        s.state.status(&string(t), true);
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_dismiss(p: *mut Plugin, t: *const c_char) {
    guarded(p, |s| {
        if t.is_null() || s.state.message == string(t) {
            s.state.message.clear();
            s.render(true, false)
        }
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_normal(p: *mut Plugin) {
    guarded(p, |s| {
        s.close_pad();
        s.state.prompt = None;
        s.state.secret = false;
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_password(p: *mut Plugin, t: *const c_char, n: i32) {
    guarded(p, |s| {
        s.password(&string(t), n);
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_question(p: *mut Plugin, t: *const c_char, e: *const c_char) {
    guarded(p, |s| {
        s.close_pad();
        s.state.secret = false;
        s.state.prompt = Some(format!("{}  {}", string(t), string(e)));
        s.render(true, false)
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_idle(p: *mut Plugin, trigger: Ptr) {
    guarded(p, |s| {
        s.close_pad();
        s.idle = true;
        s.cancel()
    });
    // Pulling a trigger can synchronously destroy the plugin.
    if !trigger.is_null() {
        unsafe { ply_trigger_pull(trigger, null_mut()) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn uke_tap(p: *mut Plugin, fd: i32) {
    guarded(p, |s| {
        let Some(pad) = s.pad.as_mut().filter(|p| p.fd == fd) else {
            return;
        };
        let Some(keep) = pad.input() else { return };
        if keep {
            s.state.password(&pad.request.prompt, pad.count());
        } else {
            s.close_pad();
        }
        s.render(true, true);
    })
}
#[unsafe(no_mangle)]
extern "C" fn uke_lost(p: *mut Plugin, fd: i32) {
    guarded(p, |s| {
        if let Some(pad) = s.pad.as_mut().filter(|p| p.fd == fd) {
            pad.disconnected();
            s.close_pad();
            s.render(true, true);
        }
    })
}
#[cfg(test)]
mod tests;
