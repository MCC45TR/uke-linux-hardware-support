// SPDX-License-Identifier: MIT

use super::text;
use libc::{c_char, c_int, c_short, c_uint, c_void, termios, wchar_t, FILE};
use std::io::{self, IsTerminal};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

const INPUT: c_int = libc::STDIN_FILENO;
const ERR: c_int = -1;
const KEY_CODE_YES: c_int = 0o400;
const KEY_MOUSE: c_uint = 0o631;
const KEY_RESIZE: c_uint = 0o632;
const BOLD: c_uint = 1 << 21;
const REVERSE: c_uint = 1 << 18;
const BUTTON_UP: c_uint = 1;
const BUTTON_DOWN: c_uint = 2;
const WHEEL_UP: c_uint = 2 << 15;
const WHEEL_DOWN: c_uint = 2 << 20;
const MOTION: c_uint = 8 << 25;
const POINTER_MASK: c_uint = BUTTON_UP | BUTTON_DOWN | WHEEL_UP | WHEEL_DOWN | MOTION;
static IN_USE: AtomicBool = AtomicBool::new(false);
static SIGNAL: AtomicI32 = AtomicI32::new(0);
static RESIZED: AtomicBool = AtomicBool::new(false);
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);

#[repr(C)]
struct MouseEvent {
    id: c_short,
    x: c_int,
    y: c_int,
    z: c_int,
    buttons: c_uint,
}

#[link(name = "ncursesw")]
#[link(name = "tinfo")]
extern "C" {
    static mut stdscr: *mut c_void;
    fn newterm(kind: *const c_char, output: *mut FILE, input: *mut FILE) -> *mut c_void;
    fn delscreen(screen: *mut c_void);
    fn endwin() -> c_int;
    fn cbreak() -> c_int;
    fn noecho() -> c_int;
    fn keypad(window: *mut c_void, enabled: bool) -> c_int;
    fn curs_set(mode: c_int) -> c_int;
    fn set_escdelay(ms: c_int) -> c_int;
    fn has_colors() -> bool;
    fn start_color() -> c_int;
    fn use_default_colors() -> c_int;
    fn init_pair(pair: c_short, foreground: c_short, background: c_short) -> c_int;
    fn tigetnum(name: *const c_char) -> c_int;
    fn has_mouse() -> bool;
    fn mousemask(mask: c_uint, old: *mut c_uint) -> c_uint;
    fn mouseinterval(ms: c_int) -> c_int;
    fn getmouse(event: *mut MouseEvent) -> c_int;
    fn wget_wch(window: *mut c_void, value: *mut c_uint) -> c_int;
    fn wtimeout(window: *mut c_void, ms: c_int);
    fn def_prog_mode() -> c_int;
    fn reset_prog_mode() -> c_int;
    fn clearok(window: *mut c_void, enabled: bool) -> c_int;
    fn resize_term(rows: c_int, columns: c_int) -> c_int;
    fn getmaxy(window: *const c_void) -> c_int;
    fn getmaxx(window: *const c_void) -> c_int;
    fn werase(window: *mut c_void) -> c_int;
    fn wmove(window: *mut c_void, row: c_int, column: c_int) -> c_int;
    fn wattr_set(window: *mut c_void, flags: c_uint, pair: c_short, opts: *mut c_void) -> c_int;
    fn waddnwstr(window: *mut c_void, text: *const wchar_t, count: c_int) -> c_int;
    fn whline(window: *mut c_void, character: c_uint, count: c_int) -> c_int;
    fn wrefresh(window: *mut c_void) -> c_int;
}

extern "C" {
    static mut stdin: *mut FILE;
    static mut stdout: *mut FILE;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Down, Up, Left, Right, Home, End, Backspace, Delete, PageDown, PageUp,
    Enter, BackTab, Function(u8), Other,
}

impl Key {
    fn decode(value: c_uint) -> Self {
        match value {
            0o402 => Self::Down, 0o403 => Self::Up, 0o404 => Self::Left, 0o405 => Self::Right,
            0o406 => Self::Home, 0o407 => Self::Backspace, 0o512 => Self::Delete,
            0o522 => Self::PageDown, 0o523 => Self::PageUp, 0o527 => Self::Enter,
            0o541 => Self::BackTab, 0o550 => Self::End,
            0o411..=0o507 => Self::Function((value - 0o410) as u8),
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerKind { Press, Release, Move, Wheel(i32) }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PointerEvent { pub row: i32, pub column: i32, pub kind: PointerKind }

#[derive(Debug, Eq, PartialEq)]
pub enum Event {
    Character(char), Special(Key), Pointer(Vec<PointerEvent>), Resize, Idle, Closed, Interrupted(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style { Plain, Accent, Warning, Danger, Button, Selected }

struct Owner;
impl Drop for Owner {
    fn drop(&mut self) { IN_USE.store(false, Ordering::Release); }
}

struct SignalAction(c_int, libc::sigaction);
impl SignalAction {
    fn set(signal: c_int, handler: libc::sighandler_t) -> io::Result<Self> {
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = handler;
        let mut original = MaybeUninit::uninit();
        unsafe {
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(signal, &action, original.as_mut_ptr()) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(signal, original.assume_init()))
        }
    }
}

impl Drop for SignalAction {
    fn drop(&mut self) { unsafe { libc::sigaction(self.0, &self.1, ptr::null_mut()); } }
}

extern "C" fn stop(signal: c_int) {
    if signal == libc::SIGWINCH {
        RESIZED.store(true, Ordering::Relaxed);
    } else {
        let _ = SIGNAL.compare_exchange(0, signal, Ordering::Relaxed, Ordering::Relaxed);
    }
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        let byte = 1u8;
        unsafe {
            let errno = libc::__errno_location();
            let previous = *errno;
            libc::write(fd, (&byte as *const u8).cast(), 1);
            *errno = previous;
        }
    }
}

fn signal_pipe() -> Result<(OwnedFd, OwnedFd), String> {
    let mut pipes = [-1; 2];
    if unsafe { libc::pipe2(pipes.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } == -1 {
        return Err("Cannot create terminal signal pipe".into());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(pipes[0]), OwnedFd::from_raw_fd(pipes[1])) })
}

pub struct Terminal {
    screen: *mut c_void,
    window: *mut c_void,
    original: termios,
    signals: Vec<SignalAction>,
    signal_read: OwnedFd,
    _signal_write: OwnedFd,
    colors: bool,
    mouse: bool,
    _owner: Owner,
}

impl Terminal {
    pub fn open(colors: bool) -> Result<Self, String> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err("TUI requires an interactive terminal; use 'uke-control actions --json' for metadata".into());
        }
        if std::env::var_os("TERM").is_none_or(|kind| kind.is_empty() || kind == "dumb") {
            return Err("Set TERM to a supported interactive terminal".into());
        }
        if IN_USE.swap(true, Ordering::AcqRel) {
            return Err("Terminal is already active".into());
        }
        let owner = Owner;
        let (signal_read, signal_write) = signal_pipe()?;
        let mut original = MaybeUninit::uninit();
        unsafe {
            if libc::tcgetattr(INPUT, original.as_mut_ptr()) == -1 {
                return Err("Cannot save terminal mode".into());
            }
            let original = original.assume_init();
            libc::setlocale(libc::LC_ALL, c"".as_ptr());
            if libc::nl_langinfo(libc::CODESET).is_null()
                || std::ffi::CStr::from_ptr(libc::nl_langinfo(libc::CODESET)).to_bytes() != b"UTF-8"
            {
                libc::setlocale(libc::LC_CTYPE, c"C.UTF-8".as_ptr());
            }
            let screen = newterm(ptr::null(), stdout, stdin);
            if screen.is_null() {
                libc::tcsetattr(INPUT, libc::TCSANOW, &original);
                return Err("Cannot initialize terminal".into());
            }
            let mut terminal = Self { screen, window: stdscr, original, signals: Vec::new(),
                signal_read, _signal_write: signal_write,
                colors: false, mouse: false, _owner: owner };
            if terminal.window.is_null() || cbreak() == ERR || noecho() == ERR
                || keypad(terminal.window, true) == ERR || set_escdelay(30) == ERR
            {
                return Err("Cannot configure terminal input".into());
            }
            curs_set(0);
            if colors && has_colors() && start_color() != ERR && use_default_colors() != ERR {
                let button_background = if tigetnum(c"colors".as_ptr()) >= 256 { 24 } else { 4 };
                terminal.colors = init_pair(1, 6, -1) != ERR && init_pair(2, 3, -1) != ERR
                    && init_pair(3, 1, -1) != ERR && init_pair(4, 7, button_background) != ERR;
            }
            terminal.mouse = mousemask(POINTER_MASK, ptr::null_mut()) != 0 && has_mouse();
            mouseinterval(0);
            terminal.pointer(true);
            SIGNAL.store(0, Ordering::Relaxed);
            RESIZED.store(false, Ordering::Relaxed);
            SIGNAL_FD.store(terminal._signal_write.as_raw_fd(), Ordering::Relaxed);
            for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGWINCH] {
                terminal.signals.push(SignalAction::set(signal, stop as *const () as usize)
                    .map_err(|_| "Cannot install terminal signal handling")?);
            }
            Ok(terminal)
        }
    }

    fn pointer(&self, enabled: bool) {
        if self.mouse {
            let code = if enabled { c"\x1b[?1003l\x1b[?1002h\x1b[?1006h" }
                else { c"\x1b[?1002l\x1b[?1003l\x1b[?1006l" };
            unsafe { libc::fputs(code.as_ptr(), stdout); libc::fflush(stdout); }
        }
    }

    fn signal_event(&mut self) -> Option<Event> {
        let mut buffer = [0u8; 64];
        // Multiple deliveries coalesce in the atomic flags and share one wakeup.
        while unsafe { libc::read(self.signal_read.as_raw_fd(), buffer.as_mut_ptr().cast(), buffer.len()) } > 0 {}
        let signal = SIGNAL.load(Ordering::Relaxed);
        if signal != 0 {
            Some(Event::Interrupted(signal))
        } else if RESIZED.swap(false, Ordering::Relaxed) {
            self.resize();
            Some(Event::Resize)
        } else {
            None
        }
    }

    fn read_key(&mut self) -> Option<Event> {
        let mut value = 0;
        let result = unsafe {
            wtimeout(self.window, 0);
            wget_wch(self.window, &mut value)
        };
        match result {
            KEY_CODE_YES if value == KEY_RESIZE => Some(Event::Resize),
            KEY_CODE_YES if value == KEY_MOUSE => Some(Event::Pointer(Self::mouse_events())),
            KEY_CODE_YES => Some(Event::Special(Key::decode(value))),
            ERR if unsafe { libc::feof(stdin) != 0 || libc::ferror(stdin) != 0 } => Some(Event::Closed),
            ERR => None,
            _ => char::from_u32(value).map(Event::Character),
        }
    }

    pub fn event(&mut self, timeout: Option<Duration>) -> Event {
        let began = Instant::now();
        let mut fds = [
            libc::pollfd { fd: INPUT, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: self.signal_read.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        loop {
            if let Some(event) = self.signal_event() { return event; }
            if let Some(event) = self.read_key() { return event; }
            let remaining = timeout.map_or(-1, |limit| {
                limit.saturating_sub(began.elapsed()).as_millis().min(i32::MAX as u128) as i32
            });
            match unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, remaining) } {
                0 => return Event::Idle,
                result if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted => {
                    return Event::Closed;
                }
                _ if fds[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 =>
                    return Event::Closed,
                _ => {}
            }
        }
    }

    fn resize(&mut self) {
        unsafe {
            let mut size = MaybeUninit::<libc::winsize>::zeroed();
            if libc::ioctl(INPUT, libc::TIOCGWINSZ, size.as_mut_ptr()) == 0 {
                let size = size.assume_init();
                if size.ws_row != 0 && size.ws_col != 0 && self.dimensions() != (i32::from(size.ws_row), i32::from(size.ws_col)) {
                    resize_term(i32::from(size.ws_row), i32::from(size.ws_col));
                }
            }
            clearok(self.window, true);
        }
    }

    fn mouse_events() -> Vec<PointerEvent> {
        let mut events = Vec::new();
        loop {
            let mut source = MaybeUninit::<MouseEvent>::uninit();
            if unsafe { getmouse(source.as_mut_ptr()) } == ERR { return events; }
            let event = unsafe { source.assume_init() };
            let kind = if event.buttons & WHEEL_UP != 0 { PointerKind::Wheel(-3) }
                else if event.buttons & WHEEL_DOWN != 0 { PointerKind::Wheel(3) }
                else if event.buttons & BUTTON_UP != 0 { PointerKind::Release }
                else if event.buttons & BUTTON_DOWN != 0 { PointerKind::Press }
                else if event.buttons & MOTION != 0 { PointerKind::Move }
                else { continue };
            events.push(PointerEvent { row: event.y, column: event.x, kind });
        }
    }

    pub fn dimensions(&self) -> (i32, i32) {
        unsafe { (getmaxy(self.window), getmaxx(self.window)) }
    }

    pub fn erase(&mut self) { unsafe { werase(self.window); curs_set(0); } }
    pub fn refresh(&mut self) { unsafe { wrefresh(self.window); } }

    pub fn cursor(&mut self, row: i32, column: i32) {
        unsafe { if wmove(self.window, row, column) != ERR { curs_set(1); } }
    }

    fn attributes(&mut self, style: Style) {
        let (flags, pair) = match style {
            Style::Plain => (0, 0), Style::Accent => (BOLD, 1), Style::Warning => (BOLD, 2),
            Style::Danger => (BOLD, 3), Style::Button if self.colors => (0, 4),
            Style::Button => (REVERSE, 0), Style::Selected => (BOLD | REVERSE, 0),
        };
        unsafe { wattr_set(self.window, flags, if self.colors { pair } else { 0 }, ptr::null_mut()); }
    }

    pub fn line(&mut self, row: i32, column: i32, width: i32, value: &str, style: Style) {
        let (rows, columns) = self.dimensions();
        if row < 0 || row >= rows || column < 0 || column >= columns || width <= 0 { return; }
        let clean = text::sanitize(value.as_bytes());
        let clipped = text::clipped(&clean, width.min(columns - column) as usize);
        let mut wide: Vec<_> = clipped.chars().map(|letter| letter as wchar_t).collect();
        let count = wide.len() as c_int;
        wide.push(0);
        self.attributes(style);
        unsafe {
            if wmove(self.window, row, column) != ERR { waddnwstr(self.window, wide.as_ptr(), count); }
        }
        self.attributes(Style::Plain);
    }

    pub fn fill(&mut self, row: i32, column: i32, height: i32, width: i32, style: Style) {
        let (rows, columns) = self.dimensions();
        if column < 0 || column >= columns || width <= 0 { return; }
        self.attributes(style);
        for line in row.max(0)..row.saturating_add(height).min(rows) {
            unsafe {
                if wmove(self.window, line, column) != ERR {
                    whline(self.window, u32::from(b' '), width.min(columns - column));
                }
            }
        }
        self.attributes(Style::Plain);
    }

    pub fn pause(&mut self) -> Result<Paused<'_>, String> {
        if unsafe { def_prog_mode() } == ERR {
            return Err("Cannot save interactive terminal state".into());
        }
        let interrupt = SignalAction::set(libc::SIGINT, libc::SIG_IGN).map_err(|_| "Cannot guard terminal handoff")?;
        let quit = SignalAction::set(libc::SIGQUIT, libc::SIG_IGN).map_err(|_| "Cannot guard terminal handoff")?;
        self.pointer(false);
        unsafe { endwin(); libc::tcsetattr(INPUT, libc::TCSANOW, &self.original); }
        Ok(Paused { terminal: self, _interrupt: interrupt, _quit: quit })
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        SIGNAL_FD.store(-1, Ordering::Relaxed);
        self.signals.clear();
        self.pointer(false);
        unsafe {
            endwin();
            delscreen(self.screen);
            libc::tcsetattr(INPUT, libc::TCSANOW, &self.original);
        }
    }
}

pub struct Paused<'a> {
    terminal: &'a mut Terminal,
    _interrupt: SignalAction,
    _quit: SignalAction,
}

impl Drop for Paused<'_> {
    fn drop(&mut self) {
        unsafe {
            reset_prog_mode();
            curs_set(0);
        }
        self.terminal.resize();
        self.terminal.pointer(true);
    }
}
