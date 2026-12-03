// SPDX-License-Identifier: MIT

use crate::{monotonic_ns, signals::{self, RestoreSignals}, state};
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::ptr::NonNull;
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, QueueHandle, WEnum};
use wayland_client::backend::WaylandError;
use wayland_client::protocol::{wl_buffer, wl_callback, wl_compositor, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_protocols::wp::presentation_time::client::{wp_presentation, wp_presentation_feedback};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const SECOND: u64 = 1_000_000_000;
const FRAMES: [u64; 12] = [30, 36, 40, 45, 48, 50, 60, 72, 90, 100, 120, 144];
const NO_FRAME: &str = "No frame was presented; unlock the session and expose the test window";

#[derive(Clone, Copy)]
struct Schedule { stage: usize, interval: u64, idle: bool, done: bool }

fn deadline(previous: u64, current: u64, interval: u64) -> u64 {
    let next = previous + interval;
    if next > current { next } else { current + interval }
}

fn schedule(elapsed: u64, frame: u32, maximum: u64) -> Schedule {
    let (stage, interval, idle) = match elapsed / SECOND {
        0..=23 => {
            let stage = (elapsed / (2 * SECOND)) as usize;
            (stage, SECOND / maximum.min(FRAMES[stage]), false)
        }
        24..=31 => {
            let minimum = SECOND / maximum;
            let span = SECOND / 30 - minimum + 1;
            (12, minimum + u64::from(frame) * 7_919_001 % span, false)
        }
        32..=39 => (13, 50_000_000, true),
        _ => (14, SECOND / maximum, false),
    };
    Schedule { stage, interval, idle, done: elapsed >= 43 * SECOND }
}

fn clock() -> Result<u64, String> { monotonic_ns(libc::CLOCK_MONOTONIC) }

#[derive(Default)]
struct Window {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    shell: Option<xdg_wm_base::XdgWmBase>,
    presentation: Option<wp_presentation::WpPresentation>,
    globals_ready: bool,
    configured: bool,
    allocated: bool,
    failed: bool,
    closed: bool,
    csv: bool,
    clock: u32,
    presented: u32,
    discarded: u32,
    pending: u32,
    width: i32,
    height: i32,
    busy: [bool; 3],
}

#[derive(Clone, Copy)]
struct Frame { number: u32, stage: usize, submitted: u64, interval: u64 }

impl Dispatch<wl_registry::WlRegistry, ()> for Window {
    fn event(state: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, queue: &QueueHandle<Self>) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        match interface.as_str() {
            "wl_compositor" if state.compositor.is_none() => state.compositor = Some(registry.bind(name, version.min(4), queue, ())),
            "wl_shm" if state.shm.is_none() => state.shm = Some(registry.bind(name, 1, queue, ())),
            "xdg_wm_base" if state.shell.is_none() => state.shell = Some(registry.bind(name, 1, queue, ())),
            "wp_presentation" if state.presentation.is_none() => state.presentation = Some(registry.bind(name, 1, queue, ())),
            _ => {},
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Window {
    fn event(state: &mut Self, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        state.globals_ready = true;
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Window {
    fn event(_: &mut Self, shell: &xdg_wm_base::XdgWmBase, event: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = event { shell.pong(serial); }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Window {
    fn event(state: &mut Self, shell: &xdg_surface::XdgSurface, event: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = event { shell.ack_configure(serial); state.configured = true; }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Window {
    fn event(state: &mut Self, _: &xdg_toplevel::XdgToplevel, event: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                if !(2..=4096).contains(&width) || height > 4096 || (state.allocated && (width, height) != (state.width, state.height)) {
                    state.failed = true;
                } else { (state.width, state.height) = (width, height); }
            }
            xdg_toplevel::Event::Close => state.closed = true,
            _ => (),
        }
    }
}

impl Dispatch<wp_presentation::WpPresentation, ()> for Window {
    fn event(state: &mut Self, _: &wp_presentation::WpPresentation, event: wp_presentation::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wp_presentation::Event::ClockId { clk_id } = event { state.clock = clk_id; }
    }
}

impl Dispatch<wp_presentation_feedback::WpPresentationFeedback, Frame> for Window {
    fn event(state: &mut Self, _: &wp_presentation_feedback::WpPresentationFeedback, event: wp_presentation_feedback::Event,
        frame: &Frame, _: &Connection, _: &QueueHandle<Self>) {
        let Frame { number, stage, submitted, interval } = *frame;
        match event {
            wp_presentation_feedback::Event::Presented { tv_sec_hi, tv_sec_lo, tv_nsec, refresh, seq_hi, seq_lo, flags } => {
                state.pending = state.pending.saturating_sub(1);
                state.presented += 1;
                let seconds = u64::from(tv_sec_hi) << 32 | u64::from(tv_sec_lo);
                let stamp = seconds.saturating_mul(SECOND).saturating_add(u64::from(tv_nsec));
                let seq = u64::from(seq_hi) << 32 | u64::from(seq_lo);
                let flags = match flags { WEnum::Value(value) => value.bits(), WEnum::Unknown(value) => value };
                if state.csv { println!("present,{number},{stage},{interval},{submitted},{stamp},{seq},{refresh},{flags}"); }
                else { println!("Frame {number}, stage {stage}: requested interval {interval} ns; submitted {submitted} ns; presented {stamp} ns; sequence {seq}; refresh {refresh} ns; flags {flags}"); }
            }
            wp_presentation_feedback::Event::Discarded => {
                state.pending = state.pending.saturating_sub(1);
                state.discarded += 1;
                if state.csv { println!("discard,{number},{stage}"); } else { println!("Frame {number}, stage {stage}: discarded"); }
            }
            _ => (),
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, usize> for Window {
    fn event(state: &mut Self, _: &wl_buffer::WlBuffer, event: wl_buffer::Event, index: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = event { state.busy[*index] = false; }
    }
}

delegate_noop!(Window: ignore wl_compositor::WlCompositor);
delegate_noop!(Window: ignore wl_shm::WlShm);
delegate_noop!(Window: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Window: ignore wl_surface::WlSurface);

struct Pixels { pointer: NonNull<u32>, length: usize }
impl Drop for Pixels {
    fn drop(&mut self) { unsafe { libc::munmap(self.pointer.as_ptr().cast(), self.length * 4); } }
}

struct Buffer { pixels: Pixels, proxy: wl_buffer::WlBuffer }

impl Buffer {
    fn allocate(shm: &wl_shm::WlShm, window: &Window, index: usize, queue: &QueueHandle<Window>) -> Result<Self, String> {
        let (width, height) = (window.width, window.height);
        let bytes = width * height * 4; // Configure is bounded to 4096 × 4096.
        let fd = unsafe { libc::memfd_create(c"uke-vrr-lab".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 { return Err("Cannot allocate bounded Wayland surface buffer".into()); }
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(bytes as u64).map_err(|_| "Cannot allocate bounded Wayland surface buffer")?;
        let memory = unsafe { libc::mmap(std::ptr::null_mut(), bytes as usize, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0) };
        if memory == libc::MAP_FAILED { return Err("Cannot map bounded Wayland surface buffer".into()); }
        let pointer = NonNull::new(memory.cast::<u32>()).ok_or("Empty Wayland mapping")?;
        let pixels = Pixels { pointer, length: bytes as usize / 4 };
        unsafe { std::slice::from_raw_parts_mut(pointer.as_ptr(), pixels.length) }.fill(0xff60_6060);
        let pool = shm.create_pool(file.as_fd(), bytes, queue, ());
        let proxy = pool.create_buffer(0, width, height, width * 4, wl_shm::Format::Xrgb8888, queue, index);
        pool.destroy();
        Ok(Self { pixels, proxy })
    }

    fn render(&mut self, width: usize, height: usize, frame: u32) {
        // The wl_buffer.release event grants exclusive writes to this mapping.
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.pixels.pointer.as_ptr(), self.pixels.length) };
        let row = (0..width).map(|x| if frame & (1 << (x % (width / 2) * 16 / (width / 2))) != 0 { 0xffff_ffff } else { 0xff10_1010 })
            .collect::<Vec<_>>();
        for y in 64..height.min(128) { pixels[y * width..(y + 1) * width].copy_from_slice(&row); }
    }
}

fn dispatch(connection: &Connection, queue: &mut EventQueue<Window>, state: &mut Window, until: u64) -> Result<(), String> {
    let closed = "Wayland connection or event dispatch failed";
    queue.dispatch_pending(state).map_err(|_| closed)?;
    let Some(read) = connection.prepare_read() else { return Ok(()) };
    let write = match connection.flush() {
        Ok(()) => false,
        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => true,
        Err(_) => return Err(closed.into()),
    };
    let wait = until.saturating_sub(clock()?).min(50_000_000);
    let mut poll = libc::pollfd { fd: read.connection_fd().as_raw_fd(), events: libc::POLLIN | if write { libc::POLLOUT } else { 0 }, revents: 0 };
    let timeout = libc::timespec { tv_sec: 0, tv_nsec: wait as libc::c_long };
    let ready = unsafe { libc::ppoll(&mut poll, 1, &timeout, std::ptr::null()) };
    if ready < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted
        || poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 { return Err(closed.into()); }
    if ready > 0 && poll.revents & libc::POLLIN != 0 { read.read().map_err(|_| closed)?; }
    else { drop(read); }
    queue.dispatch_pending(state).map_err(|_| closed)?;
    Ok(())
}

fn measure(maximum: u64, csv: bool) -> Result<(), String> {
    let _signals = RestoreSignals::install("Cannot handle Wayland cadence termination")?;
    let until = clock()? + 5 * SECOND;
    let connection = Connection::connect_to_env().map_err(|_| "Wayland display unavailable")?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    let _registry = connection.display().get_registry(&handle, ());
    let _sync = connection.display().sync(&handle, ());
    let mut window = Window { width: 1208, height: 807, csv, ..Window::default() };
    while !window.globals_ready && !signals::stopped() && clock()? < until { dispatch(&connection, &mut queue, &mut window, until)?; }
    if !window.globals_ready { return Err("Wayland registry cancelled or timed out".into()); }
    let compositor = window.compositor.clone().ok_or("Wayland compositor interface unavailable")?;
    let shell = window.shell.clone().ok_or("Wayland xdg-shell interface unavailable")?;
    let presentation = window.presentation.clone().ok_or("Wayland presentation-time interface unavailable")?;
    let shm = window.shm.clone().ok_or("Wayland shared-memory interface unavailable")?;
    let surface = compositor.create_surface(&handle, ());
    let xdg = shell.get_xdg_surface(&surface, &handle, ());
    let top = xdg.get_toplevel(&handle, ());
    top.set_title("Uke VRR laboratory — bounded 43-second cadence".into());
    top.set_app_id("org.senemos.Uke.VrrLab".into());
    top.set_fullscreen(None);
    surface.commit();
    while !window.configured && !window.failed && !window.closed && !signals::stopped() && clock()? < until {
        dispatch(&connection, &mut queue, &mut window, until)?;
    }
    if !window.configured || window.failed || window.closed || signals::stopped() { return Err("Fullscreen configure timeout or unsupported size".into()); }
    let mut buffers = (0..3).map(|index| Buffer::allocate(&shm, &window, index, &handle)).collect::<Result<Vec<_>, _>>()?;
    window.allocated = true;
    let start = clock()?;
    let mut next = start;
    let mut stage = None;
    let mut frame = 0;
    let (clock_id, width, height) = (window.clock, window.width, window.height);
    if csv {
        println!("# clock_id={clock_id} maximum_requested_fps={maximum} width={width} height={height}");
        println!("# present,frame,stage,requested_interval_ns,submit_monotonic_ns,presentation_ns,sequence,refresh_ns,flags");
    } else { println!("Presentation clock {clock_id}; maximum requested rate {maximum} fps; test surface {width} × {height} pixels"); }
    while !window.closed && !window.failed && !signals::stopped() {
        let now = clock()?;
        if now - start > 5 * SECOND && window.presented == 0 { return Err(NO_FRAME.into()); }
        let current = schedule(now - start, frame, maximum);
        if current.done { break; }
        if stage.replace(current.stage) != Some(current.stage) {
            if csv { println!("stage,{},{}", current.stage, now); } else { println!("Stage {} started at {now} monotonic ns", current.stage); }
        }
        if now >= next {
            if !current.idle {
                if let Some(index) = window.busy.iter().position(|&busy| !busy).filter(|_| window.pending < 128) {
                    let buffer = &mut buffers[index];
                    buffer.render(width as usize, height as usize, frame);
                    let submitted = clock()?;
                    presentation.feedback(&surface, &handle, Frame { number: frame, stage: current.stage, submitted, interval: current.interval });
                    window.pending += 1;
                    window.busy[index] = true;
                    surface.attach(Some(&buffer.proxy), 0, 0);
                    surface.damage(0, 0, width, height);
                    surface.commit();
                    frame += 1;
                } else if csv {
                    println!("busy,{frame},{}", current.stage);
                } else { println!("Frame {frame}, stage {}: buffers busy", current.stage); }
            }
            next = deadline(next, clock()?, current.interval);
        }
        dispatch(&connection, &mut queue, &mut window, next)?;
    }
    if window.failed { return Err("Output size changed".into()); }
    if window.presented == 0 { return Err(NO_FRAME.into()); }
    let (now, shown, discarded) = (clock()?, window.presented, window.discarded);
    if csv { println!("done,{frame},{now},presented={shown},discarded={discarded}"); }
    else { println!("Finished after {frame} frames at {now} monotonic ns: {shown} presented, {discarded} discarded"); }
    for buffer in buffers { buffer.proxy.destroy(); }
    top.destroy();
    xdg.destroy();
    surface.destroy();
    let _ = connection.flush();
    Ok(())
}

pub(super) fn self_test() {
    assert_eq!(deadline(100, 103, 10), 110);
    assert_eq!(deadline(100, 110, 10), 120);
    assert_eq!(deadline(100, 125, 10), 135);
    for maximum in [30, 60, 90, 144] {
        for ms in (0..43_000u32).step_by(17) {
            let current = schedule(u64::from(ms) * 1_000_000, ms, maximum);
            assert!(current.idle || (SECOND / maximum..=SECOND / 30).contains(&current.interval));
        }
    }
    assert!(schedule(33 * SECOND, 0, 144).idle);
    assert!(schedule(43 * SECOND, 0, 144).done);
    println!("Bounded rates, irregular intervals, eight-second idle and termination passed");
}

pub(super) fn command(arguments: &[OsString]) -> Result<u8, (String, u8)> {
    if arguments.len() == 1 && arguments[0] == "--self-test" { self_test(); return Ok(0); }
    let mut csv = false;
    let mut cap = None;
    for word in arguments {
        if word == "--csv" && !csv { csv = true; continue; }
        let fps = word.to_str().and_then(|word| state::decimal(word).ok()).filter(|value| (30..=144).contains(value));
        if fps.is_none() || cap.is_some() { return Err(("Use test cadence [MAXIMUM-FPS] [--csv]".into(), 64)); }
        cap = fps;
    }
    measure(cap.unwrap_or(144), csv).map(|()| 0).map_err(|error| (error, 1))
}

#[cfg(test)]
mod tests {
    #[test]
    fn retains_the_bounds_and_idle_cadence() { super::self_test(); }
}
