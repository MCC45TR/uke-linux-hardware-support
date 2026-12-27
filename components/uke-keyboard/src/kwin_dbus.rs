use std::io::{self, Read, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use dbus::Message;
use dbus::arg::prop_cast;
use dbus::blocking::stdintf::org_freedesktop_dbus::Properties;
use dbus::blocking::{Connection, Proxy};
use dbus::channel::{BusType, Channel};
use dbus::message::MatchRule;
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::clipboard;
use crate::gamepad::{GamepadEvent, Gamepads};
use crate::glide::Stroke;
use crate::input::FocusToken;
use crate::layout::{LayoutNames, plasma_locales};
use crate::physical_keyboard::KeyboardMonitor;
use crate::presentation::GREETER;
use crate::static_laptop::session::{StaticEvents, StaticSession};
use crate::suggestions::Suggestions;
use crate::voice::{self, Status as VoiceStatus};
use crate::wayland::{KWinInput, TextEditor};

const SERVICE: &str = "org.kde.KWin";
const PATH: &str = "/VirtualKeyboard";
const INTERFACE: &str = "org.kde.kwin.VirtualKeyboard";
const LAYOUT_SERVICE: &str = "org.kde.keyboard";
const LAYOUT_PATH: &str = "/Layouts";
const LAYOUT_INTERFACE: &str = "org.kde.KeyboardLayouts";
const CONTROL_SERVICE: &str = "org.uke.PlasmaKeyboardRust";
const CONTROL_PATH: &str = "/org/uke/PlasmaKeyboardRust";
const CONTROL_INTERFACE: &str = "org.uke.PlasmaKeyboardRust";
const SETTINGS_SERVICE: &str = "org.uke.KeyboardSettings";
const SCREEN_LOCK: &str = "org.freedesktop.ScreenSaver";
const PLASMA_CONFIG: &str = "org.kde.kconfig.notify";
const PLASMA_KEYBOARD_CONFIG: &str = "/plasmakeyboardrc";
pub(crate) const TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Default)]
struct IdleReclaim {
    visible: bool,
    deadline: Option<Instant>,
}

pub(crate) fn release_free_pages() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: glibc's allocator synchronizes its own arenas.
    unsafe {
        libc::malloc_trim(0);
    }
}

impl IdleReclaim {
    fn update(&mut self, visible: bool, now: Instant) {
        if self.visible != visible {
            self.visible = visible;
            self.deadline = (!visible).then(|| now + Duration::from_secs(2));
        }
    }

    fn take_due(&mut self, now: Instant, pressure: bool) -> bool {
        if pressure || self.deadline.is_some_and(|due| due <= now) {
            self.deadline = None;
            return true;
        }
        false
    }
}

pub(crate) enum PanelRequest {
    TrimHiddenPages,
    Refresh(FocusToken),
    Open(FocusToken),
    OpenDock(FocusToken),
    OpenTools(FocusToken),
    DismissDock(FocusToken),
    RecoverLockDock(FocusToken),
    Vibrate(u32),
    PanelActivity,
    RefreshPresentation,
    DesktopHints(u32),
    StaticDisplayChanged,
    RequestStatic,
    OpenSettings(String),
    SettingsState {
        available: bool,
        active: bool,
        light: i32,
        failed: bool,
        mask: i32,
        rate: i32,
        speaker: bool,
    },
    ConfigurePad(bool),
    NormalKeyboard,
    AnswerStatic(u32, bool),
    ReadClipboard {
        request: u32,
        editor: TextEditor,
        pins: Vec<String>,
    },
    PasteClipboard {
        request: u32,
        revision: u32,
        row: u32,
    },
    FilterClipboard {
        request: u32,
        revision: u32,
        query: String,
    },
    CloseClipboard(u32),
    ClipboardExpiry(u32),
    SurfaceInUse(bool),
    ChangeClipboard {
        request: u32,
        revision: u32,
        action: ClipboardAction,
    },
    SelectLayout(String),
    DictionaryLocale(String),
    Suggest {
        locale: String,
        prefix: String,
    },
    Glide {
        request: u32,
        editor: TextEditor,
        stroke: Stroke,
        locale: String,
        shift: bool,
        caps: bool,
    },
    ChooseGlide {
        request: u32,
        index: usize,
    },
    BeginVoice {
        editor: TextEditor,
        locale: String,
    },
    StopVoice,
    CancelVoice,
    ToggleDesktop,
}

pub(crate) enum PanelUpdate {
    Locale(&'static str),
    KeymapGroupChanged,
    DesktopHints(u32, Vec<String>),
    PhysicalKeyboard(bool),
    PhysicalMouse(bool),
    StaticAvailable(bool),
    MirrorTouchpad(bool),
    DockOutput(String),
    WorkArea(i32, i32),
    LockClearance(i32, i32),
    StaticOutput(String),
    StaticOffer(u32),
    WallpaperChanged,
    GamepadActive(bool),
    GamepadInput(FocusToken, GamepadEvent),
    ClipboardLoaded(ClipboardView),
    ShareTargets(u32, u32, u32, Vec<String>, String),
    ShareResult(u32, u32, u32, bool),
    ClipboardImages(u32, u32, Vec<(String, u32, u32)>),
    ClipboardFiltered(u32, u32, String, Vec<(usize, String)>),
    GlideAlternatives(u32, Vec<String>),
    Voice(VoiceStatus),
    ToggleFloating,
    ToggleDesktop,
    SessionLock(bool),
    DockVisibility(bool),
    RecoverLockDock(FocusToken),
    PlasmaPreferencesChanged,
    UkePreferencesChanged,
    ReleaseHiddenResources,
    Suggestions {
        locale: String,
        prefix: String,
        words: Vec<String>,
    },
}

pub(crate) enum ClipboardAction {
    ShareTargets(u32, u32),
    ShareText(u32, u32),
    PreviewImages,
    TogglePin(u32),
    ClearHistory,
}

#[derive(Default)]
pub(crate) struct ClipboardView {
    pub request: u32,
    pub revision: u32,
    pub available: bool,
    pub can_clear: bool,
    pub pinned_count: u32,
    pub has_images: bool,
    pub previews: Vec<String>,
    pub save_pins: Option<Vec<String>>,
}

struct ClipboardSnapshot {
    offer: Option<crate::clipboard_share::Offer>,
    request: u32,
    revision: u32,
    editor: TextEditor,
    available: bool,
    history: Vec<String>,
    images: Vec<(usize, u32, u32)>,
    pins: Vec<String>,
}

struct GlideResult {
    request: u32,
    focus: FocusToken,
    committed: String,
    cursor: i32,
    alternatives: Vec<String>,
}

impl ClipboardSnapshot {
    fn entries(&self) -> impl Iterator<Item = &String> {
        self.pins.iter().chain(
            self.history
                .iter()
                .filter(|entry| !self.pins.contains(entry)),
        )
    }

    fn view(&self, save_pins: bool) -> ClipboardView {
        ClipboardView {
            request: self.request,
            revision: self.revision,
            available: self.available || !self.pins.is_empty(),
            can_clear: self.available && (!self.history.is_empty() || !self.images.is_empty()),
            pinned_count: self.pins.len() as u32,
            has_images: !self.images.is_empty(),
            previews: self
                .entries()
                .map(|entry| clipboard::preview(entry))
                .collect(),
            save_pins: save_pins.then(|| self.pins.clone()),
        }
    }

    fn cleared_view(&mut self) -> ClipboardView {
        self.offer = None;
        self.history.clear();
        self.images.clear();
        self.revision = self.revision.wrapping_add(1);
        self.view(false)
    }

    fn toggle_pin(&mut self, row: usize) -> bool {
        self.offer = None;
        if row < self.pins.len() {
            self.pins.remove(row);
            return true;
        }
        if self.pins.len() == clipboard::MAX_PINS {
            return false;
        }
        let entry = self.entries().nth(row).cloned();
        if let Some(entry) = entry {
            self.pins.push(entry);
            true
        } else {
            false
        }
    }
}

pub(crate) struct Requests {
    sender: Sender<PanelRequest>,
    wake: UnixStream,
}

impl Requests {
    pub(crate) fn send(&self, request: PanelRequest) {
        if self.sender.send(request).is_ok() {
            // If the socket is full, a wakeup is already pending.
            let _ = (&self.wake).write(&[1]);
        }
    }
}

pub(crate) fn start(
    input: &Arc<Mutex<KWinInput>>,
    physical: Arc<AtomicBool>,
    floating: Arc<AtomicBool>,
    publish: impl Fn(PanelUpdate) + Send + 'static,
) -> Option<Requests> {
    let (sender, receiver) = mpsc::channel();
    let (wake, mut reader) = UnixStream::pair().ok()?;
    wake.set_nonblocking(true).ok()?;
    let input = Arc::downgrade(input);
    std::thread::Builder::new()
        .name("kwin-panel-requests".into())
        .spawn(move || {
            // Let the greeter request full keys even if a hardware keyboard is
            // present. There is no text suggestion bar on a login screen.
            let devices = if *GREETER { None } else { KeyboardMonitor::new() };
            let seat = devices.as_ref().map_or("", KeyboardMonitor::seat);
            let mut gamepads = Gamepads::default();
            if !seat.is_empty() {
                gamepads.scan(seat);
            }
            let mut gamepad_active = false;
            let layout_changed = |group, locale| update_layout(&input, &publish, group, locale);
            let update_keyboard = |attached: bool, keep_pad: bool| {
                if attached != physical.swap(attached, Ordering::AcqRel) {
                    if keep_pad {
                        if let Some(input) = input.upgrade()
                            && let Ok(mut input) = input.lock()
                        {
                            input.desktop_input(|device| device.reset_layout());
                        }
                    } else if attached {
                        revoke_desktop_input(&input);
                    }
                    publish(PanelUpdate::PhysicalKeyboard(attached));
                    return true;
                }
                false
            };
            let snapshot = devices.as_ref().and_then(|d| d.connected().ok());
            let mut keyboard = snapshot.map(|state| state.keyboard);
            let mut mouse = snapshot.is_some_and(|state| state.mouse);
            publish(PanelUpdate::PhysicalMouse(mouse));
            let attached = keyboard.unwrap_or(false);
            physical.store(attached, Ordering::Release);
            publish(PanelUpdate::PhysicalKeyboard(attached));
            let mut bus = connect();
            let mut static_session = if *GREETER { None } else { StaticSession::new(seat) };
            let mut static_available = false;
            let mut static_unlocked = false;
            let mut lock_probe = LockProbe::default();
            let mut locales = Vec::new();
            let mut suggestions = Suggestions::default();
            let mut mirror_touchpad = false;
            let mut dock_output = String::new();
            let mut dock_requests = DockRequests::default();
            let mut lock_retry: Option<(FocusToken, Instant)> = None;
            let mut clipboard: Option<ClipboardSnapshot> = None;
            let mut expiry = clipboard::Expiry::default();
            let mut reclaim = IdleReclaim::default();
            let mut glide_result: Option<GlideResult> = None;
            let mut voice: Option<voice::Process> = None;
            if let Some(connection) = &bus {
                static_unlocked = lock_probe.start(connection, &publish, &mut dock_requests);
                publish(PanelUpdate::DockVisibility(panel_visible(connection)));
                refresh_layouts(connection, &mut locales, &layout_changed);
                refresh_dock_output(connection, &mut dock_output, &publish);
            }
            if let Some(session) = &mut static_session
                && let Some(input) = input.upgrade()
            {
                if let Some(update) = session.update(
                    &input,
                    static_unlocked,
                    keyboard,
                    floating.load(Ordering::Acquire),
                    &StaticEvents::default(),
                ) {
                    publish(update);
                }
                if session.available {
                    static_available = true;
                    publish(PanelUpdate::StaticAvailable(true));
                }
            }
            loop {
                let Ok(ready) = wait(
                    &reader,
                    bus.as_ref(),
                    devices.as_ref(),
                    &gamepads,
                    voice.as_ref(),
                    static_session.as_ref(),
                    suggestions.pressure(),
                    lock_retry
                        .map(|(_, deadline)| deadline)
                        .into_iter()
                        .chain(lock_probe.deadline)
                        .chain(expiry.deadline)
                        .chain(reclaim.deadline)
                        .min(),
                ) else {
                    break;
                };
                if ready.memory_pressure {
                    // Drop both the index and its one-shot trigger. A subsequent
                    // suggestion or swipe can rebuild it on demand.
                    suggestions = Suggestions::default();
                }
                let input_changed = ready.devices
                    && devices
                        .as_ref()
                        .is_some_and(KeyboardMonitor::devices_changed);
                if input_changed {
                    let snapshot = devices.as_ref().and_then(|d| d.connected().ok());
                    keyboard = snapshot.map(|state| state.keyboard);
                    let present = snapshot.is_some_and(|state| state.mouse);
                    if present != mouse {
                        mouse = present;
                        publish(PanelUpdate::PhysicalMouse(mouse));
                    }
                }
                let keep_pad = static_session.as_ref().is_some_and(StaticSession::keep_pad);
                let keyboard_changed = input_changed && keyboard.is_some_and(|k| update_keyboard(k, keep_pad));
                let mut refresh_presentation = keyboard_changed;
                let mut retry_open = false;
                if keyboard_changed && !physical.load(Ordering::Acquire) {
                    suggestions = Suggestions::default();
                }
                if keyboard_changed {
                    clipboard = None;
                    glide_result = None;
                }
                if input_changed {
                    if gamepads.scan(seat) && gamepad_active {
                        gamepad_active = false;
                        publish(PanelUpdate::GamepadActive(false));
                    }
                }
                if ready.session {
                    gamepads.session_changed();
                }
                if ready.bus
                    && let Some(connection) = &bus
                    && connection
                        .channel()
                        .read_write(Some(Duration::ZERO))
                        .is_err()
                {
                    bus = None;
                    expiry = clipboard::Expiry::default();
                    suggestions = Suggestions::default();
                    lock_probe = LockProbe::default();
                    static_unlocked = false;
                    revoke_desktop_input(&input);
                    gamepads.release();
                    if !dock_output.is_empty() {
                        dock_output.clear();
                        publish(PanelUpdate::DockOutput(String::new()));
                    }
                    mirror_touchpad = false;
                    clipboard = None;
                    glide_result = None;
                    publish(PanelUpdate::SessionLock(true));
                    publish(PanelUpdate::DockVisibility(false));
                }
                if let Some(connection) = &bus {
                    let (changed, locked, activation_changed) = dispatch_messages(
                        connection, &mut locales, &input, &mut dock_requests, &mut expiry, &publish,
                        || static_session.as_mut().is_some_and(|s| s.request_entry(keyboard)),
                    );
                    refresh_presentation |= changed;
                    retry_open |= activation_changed;
                    if let Some(locked) = locked {
                        lock_probe.observe(Some(locked), Instant::now());
                        static_unlocked = !locked;
                    }
                    if locked == Some(true) {
                        suggestions = Suggestions::default();
                        clipboard = None;
                        glide_result = None;
                        gamepads.release();
                        clear_voice(&mut voice, &publish);
                    }
                }
                if voice
                    .as_ref()
                    .is_some_and(|process| Instant::now() >= process.deadline)
                {
                    voice = None;
                    publish(PanelUpdate::Voice(VoiceStatus::Unavailable));
                }
                if ready.voice_session
                    && let Some(process) = &mut voice
                {
                    process.session.receive();
                    if !process.session.active() {
                        clear_voice(&mut voice, &publish);
                    }
                }
                if let Some(process) = &voice
                    && (bus.is_none() || !voice_editor(&input, &physical, process.editor))
                {
                    clear_voice(&mut voice, &publish);
                }
                if ready.requests && !matches!(reader.read(&mut [0; 128]), Ok(1..)) {
                    break;
                }
                for request in receiver.try_iter() {
                    if let PanelRequest::TrimHiddenPages = request {
                        if !reclaim.visible {
                            release_free_pages();
                        }
                        continue;
                    }
                    if let PanelRequest::SurfaceInUse(visible) = request {
                        reclaim.update(visible, Instant::now());
                        continue;
                    }
                    if let PanelRequest::ConfigurePad(enabled) = request {
                        if let Some(session) = &mut static_session {
                            session.configure_pad(enabled);
                        }
                        continue;
                    }
                    if matches!(request, PanelRequest::RequestStatic) {
                        if let Some(session) = &mut static_session {
                            session.request_entry(keyboard);
                        }
                        continue;
                    }
                    if let PanelRequest::AnswerStatic(id, allow) = request {
                        if let Some(session) = &mut static_session {
                            session.answer(id, allow);
                        }
                        continue;
                    }
                    if matches!(
                        request,
                        PanelRequest::StaticDisplayChanged | PanelRequest::NormalKeyboard
                    ) {
                        if matches!(request, PanelRequest::NormalKeyboard)
                            && let Some(session) = &mut static_session
                        {
                            session.normal_keyboard();
                        }
                        continue;
                    }
                    if let PanelRequest::CloseClipboard(closed) = request {
                        if clipboard
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.request == closed)
                        {
                            clipboard = None;
                        }
                        continue;
                    }
                    if let PanelRequest::DictionaryLocale(locale) = request {
                        suggestions.select_language(&locale);
                        continue;
                    }
                    if let PanelRequest::Suggest { locale, prefix } = request {
                        if physical.load(Ordering::Acquire)
                            && input.upgrade().is_some_and(|input| {
                                input.lock().is_ok_and(|input| input.text_editor().is_some())
                            })
                        {
                            let words = suggestions.suggest(&locale, &prefix);
                            publish(PanelUpdate::Suggestions {
                                locale,
                                prefix,
                                words,
                            });
                        }
                        continue;
                    }
                    if bus.is_none() {
                        bus = connect();
                        if let Some(connection) = &bus {
                            static_unlocked = lock_probe.start(connection, &publish, &mut dock_requests);
                            publish(PanelUpdate::DockVisibility(panel_visible(connection)));
                            refresh_layouts(connection, &mut locales, &layout_changed);
                            refresh_presentation = true;
                        }
                    }
                    if let PanelRequest::ClipboardExpiry(minutes) = request {
                        if let Some(connection) = &bus && !*GREETER {
                            expiry.configure(connection, minutes);
                        }
                        continue;
                    }
                    if let PanelRequest::BeginVoice { editor, locale } = request {
                        if voice.is_none() {
                            voice = bus.as_ref().and_then(|connection| {
                                if voice_allowed(connection, &input, &physical, &floating, editor) {
                                    voice::Process::start(editor, &locale, seat).ok()
                                } else {
                                    None
                                }
                            });
                            publish(PanelUpdate::Voice(if voice.is_some() {
                                VoiceStatus::Starting
                            } else {
                                VoiceStatus::Unavailable
                            }));
                        }
                        continue;
                    }
                    if matches!(request, PanelRequest::StopVoice) {
                        if voice
                            .as_mut()
                            .is_some_and(|process| process.stop().is_err())
                        {
                            voice = None;
                            publish(PanelUpdate::Voice(VoiceStatus::Unavailable));
                        }
                        continue;
                    }
                    if matches!(request, PanelRequest::CancelVoice) {
                        clear_voice(&mut voice, &publish);
                        continue;
                    }
                    if let PanelRequest::ReadClipboard {
                        request,
                        editor,
                        pins,
                    } = request
                    {
                        clipboard = bus.as_ref().and_then(|bus| {
                            read_clipboard(bus, &input, &physical, request, editor, pins)
                        });
                        let view = clipboard.as_ref().map_or(
                            ClipboardView {
                                request,
                                ..ClipboardView::default()
                            },
                            |snapshot| snapshot.view(false),
                        );
                        publish(PanelUpdate::ClipboardLoaded(view));
                        continue;
                    }
                    if let PanelRequest::FilterClipboard { request, revision, query } = request {
                        if let Some(snapshot) = clipboard.as_ref().filter(|snapshot| {
                            snapshot.request == request && snapshot.revision == revision
                        }) && let Some(bus) = &bus
                            && clipboard_eligible(bus, &input, &physical, snapshot.editor)
                        {
                            let matches = clipboard::search(snapshot.entries(), &query);
                            publish(PanelUpdate::ClipboardFiltered(request, revision, query, matches));
                        }
                        continue;
                    }
                    if let PanelRequest::PasteClipboard {
                        request,
                        revision,
                        row,
                    } = request
                    {
                        if clipboard.as_ref().is_some_and(|snapshot| {
                            snapshot.request == request && snapshot.revision == revision
                        }) && let Some(snapshot) = clipboard.take()
                            && let Some(bus) = &bus
                        {
                            paste_clipboard(bus, &input, &physical, snapshot, row);
                        }
                        continue;
                    }
                    if let PanelRequest::ChangeClipboard {
                        request,
                        revision,
                        action,
                    } = request
                    {
                        if let Some(snapshot) = clipboard.as_mut().filter(|snapshot| {
                            snapshot.request == request && snapshot.revision == revision
                        }) && let Some(bus) = &bus
                            && clipboard_eligible(bus, &input, &physical, snapshot.editor)
                        {
                            match action {
                                ClipboardAction::ShareTargets(token, row) => {
                                    snapshot.offer = None;
                                    let Some(text) = snapshot.entries().nth(row as usize).cloned() else {
                                        continue;
                                    };
                                    let offer = crate::clipboard_share::Offer::load(bus, token, row as usize);
                                    if clipboard_eligible(bus, &input, &physical, snapshot.editor) {
                                        let labels = offer.as_ref().map_or_else(Vec::new, |o| o.labels());
                                        snapshot.offer = offer;
                                        publish(PanelUpdate::ShareTargets(request, revision, token, labels, text));
                                    }
                                }
                                ClipboardAction::ShareText(token, index) => {
                                    let sent = snapshot.offer.take().is_some_and(|offer| {
                                        offer.token == token && snapshot.entries().nth(offer.row).is_some_and(|text| {
                                            offer.submit(bus, index, text, || {
                                                clipboard_eligible(bus, &input, &physical, snapshot.editor)
                                            })
                                        })
                                    });
                                    publish(PanelUpdate::ShareResult(request, revision, token, sent));
                                }
                                ClipboardAction::PreviewImages => {
                                    let images = clipboard::history(bus)
                                        .filter(|now| now.images == snapshot.images && now.text == snapshot.history)
                                        .map(|_| clipboard::previews(&snapshot.images))
                                        .unwrap_or_default();
                                    if clipboard_eligible(bus, &input, &physical, snapshot.editor) {
                                        publish(PanelUpdate::ClipboardImages(request, revision, images));
                                    }
                                }
                                ClipboardAction::TogglePin(row)
                                    if snapshot.toggle_pin(row as usize) =>
                                {
                                    snapshot.revision = snapshot.revision.wrapping_add(1);
                                    publish(PanelUpdate::ClipboardLoaded(snapshot.view(true)));
                                }
                                ClipboardAction::ClearHistory
                                    if snapshot.available && clipboard::clear_history(bus) =>
                                {
                                    publish(PanelUpdate::ClipboardLoaded(snapshot.cleared_view()));
                                }
                                _ => (),
                            }
                        }
                        continue;
                    }
                    if let PanelRequest::Glide {
                        request,
                        editor,
                        stroke,
                        locale,
                        shift,
                        caps,
                    } = request
                    {
                        glide_result = None;
                        if let Some(connection) = &bus
                            && !physical.load(Ordering::Acquire)
                            && matches!(session_lock_state(connection), Ok((false,)))
                        {
                            let words = stroke.candidates(suggestions.words(&locale), shift, caps);
                            if matches!(session_lock_state(connection), Ok((false,))) {
                                glide_result =
                                    commit_glide(&input, &physical, request, editor, words);
                            }
                        }
                        let alternatives = glide_result
                            .as_ref()
                            .map_or_else(Vec::new, |result| result.alternatives.clone());
                        publish(PanelUpdate::GlideAlternatives(request, alternatives));
                        continue;
                    }
                    if let PanelRequest::ChooseGlide { request, index } = request {
                        if glide_result
                            .as_ref()
                            .is_some_and(|result| result.request == request)
                            && let Some(result) = glide_result.take()
                            && let Some(connection) = &bus
                            && matches!(session_lock_state(connection), Ok((false,)))
                        {
                            choose_glide(&input, &physical, result, index);
                        }
                        continue;
                    }
                    if let Some(connection) = &bus {
                        let proxy = connection.with_proxy(SERVICE, PATH, TIMEOUT);
                        if let PanelRequest::DesktopHints(serial) = request {
                            if matches!(session_lock_state(connection), Ok((false,))) {
                                publish(PanelUpdate::DesktopHints(serial, desktop_hints(connection)));
                            }
                        } else if let PanelRequest::OpenSettings(section) = request {
                            // Activate through the session bus so the application never
                            // inherits the input method socket or its Qt overrides.
                            if !*GREETER && desktop_unlocked(connection)
                                && let Ok(message) = Message::new_method_call(
                                    SETTINGS_SERVICE, "/org/uke/KeyboardSettings", SETTINGS_SERVICE, "Open",
                                )
                            {
                                let mut message = message.append1(section);
                                message.set_no_reply(true);
                                let _ = connection.channel().send(message);
                            }
                        } else if let PanelRequest::SettingsState {
                            available, active, light, failed, mask, rate, speaker,
                        } = request {
                            if !*GREETER && let Ok(mut message) = Message::new_signal(
                                CONTROL_PATH, CONTROL_INTERFACE, "SettingsState",
                            ) {
                                message.set_destination(Some(SETTINGS_SERVICE.into()));
                                message.set_auto_start(false);
                                let _ = connection.channel().send(message
                                    .append3(available, active, light)
                                    .append3(failed, mask, rate)
                                    .append1(speaker));
                            }
                        } else if let PanelRequest::SelectLayout(locale) = request {
                            select_layout(connection, &locales, &locale);
                        } else if matches!(request, PanelRequest::ToggleDesktop) {
                            if desktop_unlocked(connection) {
                                publish(PanelUpdate::ToggleDesktop);
                            }
                        } else if matches!(request, PanelRequest::RefreshPresentation) {
                            refresh_presentation = true;
                        } else if matches!(request, PanelRequest::PanelActivity) {
                            if !*GREETER && static_unlocked
                                && let Ok(message) = Message::new_signal(CONTROL_PATH, CONTROL_INTERFACE, "PanelActivity")
                            {
                                let _ = connection.channel().send(message);
                            }
                        } else if let PanelRequest::Vibrate(milliseconds) = request {
                            if let Ok(message) = Message::new_method_call(
                                "org.sigxcpu.Feedback", "/org/sigxcpu/Feedback",
                                "org.sigxcpu.Feedback.Haptic", "Vibrate",
                            ) {
                                let mut message = message.append2(
                                    "org.kde.plasma.keyboard", vec![(1.0_f64, milliseconds)],
                                );
                                message.set_auto_start(false);
                                message.set_no_reply(true);
                                let _ = connection.channel().send(message);
                            }
                        } else if let PanelRequest::RecoverLockDock(focus) = request {
                            if !dock_requests.blocks(focus) && dock_requests.recovered != Some(focus)
                                && !floating.load(Ordering::Acquire)
                                && !physical.load(Ordering::Acquire)
                                && matches!(session_lock_state(connection), Ok((true,)))
                                && can_recover_lock_dock(&proxy)
                                && is_current(&input, focus, true)
                            {
                                dock_requests.recovered = Some(focus);
                                // KScreenLocker briefly transfers focus to the login button
                                // during rejection. Do not destroy a mapped panel for this.
                                lock_retry = Some((focus, Instant::now() + Duration::from_millis(150)));
                            }
                        } else {
                            if matches!(request, PanelRequest::Open(_) | PanelRequest::OpenDock(_))
                            {
                                refresh_presentation = true;
                            }
                            if !static_session.as_ref().is_some_and(StaticSession::active) {
                                let _ = send_request(&proxy, &input, &physical, &floating, request, &mut dock_requests);
                                if dock_requests.dismissed.is_some() {
                                    lock_retry = None;
                                }
                            }
                        }
                        if !connection.channel().is_connected() {
                            bus = None;
                            expiry = clipboard::Expiry::default();
                            lock_probe = LockProbe::default();
                            static_unlocked = false;
                            revoke_desktop_input(&input);
                            gamepads.release();
                            if !dock_output.is_empty() {
                                dock_output.clear();
                                publish(PanelUpdate::DockOutput(String::new()));
                            }
                            mirror_touchpad = false;
                            clipboard = None;
                            glide_result = None;
                            clear_voice(&mut voice, &publish);
                            publish(PanelUpdate::SessionLock(true));
                        }
                    }
                }
                // Drain any reopen event before returning free pages. Keep
                // live Qt objects and the dictionary warm across short hides.
                if reclaim.take_due(Instant::now(), ready.memory_pressure) {
                    if reclaim.visible {
                        release_free_pages();
                    } else {
                        if !physical.load(Ordering::Acquire) {
                            suggestions = Suggestions::default();
                            glide_result = None;
                        }
                        // Trim on this thread once Qt has released its caches.
                        publish(PanelUpdate::ReleaseHiddenResources);
                    }
                }
                if let Some(connection) = &bus {
                    if lock_probe.deadline.is_some_and(|due| Instant::now() >= due) {
                        let active = session_lock_state(connection).ok().map(|(active,)| active);
                        lock_probe.observe(active, Instant::now());
                        if let Some(locked) = active {
                            dock_requests = DockRequests::for_session(locked && !*GREETER && !panel_visible(connection));
                        }
                        if active == Some(false) {
                            static_unlocked = true;
                            publish(PanelUpdate::SessionLock(false));
                            refresh_presentation = true;
                        }
                    }
                    let due = expiry.deadline.is_some_and(|t| Instant::now() >= t);
                    let confirmed = due && static_unlocked
                        && matches!(session_lock_state(connection), Ok((false,)));
                    let expiring = due && expiry.pause_if_due(connection);
                    // Blocking method replies can also leave signals queued.
                    let (changed, locked, activation_changed) = dispatch_messages(
                        connection, &mut locales, &input, &mut dock_requests, &mut expiry, &publish,
                        || static_session.as_mut().is_some_and(|s| s.request_entry(keyboard)),
                    );
                    refresh_presentation |= changed;
                    retry_open |= activation_changed;
                    if let Some(locked) = locked {
                        lock_probe.observe(Some(locked), Instant::now());
                        static_unlocked = !locked;
                    }
                    if locked == Some(true) {
                        suggestions = Suggestions::default();
                        clipboard = None;
                        glide_result = None;
                        gamepads.release();
                        clear_voice(&mut voice, &publish);
                    }
                    if expiring && expiry.finish(connection, confirmed && static_unlocked)
                        && let Some(snapshot) = &mut clipboard
                    {
                        publish(PanelUpdate::ClipboardLoaded(snapshot.cleared_view()));
                    }
                }
                if let Some(session) = &mut static_session
                    && let Some(input) = input.upgrade()
                    && let Some(update) = session.update(
                        &input,
                        static_unlocked,
                        keyboard,
                        floating.load(Ordering::Acquire),
                        &ready.static_events,
                    )
                {
                    publish(update);
                    refresh_presentation = true;
                    clipboard = None;
                    glide_result = None;
                    gamepads.release();
                    clear_voice(&mut voice, &publish);
                }
                let available = static_session.as_ref().is_some_and(|s| s.available);
                if available != static_available {
                    static_available = available;
                    publish(PanelUpdate::StaticAvailable(available));
                }
                if let Some(connection) = &bus {
                    if retry_open
                        && !static_session.as_ref().is_some_and(StaticSession::active)
                        && let Some(focus) = input.upgrade().and_then(|input| {
                            let input = input.lock().ok()?;
                            input.editor_commit().map(|(focus, _)| focus)
                        })
                    {
                        let request = if physical.load(Ordering::Acquire) {
                            PanelRequest::OpenTools(focus)
                        } else {
                            PanelRequest::Open(focus)
                        };
                        let proxy = connection.with_proxy(SERVICE, PATH, TIMEOUT);
                        let _ = send_request(&proxy, &input, &physical, &floating, request, &mut dock_requests);
                    }
                    if refresh_presentation {
                        refresh_dock_output(connection, &mut dock_output, &publish);
                        let enabled =
                            sync_mirror_touchpad(connection, &input, &physical, &floating);
                        if enabled != mirror_touchpad {
                            mirror_touchpad = enabled;
                            publish(PanelUpdate::MirrorTouchpad(enabled));
                        }
                    }
                    if gamepads.available()
                        && !static_session.as_ref().is_some_and(StaticSession::active)
                        && (refresh_presentation || input_changed || ready.session)
                    {
                        let eligible = gamepad_eligible(connection, &input, &physical, &floating);
                        gamepads.apply(seat, eligible);
                    }
                }
                if let Some((focus, deadline)) = lock_retry
                    && deadline <= Instant::now()
                {
                    lock_retry = None;
                    if let Some(connection) = &bus
                        && !dock_requests.blocks(focus) && dock_requests.recovered == Some(focus)
                        && !physical.load(Ordering::Acquire)
                        && !floating.load(Ordering::Acquire)
                        && is_current(&input, focus, true)
                        && matches!(session_lock_state(connection), Ok((true,)))
                    {
                        let proxy = connection.with_proxy(SERVICE, PATH, TIMEOUT);
                        if can_recover_lock_dock(&proxy)
                            && is_current(&input, focus, true)
                            && proxy.method_call::<(), _, _, _>(INTERFACE, "forceActivate", ()).is_ok()
                            // KWin shows a mapped panel synchronously. Recreate only
                            // if the same locked client still lacks a usable surface.
                            && matches!(proxy.get::<bool>(INTERFACE, "visible"), Ok(false))
                            && is_current(&input, focus, true)
                            && matches!(session_lock_state(connection), Ok((true,)))
                        {
                            publish(PanelUpdate::RecoverLockDock(focus));
                        }
                    }
                }
                let claimed = gamepads.claimed();
                if claimed != gamepad_active {
                    gamepad_active = claimed;
                    publish(PanelUpdate::GamepadActive(claimed));
                }
                if ready.gamepad && gamepad_active {
                    let focus = input
                        .upgrade()
                        .and_then(|input| input.lock().ok()?.current_focus());
                    match gamepads.events() {
                        Ok(events) => {
                            if let Some(focus) = focus {
                                for event in events {
                                    publish(PanelUpdate::GamepadInput(focus, event));
                                }
                            }
                        }
                        Err(_) => {
                            gamepads.release();
                            gamepad_active = false;
                            publish(PanelUpdate::GamepadActive(false));
                        }
                    }
                }
                if ready.voice
                    && let Some(process) = &mut voice
                {
                    let events = process
                        .events()
                        .unwrap_or_else(|_| vec![voice::Event::Failed]);
                    for event in events {
                        let status = match event {
                            voice::Event::Ready => VoiceStatus::Listening,
                            voice::Event::Decoding => VoiceStatus::Decoding,
                            voice::Event::Failed => VoiceStatus::Unavailable,
                            voice::Event::Text(text) if text.is_empty() => VoiceStatus::NoSpeech,
                            voice::Event::Text(text) => {
                                if let Some(connection) = &bus
                                    && process.session.active()
                                    && voice_allowed(
                                        connection,
                                        &input,
                                        &physical,
                                        &floating,
                                        process.editor,
                                    )
                                {
                                    commit_voice(&input, process.editor, &text);
                                }
                                VoiceStatus::Idle
                            }
                        };
                        publish(PanelUpdate::Voice(status));
                        if !matches!(status, VoiceStatus::Listening | VoiceStatus::Decoding) {
                            voice = None;
                            break;
                        }
                    }
                }
            }
            if let Some(session) = &mut static_session
                && let Some(input) = input.upgrade()
            {
                session.update(&input, false, keyboard, false, &StaticEvents::default());
            }
            revoke_desktop_input(&input);
        })
        .ok()?;
    Some(Requests { sender, wake })
}

fn refresh_dock_output(bus: &Connection, output: &mut String, publish: &impl Fn(PanelUpdate)) {
    // Input-panel-v1 toplevel placement follows KWin's active output.
    let result: Result<(String,), _> =
        bus.with_proxy(SERVICE, "/KWin", TIMEOUT)
            .method_call(SERVICE, "activeOutputName", ());
    let name = result.map_or_else(|_| String::new(), |(name,)| name);
    if *output != name {
        *output = name.clone();
        publish(PanelUpdate::DockOutput(name));
    }
}

pub(crate) fn wallpaper() -> Option<String> {
    let bus = Connection::new_session().ok()?;
    let plasma = bus.with_proxy("org.kde.plasmashell", "/PlasmaShell", TIMEOUT);
    let (values,): (dbus::arg::PropMap,) = plasma
        .method_call("org.kde.PlasmaShell", "wallpaper", (0u32,))
        .ok()?;
    prop_cast::<String>(&values, "Image").cloned()
}

fn connect() -> Option<Connection> {
    let mut channel = Channel::get_private(BusType::Session).ok()?;
    channel.set_watch_enabled(true);
    let bus = Connection::from(channel);
    let _ = bus.request_name(CONTROL_SERVICE, false, false, true);
    if !*GREETER {
        let _: Result<(bool,), _> = bus.with_proxy(SERVICE, "/Plugins", TIMEOUT).method_call(
            "org.kde.KWin.Plugins",
            "LoadPlugin",
            ("uke_effect_keyboard",),
        );
    }
    for signal in ["layoutChanged", "layoutListChanged"] {
        let rule = MatchRule::new_signal(LAYOUT_INTERFACE, signal)
            .with_sender(LAYOUT_SERVICE)
            .with_path(LAYOUT_PATH);
        let _ = bus.add_match_no_cb(&rule.match_str());
    }
    let _ = bus.add_match_no_cb("type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.keyboard'");
    if !*GREETER {
        let wallpaper = MatchRule::new_signal("org.kde.PlasmaShell", "wallpaperChanged")
            .with_path("/PlasmaShell")
            .with_sender("org.kde.plasmashell");
        let _ = bus.add_match_no_cb(&wallpaper.match_str());
        let lock = MatchRule::new_signal(SCREEN_LOCK, "ActiveChanged").with_sender(SCREEN_LOCK);
        let _ = bus.add_match_no_cb(&lock.match_str());
    }
    let config =
        MatchRule::new_signal(PLASMA_CONFIG, "ConfigChanged").with_path(PLASMA_KEYBOARD_CONFIG);
    let _ = bus.add_match_no_cb(&config.match_str());
    for signal in [
        "activeChanged",
        "activeClientSupportsTextInputChanged",
        "visibleChanged",
        "modeChanged",
    ] {
        let rule = MatchRule::new_signal(INTERFACE, signal)
            .with_sender(SERVICE)
            .with_path(PATH);
        let _ = bus.add_match_no_cb(&rule.match_str());
    }
    Some(bus)
}

pub fn toggle_floating() -> Result<(), dbus::Error> {
    toggle_mode("ToggleFloating")
}

pub fn toggle_desktop() -> Result<(), dbus::Error> {
    toggle_mode("ToggleDesktop")
}

fn toggle_mode(method: &str) -> Result<(), dbus::Error> {
    let bus = Connection::new_session()?;
    bus.with_proxy(CONTROL_SERVICE, CONTROL_PATH, TIMEOUT)
        .method_call(CONTROL_INTERFACE, method, ())
}

// KGlobalAccel exposes active sequences and defaults separately. Only show
// current, unmodified Meta chords from the desktop, never invoke an action.
type ShortcutInfo = (
    String,
    String,
    String,
    String,
    String,
    String,
    Vec<i32>,
    Vec<i32>,
);

fn collect_hints(rows: Vec<ShortcutInfo>, hints: &mut Vec<String>) {
    const META: i32 = 0x10000000;
    for (_, title, _, _, _, _, active, _) in rows {
        if title.is_empty() {
            continue;
        }
        for chord in active {
            if chord & !0x01ffffff == META && chord != META {
                hints.push((chord ^ META).to_string());
                hints.push(title.clone());
            }
        }
    }
}

fn desktop_hints(bus: &Connection) -> Vec<String> {
    let mut hints = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(100);
    for path in [
        "/component/kwin",
        "/component/plasmashell",
        "/component/org_kde_krunner_desktop",
    ] {
        let Some(timeout) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        let proxy = bus.with_proxy("org.kde.kglobalaccel", path, timeout);
        let rows: Result<(Vec<ShortcutInfo>,), _> =
            proxy.method_call("org.kde.kglobalaccel.Component", "allShortcutInfos", ());
        if let Ok((rows,)) = rows {
            collect_hints(rows, &mut hints);
        }
    }
    hints
}

#[test]
fn desktop_hints_only_use_active_meta_chords() {
    let mut hints = Vec::new();
    collect_hints(
        vec![(
            "overview".into(),
            "Overview".into(),
            "kwin".into(),
            "".into(),
            "".into(),
            "".into(),
            vec![
                0x10000057, 0x12000057, 0x14000057, 0x57, 0x10000000, 0x11000012,
            ],
            vec![0x10000045],
        )],
        &mut hints,
    );
    assert_eq!(hints, ["87", "Overview", "16777234", "Overview"]);
}

#[test]
#[ignore = "requires a Plasma session with a Meta shortcut"]
fn live_desktop_hints() {
    let hints = desktop_hints(&Connection::new_session().unwrap());
    assert!(!hints.is_empty());
    assert_eq!(hints.len() % 2, 0);
    assert!(
        hints
            .chunks_exact(2)
            .all(|pair| pair[0].parse::<u32>().is_ok() && !pair[1].is_empty())
    );
}

// A timeout at startup is not a lock transition. Wait for a definite
// answer without asking an idle desktop about its lock state forever.
#[derive(Default)]
struct LockProbe {
    attempts: usize,
    deadline: Option<Instant>,
}

impl LockProbe {
    fn start(
        &mut self,
        bus: &Connection,
        publish: &impl Fn(PanelUpdate),
        dock: &mut DockRequests,
    ) -> bool {
        *self = Self::default();
        let result = session_lock_state(bus);
        if result.as_ref().is_err_and(|error| {
            error.name() == Some("org.freedesktop.DBus.Error.ServiceUnknown")
        }) {
            // Desktops without a locker still cannot grant a static lease.
            publish(PanelUpdate::SessionLock(false));
            return false;
        }
        let active = result.ok().map(|(active,)| active);
        self.observe(active, Instant::now());
        *dock = DockRequests::for_session(active == Some(true) && !*GREETER && !panel_visible(bus));
        publish(PanelUpdate::SessionLock(active.unwrap_or(true)));
        active == Some(false)
    }

    fn observe(&mut self, active: Option<bool>, now: Instant) {
        if active.is_some() {
            *self = Self::default();
            return;
        }
        self.deadline = [120, 400, 1200]
            .get(self.attempts)
            .map(|&ms| now + Duration::from_millis(ms));
        self.attempts += 1;
    }
}

#[cfg(test)]
mod reclaim_tests {
    use super::*;

    #[test]
    fn idle_reclaim_is_one_shot_and_reopening_cancels_it() {
        let now = Instant::now();
        let later = now + Duration::from_secs(2);
        let mut reclaim = IdleReclaim::default();
        reclaim.update(false, now);
        assert_eq!(reclaim.deadline, None);
        reclaim.update(true, now);
        reclaim.update(false, now);
        assert!(!reclaim.take_due(now, false));
        reclaim.update(true, later);
        assert!(!reclaim.take_due(later, false));
        reclaim.update(false, later);
        let due = later + Duration::from_secs(2);
        reclaim.update(false, due);
        assert!(reclaim.take_due(due, false));
        assert!(!reclaim.take_due(due, false));
        reclaim.update(true, due);
        reclaim.update(false, due);
        assert!(reclaim.take_due(due, true));
        assert_eq!(reclaim.deadline, None);
    }
}

#[cfg(test)]
mod lock_probe_tests {
    use super::*;

    #[test]
    fn unknown_lock_has_a_bounded_retry_budget() {
        let mut probe = LockProbe::default();
        let mut now = Instant::now();
        for delay in [120, 400, 1200] {
            probe.observe(None, now);
            now += Duration::from_millis(delay);
            assert_eq!(probe.deadline, Some(now));
        }
        probe.observe(None, now);
        assert!(probe.deadline.is_none());
    }

    #[test]
    fn either_confirmed_state_cancels_pending_checks() {
        for active in [true, false] {
            let mut probe = LockProbe::default();
            let now = Instant::now();
            probe.observe(None, now);
            assert!(probe.deadline.is_some());
            probe.observe(Some(active), now);
            assert!(probe.deadline.is_none());
            assert_eq!(probe.attempts, 0);
        }
    }
}

fn desktop_unlocked(bus: &Connection) -> bool {
    match session_lock_state(bus) {
        Ok((active,)) => !active,
        Err(error) => error.name() == Some("org.freedesktop.DBus.Error.ServiceUnknown"),
    }
}

fn session_lock_state(bus: &Connection) -> Result<(bool,), dbus::Error> {
    if *GREETER {
        return Ok((true,));
    }
    let lock = bus.with_proxy(SCREEN_LOCK, "/ScreenSaver", TIMEOUT);
    lock.method_call(SCREEN_LOCK, "GetActive", ())
}

fn read_clipboard(
    bus: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    request: u32,
    editor: TextEditor,
    pins: Vec<String>,
) -> Option<ClipboardSnapshot> {
    let eligible = || clipboard_eligible(bus, input, physical, editor);
    if !eligible() {
        return None;
    }
    let history = clipboard::history(bus);
    let available = history.is_some();
    let history = history.unwrap_or_default();
    eligible().then_some(ClipboardSnapshot {
        offer: None,
        request,
        revision: 0,
        editor,
        available,
        history: history.text,
        images: history.images,
        pins: clipboard::saved_pins(pins),
    })
}

fn clipboard_eligible(
    bus: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    editor: TextEditor,
) -> bool {
    !physical.load(Ordering::Acquire)
        && input.upgrade().is_some_and(|input| {
            input
                .lock()
                .is_ok_and(|input| input.text_editor() == Some(editor))
        })
        && matches!(session_lock_state(bus), Ok((false,)))
}

fn paste_clipboard(
    bus: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    snapshot: ClipboardSnapshot,
    row: u32,
) {
    if let Some(text) = snapshot.entries().nth(row as usize)
        && matches!(session_lock_state(bus), Ok((false,)))
        && let Some(input) = input.upgrade()
        && let Ok(input) = input.lock()
        && !physical.load(Ordering::Acquire)
        && input.text_editor() == Some(snapshot.editor)
        && input
            .commit_text(snapshot.editor.focus, text)
            .is_ok_and(|sent| sent)
    {
        let _ = input.flush();
    }
}

fn commit_glide(
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    request: u32,
    editor: TextEditor,
    words: Vec<String>,
) -> Option<GlideResult> {
    let mut words = words.into_iter();
    let committed = words.next()? + " ";
    let input = input.upgrade()?;
    let input = input.lock().ok()?;
    if physical.load(Ordering::Acquire) || input.glide_editor() != Some(editor) {
        return None;
    }
    let surrounding = input.editor_state()?.surrounding;
    let prefix = surrounding.and_then(|text| text.word_before_cursor(1));
    let length = prefix.map_or(0, |word| word.encode_utf16().count() as i32);
    let focus = editor.focus;
    if !input
        .edit_text(focus, &committed, "", -length, length)
        .ok()?
    {
        return None;
    }
    input.flush().ok()?;
    let text = surrounding?;
    let insertion = text.cursor().min(text.anchor());
    let cursor = (insertion - length).checked_add(committed.encode_utf16().count() as i32)?;
    Some(GlideResult {
        request,
        focus,
        committed,
        cursor,
        alternatives: words.collect(),
    })
}

fn choose_glide(
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    result: GlideResult,
    index: usize,
) {
    if let Some(word) = result.alternatives.get(index)
        && let Some(input) = input.upgrade()
        && let Ok(input) = input.lock()
        && !physical.load(Ordering::Acquire)
        && input
            .glide_editor()
            .is_some_and(|editor| editor.focus == result.focus)
        && input
            .editor_state()
            .and_then(|editor| editor.surrounding)
            .is_some_and(|text| text.ends_at_cursor(&result.committed, result.cursor))
    {
        let length = result.committed.encode_utf16().count() as i32;
        let replacement = word.to_owned() + " ";
        if matches!(
            input.edit_text(result.focus, &replacement, "", -length, length),
            Ok(true)
        ) {
            let _ = input.flush();
        }
    }
}

fn revoke_desktop_input(input: &Weak<Mutex<KWinInput>>) {
    if let Some(input) = input.upgrade()
        && let Ok(mut input) = input.lock()
    {
        input.disable_desktop_input();
    }
}

fn gamepad_eligible(
    connection: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    floating: &AtomicBool,
) -> bool {
    if physical.load(Ordering::Acquire) {
        return false;
    }
    let floating = floating.load(Ordering::Acquire);
    let has_editor = input.upgrade().is_some_and(|input| {
        input.lock().is_ok_and(|input| {
            input.editor_state().is_some() && (!floating || !input.has_pc_keyboard())
        })
    });
    has_editor
        && (floating || panel_visible(connection))
        && matches!(session_lock_state(connection), Ok((false,)))
}

fn panel_visible(bus: &Connection) -> bool {
    matches!(
        bus.with_proxy(SERVICE, PATH, TIMEOUT)
            .get(INTERFACE, "visible"),
        Ok(true)
    )
}

fn clear_voice(process: &mut Option<voice::Process>, publish: &impl Fn(PanelUpdate)) {
    if process.take().is_some() {
        publish(PanelUpdate::Voice(VoiceStatus::Idle));
    }
}

fn voice_editor(input: &Weak<Mutex<KWinInput>>, physical: &AtomicBool, editor: TextEditor) -> bool {
    !physical.load(Ordering::Acquire)
        && input.upgrade().is_some_and(|input| {
            input
                .lock()
                .is_ok_and(|input| input.glide_editor() == Some(editor) && !input.has_pc_keyboard())
        })
}

fn voice_allowed(
    bus: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    floating: &AtomicBool,
    editor: TextEditor,
) -> bool {
    voice_editor(input, physical, editor)
        && (floating.load(Ordering::Acquire) || panel_visible(bus))
        && matches!(session_lock_state(bus), Ok((false,)))
}

fn commit_voice(input: &Weak<Mutex<KWinInput>>, editor: TextEditor, transcript: &str) {
    if let Some(input) = input.upgrade()
        && let Ok(input) = input.lock()
        && input.glide_editor() == Some(editor)
    {
        let needs_space = input
            .editor_state()
            .and_then(|view| view.surrounding)
            .is_some_and(|text| {
                text.word_before_cursor(1).is_some() && text.cursor() == text.anchor()
            });
        let mut sentence = String::with_capacity(transcript.len() + 2);
        if needs_space {
            sentence.push(' ');
        }
        sentence.push_str(transcript);
        sentence.push(' ');
        if matches!(input.commit_text(editor.focus, &sentence), Ok(true)) {
            let _ = input.flush();
        }
    }
}

fn mirror_eligible(input: &KWinInput, physical: &AtomicBool, floating: &AtomicBool) -> bool {
    !physical.load(Ordering::Acquire)
        && !floating.load(Ordering::Acquire)
        && input.is_mirrored()
        && input.editor_state().is_some()
}

fn sync_mirror_touchpad(
    bus: &Connection,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    floating: &AtomicBool,
) -> bool {
    let Some(input) = input.upgrade() else {
        return false;
    };
    let enabled = input
        .lock()
        .is_ok_and(|input| mirror_eligible(&input, physical, floating))
        && panel_visible(bus)
        && desktop_unlocked(bus);
    input.lock().is_ok_and(|mut input| {
        let enabled = enabled && mirror_eligible(&input, physical, floating);
        input.set_mirror_touchpad(enabled)
    })
}

struct Ready {
    requests: bool,
    bus: bool,
    devices: bool,
    gamepad: bool,
    session: bool,
    voice: bool,
    voice_session: bool,
    memory_pressure: bool,
    static_events: StaticEvents,
}

fn wait(
    reader: &UnixStream,
    bus: Option<&Connection>,
    devices: Option<&KeyboardMonitor>,
    gamepads: &Gamepads,
    voice: Option<&voice::Process>,
    static_session: Option<&StaticSession>,
    pressure: Option<&std::fs::File>,
    lock_retry: Option<Instant>,
) -> io::Result<Ready> {
    // The poll array is dropped before the borrowed connection can be replaced.
    let bus_fd = bus.map(|bus| unsafe { BorrowedFd::borrow_raw(bus.channel().watch().fd) });
    let mut sockets = [
        PollFd::new(reader, PollFlags::IN),
        bus_fd.map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |fd| PollFd::from_borrowed_fd(fd, PollFlags::IN),
        ),
        devices.map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |devices| PollFd::new(&devices.socket, PollFlags::IN),
        ),
        gamepads.device().map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |driver| PollFd::new(driver, PollFlags::IN),
        ),
        gamepads.session().map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |session| PollFd::new(session, PollFlags::IN),
        ),
        voice.map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |process| PollFd::new(process, PollFlags::IN),
        ),
        voice.map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |process| PollFd::new(&process.session, PollFlags::IN),
        ),
        optional_watch(reader, static_session.and_then(StaticSession::session_fd)),
        optional_watch(reader, static_session.and_then(StaticSession::motion_fd)),
        pressure.map_or_else(
            || PollFd::new(reader, PollFlags::empty()),
            |file| PollFd::new(file, PollFlags::PRI),
        ),
    ];
    let deadline = [
        lock_retry,
        voice.map(|process| process.deadline),
        static_session.and_then(StaticSession::deadline),
    ]
    .into_iter()
    .flatten()
    .min();
    poll_retry(&mut sockets, deadline)?;
    Ok(Ready {
        requests: !sockets[0].revents().is_empty(),
        bus: bus.is_some() && !sockets[1].revents().is_empty(),
        devices: devices.is_some() && !sockets[2].revents().is_empty(),
        gamepad: gamepads.device().is_some() && !sockets[3].revents().is_empty(),
        session: gamepads.session().is_some() && !sockets[4].revents().is_empty(),
        voice: voice.is_some() && !sockets[5].revents().is_empty(),
        voice_session: voice.is_some() && !sockets[6].revents().is_empty(),
        memory_pressure: pressure.is_some() && !sockets[9].revents().is_empty(),
        static_events: StaticEvents {
            session: !sockets[7].revents().is_empty(),
            motion: !sockets[8].revents().is_empty(),
        },
    })
}

fn optional_watch<'a>(reader: &'a UnixStream, fd: Option<BorrowedFd<'a>>) -> PollFd<'a> {
    fd.map_or_else(
        || PollFd::new(reader, PollFlags::empty()),
        |fd| PollFd::from_borrowed_fd(fd, PollFlags::IN),
    )
}

fn poll_retry(sockets: &mut [PollFd<'_>], deadline: Option<Instant>) -> io::Result<()> {
    loop {
        let timeout = deadline.map(|deadline| {
            let duration = deadline.saturating_duration_since(Instant::now());
            Timespec {
                tv_sec: duration.as_secs() as _,
                tv_nsec: duration.subsec_nanos() as _,
            }
        });
        match poll(sockets, timeout.as_ref()) {
            Err(rustix::io::Errno::INTR) => continue,
            result => return result.map(|_| ()).map_err(Into::into),
        }
    }
}

fn layouts_proxy(bus: &Connection) -> Proxy<'_, &Connection> {
    bus.with_proxy(LAYOUT_SERVICE, LAYOUT_PATH, TIMEOUT)
}

fn refresh_layouts(
    bus: &Connection,
    locales: &mut Vec<Option<&'static str>>,
    publish: &impl Fn(u32, Option<&'static str>),
) {
    let proxy = layouts_proxy(bus);
    *locales = proxy
        .method_call::<(Vec<LayoutNames>,), _, _, _>(LAYOUT_INTERFACE, "getLayoutsList", ())
        .map(|(groups,)| plasma_locales(&groups))
        .unwrap_or_default();
    if let Ok((index,)) = proxy.method_call::<(u32,), _, _, _>(LAYOUT_INTERFACE, "getLayout", ()) {
        publish(index, locales.get(index as usize).copied().flatten());
    }
}

// A desktop dismissal belongs to one activation. The locker can create a
// new context without a tap during authentication, so let KWin reopen it.
enum Dismissal {
    Editor(FocusToken),
    LockScreen,
}

#[derive(Default)]
struct DockRequests {
    dismissed: Option<Dismissal>,
    recovered: Option<FocusToken>,
}

impl DockRequests {
    // The locker focuses its password editor before the first touch. As after a
    // manual dismissal, only KWin showing the dock may enable automatic repairs.
    fn for_session(locked: bool) -> Self {
        Self {
            dismissed: locked.then_some(Dismissal::LockScreen),
            recovered: None,
        }
    }

    fn blocks(&self, focus: FocusToken) -> bool {
        match self.dismissed {
            Some(Dismissal::Editor(previous)) => previous == focus,
            Some(Dismissal::LockScreen) => true,
            None => false,
        }
    }
}

#[test]
fn dismissal_expires_on_new_desktop_focus_but_not_lock_recovery() {
    let mut input = crate::input::InputContext::default();
    let first = input.activate();
    let mut dock = DockRequests::default();
    assert!(DockRequests::for_session(true).blocks(first));
    assert!(!DockRequests::for_session(false).blocks(first));
    dock.dismissed = Some(Dismissal::Editor(first));
    input.set_serial(first, 2);
    assert!(dock.blocks(first));
    input.deactivate(first);
    let next = input.activate();
    assert!(!dock.blocks(next));
    dock.dismissed = Some(Dismissal::LockScreen);
    assert!(dock.blocks(input.activate()));
    dock.dismissed = None;
    assert!(!dock.blocks(next));
}

fn dispatch_messages(
    bus: &Connection,
    locales: &mut Vec<Option<&'static str>>,
    input: &Weak<Mutex<KWinInput>>,
    dock_requests: &mut DockRequests,
    expiry: &mut clipboard::Expiry,
    publish: &impl Fn(PanelUpdate),
    mut request_static: impl FnMut() -> bool,
) -> (bool, Option<bool>, bool) {
    let mut refresh = false;
    let mut refresh_mirror = false;
    let mut session_locked = None;
    let mut activation_changed = false;
    let mut index = None;
    while let Some(signal) = bus.channel().pop_message() {
        expiry.observe(&signal);
        if let Some(interface) = signal.interface() {
            if interface == "org.kde.PlasmaShell"
                && signal.msg_type() == dbus::MessageType::Signal
                && signal.member().is_some_and(|m| m == "wallpaperChanged")
                && matches!(signal.read1::<u32>(), Ok(0))
            {
                publish(PanelUpdate::WallpaperChanged);
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal.member().is_some_and(|member| member == "RequestStatic")
            {
                // This requests the same invitation as the keyboard menu.
                // The actual lease still requires a fresh admission and confirmation.
                let accepted = signal.iter_init().arg_type() == dbus::arg::ArgType::Invalid
                    && !*GREETER && session_locked != Some(true)
                    && input.upgrade().is_some_and(|input| input.lock().is_ok_and(|state| {
                        state.active_output("DSI-1") && state.active_output("DP-1")
                    }))
                    && matches!(session_lock_state(bus), Ok((false,)))
                    && request_static();
                let _ = bus.channel().send(signal.method_return().append1(accepted));
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal
                    .member()
                    .is_some_and(|member| member == "LockClearance")
            {
                if let Ok((height, clearance)) = signal.read2::<i32, i32>()
                    && (200..=32768).contains(&height)
                    && (72..height).contains(&clearance)
                    && signal.sender().is_some_and(|sender| {
                        let daemon = bus.with_proxy(
                            "org.freedesktop.DBus",
                            "/org/freedesktop/DBus",
                            TIMEOUT,
                        );
                        let owner: Result<(String,), _> =
                            daemon.method_call("org.freedesktop.DBus", "GetNameOwner", (SERVICE,));
                        owner.is_ok_and(|(name,)| sender == name.as_str())
                    })
                {
                    publish(PanelUpdate::LockClearance(height, clearance));
                }
                if !signal.get_no_reply() {
                    let _ = bus.channel().send(signal.method_return());
                }
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal.member().is_some_and(|member| member == "WorkArea")
            {
                if let Ok((width, height)) = signal.read2::<i32, i32>()
                    && (160..=32768).contains(&width)
                    && (100..=32768).contains(&height)
                {
                    publish(PanelUpdate::WorkArea(width, height));
                }
                if !signal.get_no_reply() {
                    let _ = bus.channel().send(signal.method_return());
                }
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal
                    .member()
                    .is_some_and(|member| member == "ReloadPreferences")
            {
                publish(PanelUpdate::UkePreferencesChanged);
                let _ = bus.channel().send(signal.method_return());
                continue;
            }
            if signal.msg_type() == dbus::MessageType::Signal
                && interface == PLASMA_CONFIG
                && signal
                    .path()
                    .is_some_and(|path| path == PLASMA_KEYBOARD_CONFIG)
                && signal
                    .member()
                    .is_some_and(|member| member == "ConfigChanged")
            {
                publish(PanelUpdate::PlasmaPreferencesChanged);
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal
                    .member()
                    .is_some_and(|member| member == "ToggleFloating")
            {
                if desktop_unlocked(bus) {
                    publish(PanelUpdate::ToggleFloating);
                }
                let _ = bus.channel().send(signal.method_return());
                continue;
            }
            if interface == CONTROL_INTERFACE
                && signal.msg_type() == dbus::MessageType::MethodCall
                && signal.path().is_some_and(|path| path == CONTROL_PATH)
                && signal
                    .member()
                    .is_some_and(|member| member == "ToggleDesktop")
            {
                if desktop_unlocked(bus) {
                    publish(PanelUpdate::ToggleDesktop);
                }
                let _ = bus.channel().send(signal.method_return());
                continue;
            }
            if signal.msg_type() == dbus::MessageType::Signal
                && !*GREETER
                && interface == SCREEN_LOCK
                && signal
                    .member()
                    .is_some_and(|member| member == "ActiveChanged")
                && let Ok(locked) = signal.read1::<bool>()
            {
                publish(PanelUpdate::SessionLock(locked));
                session_locked = Some(locked);
                *dock_requests = DockRequests::for_session(locked);
                if locked {
                    revoke_desktop_input(input);
                }
                refresh_mirror = true;
            }
            if signal.msg_type() == dbus::MessageType::Signal
                && interface == INTERFACE
                && signal.path().is_some_and(|path| path == PATH)
                && let Some(member) = signal.member()
            {
                if member == "visibleChanged" {
                    let visible = panel_visible(bus);
                    dock_requests.recovered = None;
                    if visible {
                        dock_requests.dismissed = None;
                    }
                    publish(PanelUpdate::DockVisibility(visible));
                    refresh_mirror = true;
                } else if member == "modeChanged" {
                    refresh_mirror = true;
                    activation_changed = true;
                } else if member == "activeChanged"
                    || member == "activeClientSupportsTextInputChanged"
                {
                    activation_changed = true;
                }
            }
        }
        match signal_member(&signal).as_deref() {
            Some("layoutChanged") => index = signal.read1::<u32>().ok(),
            Some("layoutListChanged" | "NameOwnerChanged") => refresh = true,
            _ => (),
        }
    }
    let publish = |group, locale| update_layout(input, publish, group, locale);
    if refresh {
        refresh_layouts(bus, locales, &publish);
    } else if let Some(index) = index {
        publish(index, locales.get(index as usize).copied().flatten());
    }
    (refresh_mirror, session_locked, activation_changed)
}

fn signal_member(signal: &Message) -> Option<String> {
    let interface = signal.interface()?;
    if (interface == LAYOUT_INTERFACE && signal.path()? == LAYOUT_PATH)
        || (interface == "org.freedesktop.DBus"
            && signal.read1::<String>().ok()?.as_str() == LAYOUT_SERVICE)
    {
        signal.member().map(|member| member.to_string())
    } else {
        None
    }
}

fn update_layout(
    input: &Weak<Mutex<KWinInput>>,
    publish: &impl Fn(PanelUpdate),
    group: u32,
    locale: Option<&'static str>,
) {
    if let Some(input) = input.upgrade()
        && let Ok(mut input) = input.lock()
    {
        input.set_desktop_group(group);
    }
    publish(PanelUpdate::KeymapGroupChanged);
    if let Some(locale) = locale {
        publish(PanelUpdate::Locale(locale));
    }
}

fn select_layout(bus: &Connection, locales: &[Option<&'static str>], locale: &str) {
    let mut matching = locales.iter().enumerate().filter_map(|(index, group)| {
        (group.as_ref().copied() == Some(locale)).then_some(index as u32)
    });
    if let Some(index) = matching.next()
        && matching.next().is_none()
    {
        let _ = layouts_proxy(bus).method_call::<(bool,), _, _, _>(
            LAYOUT_INTERFACE,
            "setLayout",
            (index,),
        );
    }
}

// A focused field with a hidden panel can be the intended state, e.g.
// mouse focus in touch-only mode. Check KWin both before scheduling a
// repair and after the delay, since the last input device can change.
fn can_recover_lock_dock(proxy: &Proxy<'_, &Connection>) -> bool {
    let Ok(properties) = proxy.get_all(INTERFACE) else {
        return false;
    };
    matches!(prop_cast::<i32>(&properties, "mode"), Some(1 | 2))
        && prop_cast::<bool>(&properties, "active") == Some(&true)
        && prop_cast::<bool>(&properties, "visible") == Some(&false)
        && prop_cast::<bool>(&properties, "activeClientSupportsTextInput") == Some(&true)
        && matches!(
            proxy.method_call::<(bool,), _, _, _>(INTERFACE, "willShowOnActive", ()),
            Ok((true,))
        )
}

fn send_request(
    proxy: &Proxy<'_, &Connection>,
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    floating: &AtomicBool,
    request: PanelRequest,
    dock: &mut DockRequests,
) -> Result<(), dbus::Error> {
    // Apply the same rule to queued requests and D-Bus activation retries.
    match &request {
        PanelRequest::Open(focus) | PanelRequest::OpenDock(focus) | PanelRequest::OpenTools(focus)
            if dock.blocks(*focus) => return Ok(()),
        _ => (),
    }
    let current = match &request {
        PanelRequest::Refresh(focus) => is_current(input, *focus, false),
        PanelRequest::Open(focus)
        | PanelRequest::OpenDock(focus)
        | PanelRequest::DismissDock(focus) => {
            !floating.load(Ordering::Acquire)
                && !physical.load(Ordering::Acquire)
                && is_current(input, *focus, true)
        }
        PanelRequest::OpenTools(focus) => tools_are_current(input, physical, *focus),
        _ => false,
    };
    if !current {
        return Ok(());
    }
    let properties = proxy.get_all(INTERFACE)?;
    if prop_cast::<bool>(&properties, "active") != Some(&true) {
        return Ok(());
    }

    match request {
        // KWin's initial bind can activate an existing editor without a serial.
        PanelRequest::Refresh(focus) if is_current(input, focus, false) => {
            proxy.set(INTERFACE, "active", true)
        }
        PanelRequest::DismissDock(focus)
            if !floating.load(Ordering::Acquire)
                && !physical.load(Ordering::Acquire)
                && is_current(input, focus, true) =>
        {
            // A stale focus or a failed D-Bus call must not suppress recovery.
            let dismissal = if desktop_unlocked(proxy.connection) {
                Dismissal::Editor(focus)
            } else {
                Dismissal::LockScreen
            };
            if !is_current(input, focus, true) {
                return Ok(());
            }
            proxy.set(INTERFACE, "active", false)?;
            dock.dismissed = Some(dismissal);
            dock.recovered = None;
            Ok(())
        }
        PanelRequest::Open(focus)
            if prop_cast::<bool>(&properties, "visible") == Some(&false)
                && prop_cast::<bool>(&properties, "activeClientSupportsTextInput")
                    == Some(&true) =>
        {
            // A text-input-v2 client can request the panel before enabling its
            // editor. Once the context is usable, respect KWin's input policy.
            let (allowed,): (bool,) = proxy.method_call(INTERFACE, "willShowOnActive", ())?;
            let mirrored_focus = || {
                input.upgrade().is_some_and(|input| {
                    input.lock().is_ok_and(|input| {
                        input.current_focus() == Some(focus)
                            && mirror_eligible(&input, physical, floating)
                    })
                })
            };
            let mirror_override = !allowed
                && prop_cast::<i32>(&properties, "mode") == Some(&1)
                && mirrored_focus()
                && desktop_unlocked(proxy.connection);
            if (allowed || (mirror_override && mirrored_focus()))
                && !floating.load(Ordering::Acquire)
                && !physical.load(Ordering::Acquire)
                && is_current(input, focus, true)
            {
                let () = proxy.method_call(INTERFACE, "forceActivate", ())?;
            }
            Ok(())
        }
        PanelRequest::OpenDock(focus)
            if !floating.load(Ordering::Acquire)
                && !physical.load(Ordering::Acquire)
                && prop_cast::<bool>(&properties, "activeClientSupportsTextInput")
                    == Some(&true)
                && is_current(input, focus, true) =>
        {
            proxy.method_call(INTERFACE, "forceActivate", ())
        }
        PanelRequest::OpenTools(focus)
            if prop_cast::<bool>(&properties, "visible") == Some(&false)
                && prop_cast::<bool>(&properties, "activeClientSupportsTextInput")
                    == Some(&true)
                && tools_are_current(input, physical, focus) =>
        {
            let (allowed,): (bool,) = proxy.method_call(INTERFACE, "willShowOnActive", ())?;
            if allowed && tools_are_current(input, physical, focus) {
                let () = proxy.method_call(INTERFACE, "forceActivate", ())?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn tools_are_current(
    input: &Weak<Mutex<KWinInput>>,
    physical: &AtomicBool,
    focus: FocusToken,
) -> bool {
    physical.load(Ordering::Acquire)
        && input.upgrade().is_some_and(|input| {
            input
                .lock()
                .is_ok_and(|input| current_text_editor(&input, focus))
        })
}

fn current_text_editor(input: &KWinInput, focus: FocusToken) -> bool {
    input
        .text_editor()
        .is_some_and(|editor| editor.focus == focus)
}

fn is_current(input: &Weak<Mutex<KWinInput>>, focus: FocusToken, ready: bool) -> bool {
    input.upgrade().is_some_and(|input| {
        input.lock().is_ok_and(|input| {
            input.current_focus() == Some(focus) && input.editor_state().is_some() == ready
        })
    })
}
