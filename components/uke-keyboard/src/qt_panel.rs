use crate::static_laptop::panel as dedicated;
use std::error::Error;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QGuiApplication, QList, QMargins, QQmlApplicationEngine, QString, QUrl, QVariant,
};
use wayland_client::backend::{Backend, ObjectId};
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};

use crate::desktop_input::DesktopInputMode;
use crate::gamepad::GamepadEvent;
use crate::gestures::{Contact, MAX_CONTACTS};
use crate::input::FocusToken;
use crate::kwin_dbus::{self, ClipboardAction, PanelRequest, PanelUpdate};
use crate::presentation::{FocusedField, GREETER};
use crate::wayland::KWinInput;

#[repr(transparent)]
#[doc(hidden)]
pub struct ItemFlag(i32);
unsafe impl cxx::ExternType for ItemFlag {
    type Id = cxx::type_id!("QQuickItem::Flag");
    type Kind = cxx::kind::Trivial;
}

#[repr(transparent)]
struct InputMethodQuery(u32);
unsafe impl cxx::ExternType for InputMethodQuery {
    type Id = cxx::type_id!("Qt::InputMethodQuery");
    type Kind = cxx::kind::Trivial;
}

#[repr(transparent)]
struct InputMethodQueries(u32);
unsafe impl cxx::ExternType for InputMethodQueries {
    type Id = cxx::type_id!("Qt::InputMethodQueries");
    type Kind = cxx::kind::Trivial;
}

#[repr(transparent)]
struct FocusReason(i32);
unsafe impl cxx::ExternType for FocusReason {
    type Id = cxx::type_id!("Qt::FocusReason");
    type Kind = cxx::kind::Trivial;
}

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("QtCore/QThread");
        include!("QtGui/QGuiApplication");
        include!("QtGui/QIcon");
        type QIcon;
        #[Self = "QIcon"]
        #[rust_name = "has_theme_icon"]
        fn hasThemeIcon(name: &QString) -> bool;
        include!("QtGui/QInputMethod");
        include!("QtGui/QInputMethodEvent");
        include!("QtGui/QKeyEvent");
        include!("QtGui/QScreen");
        include!("QtGui/QWindow");
        include!("qpa/qplatformnativeinterface.h");
        include!("qpa/qwindowsysteminterface.h");
        include!("qt_screen.h");
        include!("qt_clipboard.h");
        #[namespace = "uke"]
        fn clipboardImageIds(path: &QString, statement: &QString) -> QStringList;
        include!("qt_key_contact.h");
        #[namespace = "uke"]
        fn configureKeyRendering(raster: bool);
        #[namespace = "uke"]
        unsafe fn watchKeyContacts(item: *mut QQuickItem, fitted: bool);
        include!("qt_lease.h");
        #[namespace = "uke"]
        type PanelScene;
        #[namespace = "uke"]
        fn panelWallpaper(path: QString, dark: bool) -> QString;
        #[namespace = "uke"]
        unsafe fn newPanelScene(item: *mut QQuickItem) -> UniquePtr<PanelScene>;
        #[namespace = "uke"]
        fn probePanelTargets(first: i32, second: i32, pitch: i32) -> bool;
        fn importTargets(self: Pin<&mut PanelScene>, a: i32, pitch_a: i32, b: i32, pitch_b: i32) -> bool;
        fn drawShared(self: Pin<&mut PanelScene>, slot: u32) -> bool;
        unsafe fn draw(self: Pin<&mut PanelScene>, dst: *mut u8, pitch: i32) -> bool;
        fn contacts(self: Pin<&mut PanelScene>, data: &QByteArray);
        include!("cxx-qt-lib/common.h");
        include!("cxx-qt-lib/qbytearray.h");
        include!("cxx-qt-lib/qlist.h");
        include!("cxx-qt-lib/qmargins.h");
        include!("cxx-qt-lib/qstring.h");
        include!("cxx-qt-lib/qstringlist.h");
        include!("cxx-qt-lib/qvariant.h");

        type QByteArray = cxx_qt_lib::QByteArray;
        type QMargins = cxx_qt_lib::QMargins;
        #[namespace = "rust::cxxqtlib1"]
        type c_void = cxx_qt_lib::c_void;
        type QGuiApplication;
        type QString = cxx_qt_lib::QString;
        type QStringList = cxx_qt_lib::QStringList;
        type QVariant = cxx_qt_lib::QVariant;
        type QPlatformNativeInterface;
        type QInputMethod;
        type QInputMethodEvent;
        type QKeyEvent;
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
        type QScreen;
        type QThread;
        type QWindow;
        type QWindowSystemInterface;
        #[namespace = "QQuickItem"]
        #[cxx_name = "Flag"]
        type ItemFlag = super::ItemFlag;
        #[namespace = "Qt"]
        type InputMethodQuery = super::InputMethodQuery;
        #[namespace = "Qt"]
        type InputMethodQueries = super::InputMethodQueries;
        #[namespace = "Qt"]
        type FocusReason = super::FocusReason;

        #[Self = "QGuiApplication"]
        #[rust_name = "platform_native_interface"]
        fn platformNativeInterface() -> *mut QPlatformNativeInterface;

        #[Self = "QGuiApplication"]
        #[rust_name = "platform_name"]
        fn platformName() -> QString;

        #[Self = "QGuiApplication"]
        #[rust_name = "input_method"]
        fn inputMethod() -> *mut QInputMethod;

        #[Self = "QGuiApplication"]
        #[rust_name = "set_quit_on_last_window_closed"]
        fn setQuitOnLastWindowClosed(quit: bool);

        #[Self = "QWindowSystemInterface"]
        #[rust_name = "activate_local_window"]
        unsafe fn handleFocusWindowChanged(window: *mut QWindow, reason: FocusReason);

        #[Self = "QAbstractEventDispatcher"]
        #[rust_name = "event_dispatcher"]
        unsafe fn instance(thread: *mut QThread) -> *mut QAbstractEventDispatcher;

        fn create(self: Pin<&mut QWindow>);
        fn destroy(self: Pin<&mut QWindow>);
        fn screen(self: &QWindow) -> *mut QScreen;
        #[namespace = "uke"]
        #[rust_name = "key_input_scale"]
        fn keyInputScale(window: &QWindow) -> f64;
        #[namespace = "uke"]
        #[rust_name = "release_hidden_resources"]
        unsafe fn releaseHiddenResources(window: *mut QWindow);
        #[namespace = "uke"]
        #[rust_name = "borrowed_window_screen"]
        unsafe fn borrowedWindowScreen(window: *const QWindow) -> *mut QScreen;
        #[namespace = "uke"]
        #[rust_name = "assign_named_screen"]
        unsafe fn assignNamedScreen(window: *mut QWindow, name: &QString) -> *mut QScreen;
        fn update(self: Pin<&mut QInputMethod>, queries: InputMethodQueries);
        fn show(self: Pin<&mut QInputMethod>);
        fn hide(self: Pin<&mut QInputMethod>);
        #[rust_name = "commit_string"]
        fn commitString(self: &QInputMethodEvent) -> &QString;
        #[rust_name = "preedit_string"]
        fn preeditString(self: &QInputMethodEvent) -> &QString;
        #[rust_name = "replacement_start"]
        fn replacementStart(self: &QInputMethodEvent) -> i32;
        #[rust_name = "replacement_length"]
        fn replacementLength(self: &QInputMethodEvent) -> i32;
        fn key(self: &QKeyEvent) -> i32;
        fn text(self: &QKeyEvent) -> QString;
        unsafe fn nativeResourceForIntegration(
            self: Pin<&mut QPlatformNativeInterface>,
            name: &QByteArray,
        ) -> *mut c_void;
        unsafe fn nativeResourceForWindow(
            self: Pin<&mut QPlatformNativeInterface>,
            name: &QByteArray,
            window: *mut QWindow,
        ) -> *mut c_void;
        unsafe fn nativeResourceForScreen(
            self: Pin<&mut QPlatformNativeInterface>,
            name: &QByteArray,
            screen: *mut QScreen,
        ) -> *mut c_void;
    }

    unsafe extern "C++Qt" {
        include!("QtCore/QAbstractEventDispatcher");
        include!("QtQuick/QQuickItem");

        #[qobject]
        type QQuickItem;

        #[qobject]
        type QAbstractEventDispatcher;

        // Qt emits this signal. Rust only installs a listener.
        #[qsignal]
        #[rust_name = "about_to_block"]
        pub(self) fn aboutToBlock(self: Pin<&mut QAbstractEventDispatcher>);
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        type NativePanel = super::NativePanelRust;

        #[qinvokable]
        unsafe fn attach(
            self: Pin<&mut NativePanel>,
            window: *mut QWindow,
            has_editor: bool,
        ) -> bool;

        #[qinvokable]
        #[cxx_name = "setBackgroundBlur"]
        unsafe fn set_background_blur(
            self: &NativePanel,
            window: *mut QWindow,
            width: i32,
            height: i32,
            radius: i32,
        ) -> bool;

        #[qinvokable]
        #[cxx_name = "hasThemeIcon"]
        fn has_theme_icon(self: &NativePanel, name: &QString) -> bool;

        #[qsignal]
        #[cxx_name = "terminalContextChanged"]
        fn terminal_context_changed(self: Pin<&mut NativePanel>, terminal: bool);

        #[qsignal]
        #[cxx_name = "blurCapabilityChanged"]
        fn blur_capability_changed(self: Pin<&mut NativePanel>, available: bool);

        #[qinvokable]
        #[cxx_name = "bindEditor"]
        unsafe fn bind_editor(
            self: &NativePanel,
            window: *mut QWindow,
            editor: *mut InputTarget,
        ) -> bool;

        #[qinvokable]
        #[cxx_name = "beginKey"]
        fn begin_key(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "cancelKey"]
        fn cancel_key(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "beginShiftDrag"]
        fn begin_shift_drag(self: Pin<&mut NativePanel>) -> bool;

        #[qinvokable]
        #[cxx_name = "finishShiftDrag"]
        fn finish_shift_drag(self: Pin<&mut NativePanel>, text: &QString);

        #[qinvokable]
        #[cxx_name = "beginErase"]
        fn begin_erase(self: Pin<&mut NativePanel>) -> bool;

        #[qinvokable]
        #[cxx_name = "previewErase"]
        fn preview_erase(self: &NativePanel, steps: u32) -> QString;

        #[qinvokable]
        #[cxx_name = "refreshErase"]
        fn refresh_erase(self: &NativePanel) -> bool;

        #[qinvokable]
        #[cxx_name = "finishErase"]
        fn finish_erase(self: Pin<&mut NativePanel>, steps: u32, preview: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "cancelErase"]
        fn cancel_erase(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "beginShortcut"]
        fn begin_shortcut(self: Pin<&mut NativePanel>) -> bool;

        #[qinvokable]
        #[cxx_name = "sendShortcut"]
        fn send_shortcut(
            self: Pin<&mut NativePanel>,
            key: i32,
            label: &QString,
            control: bool,
            alt: bool,
        ) -> bool;

        #[qinvokable]
        #[cxx_name = "cancelShortcut"]
        fn cancel_shortcut(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "navigateEditor"]
        fn navigate_editor(self: &NativePanel, key: i32, count: u32) -> bool;

        #[qinvokable]
        fn vibrate(self: &NativePanel, milliseconds: u32);

        #[qinvokable]
        #[cxx_name = "setKeyboardNavigation"]
        fn set_keyboard_navigation(self: &NativePanel, enabled: bool, select: bool);

        #[qsignal]
        #[cxx_name = "navigationKey"]
        fn navigation_key(self: Pin<&mut NativePanel>, key: i32, pressed: bool);

        #[qinvokable]
        #[cxx_name = "typeText"]
        fn type_text(self: Pin<&mut NativePanel>, text: &QString);

        #[qinvokable]
        #[cxx_name = "selectPlasmaLayout"]
        fn select_plasma_layout(self: &NativePanel, locale: &QString);

        #[qsignal]
        #[cxx_name = "plasmaLayoutChanged"]
        fn plasma_layout_changed(self: Pin<&mut NativePanel>, locale: QString);

        #[qsignal]
        #[cxx_name = "physicalMouseChanged"]
        fn physical_mouse_changed(self: Pin<&mut NativePanel>, attached: bool);

        #[qsignal]
        #[cxx_name = "staticAvailableChanged"]
        fn static_available_changed(self: Pin<&mut NativePanel>, available: bool);

        #[qinvokable]
        #[cxx_name = "requestStatic"]
        fn request_static(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "openSettings"]
        fn open_settings(self: &NativePanel, section: &QString);

        #[qinvokable]
        #[cxx_name = "settingsState"]
        fn settings_state(
            self: &NativePanel,
            available: bool,
            active: bool,
            light: i32,
            failed: bool,
            mask: i32,
            rate: i32,
            speaker: bool,
        );

        #[qinvokable]
        #[cxx_name = "configurePad"]
        fn configure_pad(self: &NativePanel, enabled: bool);

        #[qsignal]
        #[cxx_name = "typingKeyboardChanged"]
        fn typing_keyboard_changed(self: Pin<&mut NativePanel>, attached: bool);

        #[qsignal]
        #[cxx_name = "mirrorTouchpadChanged"]
        fn mirror_touchpad_changed(self: Pin<&mut NativePanel>, enabled: bool);

        #[qsignal]
        #[cxx_name = "lockClearanceChanged"]
        fn lock_clearance_changed(self: Pin<&mut NativePanel>, height: i32, clearance: i32);

        #[qsignal]
        #[cxx_name = "workAreaChanged"]
        fn work_area_changed(self: Pin<&mut NativePanel>, width: i32, height: i32);

        #[qsignal]
        #[cxx_name = "dockBuffersIdle"]
        fn dock_buffers_idle(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "dockVisibilityChanged"]
        fn dock_visibility_changed(self: Pin<&mut NativePanel>, visible: bool);

        #[qsignal]
        #[cxx_name = "dockOutputChanged"]
        fn dock_output_changed(self: Pin<&mut NativePanel>, name: QString);

        #[qsignal]
        #[cxx_name = "staticOfferChanged"]
        fn static_offer_changed(self: Pin<&mut NativePanel>, id: u32);

        #[qinvokable]
        #[cxx_name = "refreshWallpaper"]
        fn refresh_wallpaper(self: Pin<&mut NativePanel>, dark: bool);

        #[qsignal]
        #[cxx_name = "wallpaperChanged"]
        fn wallpaper_changed(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "wallpaperReady"]
        fn wallpaper_ready(self: Pin<&mut NativePanel>, url: QString);

        #[qinvokable]
        #[cxx_name = "answerStatic"]
        fn answer_static(self: &NativePanel, id: u32, allow: bool);

        #[qsignal]
        #[cxx_name = "staticOutputChanged"]
        fn static_output_changed(self: Pin<&mut NativePanel>, name: QString);

        #[qsignal]
        #[cxx_name = "panelActivity"]
        fn panel_activity(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "panelSleepingChanged"]
        fn panel_sleeping_changed(self: Pin<&mut NativePanel>, asleep: bool);

        #[qsignal]
        #[cxx_name = "panelBrightnessChanged"]
        fn panel_brightness_changed(self: Pin<&mut NativePanel>, value: i32);

        #[qinvokable]
        #[cxx_name = "setPanelBrightness"]
        fn set_panel_brightness(self: Pin<&mut NativePanel>, value: i32);

        #[qinvokable]
        #[cxx_name = "watchKeyContacts"]
        unsafe fn watch_key_contacts(self: &NativePanel, item: *mut QQuickItem);

        #[qinvokable]
        #[cxx_name = "startPanelLease"]
        unsafe fn start_panel_lease(self: Pin<&mut NativePanel>, item: *mut QQuickItem);

        #[qsignal]
        #[cxx_name = "panelRefreshChanged"]
        fn panel_refresh_changed(self: Pin<&mut NativePanel>, mask: u32, hz: u32);

        #[qinvokable]
        #[cxx_name = "setPanelRefresh"]
        fn set_panel_refresh(self: Pin<&mut NativePanel>, hz: u32);

        #[qinvokable]
        #[cxx_name = "setPanelDrawerVisible"]
        fn set_panel_drawer_visible(self: Pin<&mut NativePanel>, visible: bool);

        #[qinvokable]
        #[cxx_name = "paintPanelLease"]
        fn paint_panel_lease(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "endPanelLease"]
        fn end_panel_lease(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "normalKeyboard"]
        fn normal_keyboard(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "outputForWindow"]
        unsafe fn output_for_window(self: &NativePanel, window: *mut QWindow) -> *mut QScreen;

        #[qinvokable]
        #[cxx_name = "attachStaticOutput"]
        unsafe fn attach_static_output(
            self: &NativePanel,
            window: *mut QWindow,
            screen_name: &QString,
        ) -> *mut QScreen;

        #[qsignal]
        #[cxx_name = "gamepadActiveChanged"]
        fn gamepad_active_changed(self: Pin<&mut NativePanel>, active: bool);

        #[qsignal]
        #[cxx_name = "gamepadButton"]
        fn gamepad_button(self: Pin<&mut NativePanel>, name: QString, pressed: bool);

        #[qsignal]
        #[cxx_name = "gamepadReset"]
        fn gamepad_reset(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "privacyContextChanged"]
        fn privacy_context_changed(self: Pin<&mut NativePanel>, automatic: bool, manual: bool);

        #[qinvokable]
        #[cxx_name = "setPrivateTyping"]
        fn set_private_typing(self: &NativePanel, enabled: bool) -> bool;

        #[qsignal]
        #[cxx_name = "clipboardContextChanged"]
        fn clipboard_context_changed(self: Pin<&mut NativePanel>, available: bool);

        #[qsignal]
        #[cxx_name = "clipboardLoaded"]
        fn clipboard_loaded(
            self: Pin<&mut NativePanel>,
            request: u32,
            revision: u32,
            available: bool,
            can_clear: bool,
            pinned_count: u32,
            previews: QStringList,
            has_images: bool,
        );

        #[qsignal]
        #[cxx_name = "clipboardImages"]
        fn clipboard_images(
            self: Pin<&mut NativePanel>,
            request: u32,
            revision: u32,
            urls: QStringList,
            sizes: QStringList,
        );

        #[qinvokable]
        #[cxx_name = "previewClipboardImages"]
        fn preview_clipboard_images(self: &NativePanel, request: u32, revision: u32);

        #[qsignal]
        #[cxx_name = "shareTargets"]
        fn share_targets(
            self: Pin<&mut NativePanel>,
            request: u32,
            revision: u32,
            token: u32,
            labels: QStringList,
            text: QString,
        );

        #[qsignal]
        #[cxx_name = "shareResult"]
        fn share_result(self: Pin<&mut NativePanel>, request: u32, revision: u32, token: u32, sent: bool);

        #[qinvokable]
        #[cxx_name = "listShareTargets"]
        fn list_share_targets(self: &NativePanel, request: u32, revision: u32, token: u32, row: u32);

        #[qinvokable]
        #[cxx_name = "shareClipboardText"]
        fn share_clipboard_text(self: &NativePanel, request: u32, revision: u32, token: u32, index: u32);

        #[qsignal]
        #[cxx_name = "clipboardFiltered"]
        fn clipboard_filtered(
            self: Pin<&mut NativePanel>,
            request: u32,
            revision: u32,
            query: QString,
            rows: QStringList,
            captions: QStringList,
        );

        #[qinvokable]
        #[cxx_name = "filterClipboard"]
        fn filter_clipboard(self: &NativePanel, request: u32, revision: u32, query: &QString);

        #[qsignal]
        #[cxx_name = "clipboardPinsSaved"]
        fn clipboard_pins_saved(self: Pin<&mut NativePanel>, request: u32, pins: QStringList);

        #[qinvokable]
        #[cxx_name = "configureClipboardExpiry"]
        fn configure_clipboard_expiry(self: &NativePanel, minutes: u32);

        #[qinvokable]
        #[cxx_name = "setSurfaceInUse"]
        fn set_surface_in_use(self: &NativePanel, active: bool);

        #[qinvokable]
        #[cxx_name = "reclaimIdleMemory"]
        fn reclaim_idle_memory(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "readClipboard"]
        fn read_clipboard(self: &NativePanel, request: u32, pins: &QStringList) -> bool;

        #[qinvokable]
        #[cxx_name = "pasteClipboard"]
        fn paste_clipboard(self: &NativePanel, request: u32, revision: u32, row: u32);

        #[qinvokable]
        #[cxx_name = "pinClipboard"]
        fn pin_clipboard(self: &NativePanel, request: u32, revision: u32, row: u32);

        #[qinvokable]
        #[cxx_name = "clearClipboardHistory"]
        fn clear_clipboard_history(self: &NativePanel, request: u32, revision: u32);

        #[qinvokable]
        #[cxx_name = "closeClipboard"]
        fn close_clipboard(self: &NativePanel, request: u32);

        #[qsignal]
        #[cxx_name = "glideContextChanged"]
        fn glide_context_changed(self: Pin<&mut NativePanel>, allowed: bool);

        #[qsignal]
        #[cxx_name = "glideAlternatives"]
        fn glide_alternatives(self: Pin<&mut NativePanel>, request: u32, words: QStringList);

        #[qinvokable]
        #[cxx_name = "glideSupported"]
        fn glide_supported(self: &NativePanel, locale: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "beginGlide"]
        fn begin_glide(self: Pin<&mut NativePanel>) -> bool;

        #[qinvokable]
        #[cxx_name = "cancelGlide"]
        fn cancel_glide(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "finishGlide"]
        fn finish_glide(
            self: Pin<&mut NativePanel>,
            request: u32,
            locale: &QString,
            keys: &QStringList,
            trace: &QStringList,
            shift: bool,
            caps: bool,
        );

        #[qinvokable]
        #[cxx_name = "chooseGlide"]
        fn choose_glide(self: &NativePanel, request: u32, row: u32);

        #[qsignal]
        #[cxx_name = "voiceStatusChanged"]
        fn voice_status_changed(self: Pin<&mut NativePanel>, status: u8);

        #[qinvokable]
        #[cxx_name = "dictationInstalled"]
        fn dictation_installed(self: &NativePanel) -> bool;

        #[qinvokable]
        #[cxx_name = "beginVoice"]
        fn begin_voice(self: &NativePanel, locale: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "stopVoice"]
        fn stop_voice(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "cancelVoice"]
        fn cancel_voice(self: &NativePanel);

        #[qsignal]
        #[cxx_name = "toolsContextChanged"]
        fn tools_context_changed(self: Pin<&mut NativePanel>, allowed: bool, prefix: QString);

        #[qsignal]
        #[cxx_name = "suggestionsReady"]
        fn suggestions_ready(
            self: Pin<&mut NativePanel>,
            locale: QString,
            prefix: QString,
            words: QStringList,
        );

        #[qinvokable]
        #[cxx_name = "setDictionaryLocale"]
        fn set_dictionary_locale(self: &NativePanel, locale: &QString);

        #[qinvokable]
        #[cxx_name = "setTouchSuggestions"]
        fn set_touch_suggestions(self: Pin<&mut NativePanel>, enabled: bool);

        #[qinvokable]
        #[cxx_name = "suggestWords"]
        fn suggest_words(self: Pin<&mut NativePanel>, locale: &QString, prefix: &QString, limit: i32);

        #[qinvokable]
        #[cxx_name = "beginToolKey"]
        fn begin_tool_key(self: Pin<&mut NativePanel>, prefix: &QString);

        #[qinvokable]
        #[cxx_name = "chooseToolText"]
        fn choose_tool_text(self: Pin<&mut NativePanel>, text: &QString);

        #[qinvokable]
        #[cxx_name = "unmapPanel"]
        fn unmap_panel(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "setFloating"]
        fn set_floating(self: &NativePanel, floating: bool) -> bool;

        #[qinvokable]
        #[cxx_name = "openDock"]
        fn open_dock(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "setSlideRegion"]
        fn set_slide_region(self: &NativePanel, width: i32, height: i32, top: i32);

        #[qinvokable]
        #[cxx_name = "beginSlide"]
        fn begin_slide(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "finishSlide"]
        fn finish_slide(self: Pin<&mut NativePanel>);

        #[qinvokable]
        #[cxx_name = "dismissDock"]
        fn dismiss_dock(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "restoreDockSurface"]
        fn restore_dock_surface(self: Pin<&mut NativePanel>) -> bool;

        #[qinvokable]
        #[cxx_name = "floatingMargins"]
        fn floating_margins(self: &NativePanel, left: i32, top: i32) -> QMargins;

        #[qinvokable]
        #[cxx_name = "commitFloatingPosition"]
        unsafe fn commit_floating_position(self: &NativePanel, window: *mut QWindow);

        #[qinvokable]
        #[cxx_name = "floatingScreen"]
        fn floating_screen(self: &NativePanel) -> *mut QScreen;

        #[qsignal]
        #[cxx_name = "floatingToggleRequested"]
        fn floating_toggle_requested(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "desktopToggleRequested"]
        fn desktop_toggle_requested(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "desktopKeycapsChanged"]
        fn desktop_keycaps_changed(self: Pin<&mut NativePanel>, labels: QStringList);

        #[qsignal]
        #[cxx_name = "desktopHintsReady"]
        fn desktop_hints_ready(self: Pin<&mut NativePanel>, serial: u32, labels: QStringList);

        #[qinvokable]
        #[cxx_name = "requestDesktopHints"]
        fn request_desktop_hints(self: &NativePanel, serial: u32);

        #[qinvokable]
        #[cxx_name = "requestDesktopMode"]
        fn request_desktop_mode(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "setDesktopInput"]
        fn set_desktop_input(self: &NativePanel, enabled: bool) -> bool;

        #[qinvokable]
        #[cxx_name = "desktopKey"]
        fn desktop_key(self: &NativePanel, code: u32, pressed: bool);

        #[qinvokable]
        #[cxx_name = "desktopShortcut"]
        fn desktop_shortcut(self: &NativePanel, code: u32);

        #[qinvokable]
        #[cxx_name = "desktopButton"]
        fn desktop_button(self: &NativePanel, code: u32, pressed: bool);

        #[qinvokable]
        #[cxx_name = "desktopTouch"]
        fn desktop_touch(
            self: &NativePanel,
            contacts: &QList_QVariant,
            width: f64,
            height: f64,
            palm_guard: bool,
            natural: bool,
            speed: f64,
        ) -> u32;

        #[qinvokable]
        #[cxx_name = "desktopEdgeFrame"]
        fn desktop_edge_frame(self: &NativePanel, seconds: f64) -> bool;

        #[qinvokable]
        #[cxx_name = "holdDesktopTouch"]
        fn hold_desktop_touch(self: &NativePanel);

        #[qinvokable]
        #[cxx_name = "cancelDesktopTouch"]
        fn cancel_desktop_touch(self: &NativePanel);

        #[qsignal]
        #[cxx_name = "sessionLockChanged"]
        fn session_lock_changed(self: Pin<&mut NativePanel>, locked: bool);

        #[qsignal]
        #[cxx_name = "recoverLockDock"]
        fn recover_lock_dock(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "plasmaPreferencesChanged"]
        fn plasma_preferences_changed(self: Pin<&mut NativePanel>);

        #[qsignal]
        #[cxx_name = "ukePreferencesChanged"]
        fn uke_preferences_changed(self: Pin<&mut NativePanel>);

        #[qobject]
        #[qml_element]
        #[base = QQuickItem]
        type InputTarget = super::InputTargetRust;

        #[inherit]
        #[cxx_name = "setFlag"]
        pub(super) fn set_item_flag(self: Pin<&mut InputTarget>, flag: ItemFlag, enabled: bool);

        #[cxx_override]
        #[cxx_name = "inputMethodQuery"]
        fn input_method_query(self: &InputTarget, query: InputMethodQuery) -> QVariant;

        #[qinvokable]
        #[cxx_name = "setAutoCapitalization"]
        fn set_auto_capitalization(self: Pin<&mut InputTarget>, enabled: bool);

        #[cxx_override]
        #[cxx_name = "inputMethodEvent"]
        unsafe fn input_method_event(self: Pin<&mut InputTarget>, event: *mut QInputMethodEvent);

        #[cxx_override]
        #[cxx_name = "keyPressEvent"]
        unsafe fn key_press_event(self: Pin<&mut InputTarget>, event: *mut QKeyEvent);

        #[cxx_override]
        #[cxx_name = "keyReleaseEvent"]
        unsafe fn key_release_event(self: Pin<&mut InputTarget>, event: *mut QKeyEvent);
    }

    impl cxx_qt::Initialize for InputTarget {}
    impl cxx_qt::Threading for NativePanel {}
}

struct Session {
    _dispatcher: cxx_qt::QMetaObjectConnectionGuard,
    input: Arc<Mutex<KWinInput>>,
    window: *mut ffi::QWindow,
    display: Connection,
    surface: Option<WlSurface>,
    requests: Option<Arc<kwin_dbus::Requests>>,
    physical_keyboard: Arc<AtomicBool>,
    floating: Arc<AtomicBool>,
    navigation: Arc<AtomicU8>,
}

struct DedicatedPanel {
    display: Option<dedicated::kms::Display>,
    scene: cxx::UniquePtr<ffi::PanelScene>,
    direct: bool,
    drawer: bool,
    refresh: u32,
    signal: UnixStream,
}

#[derive(Default)]
pub struct NativePanelRust {
    wallpaper_request: u64,
    dedicated: Option<DedicatedPanel>,
    generation: u64,
    session: Option<Session>,
    pending_key: Option<FocusToken>,
    pending_slide: Option<FocusToken>,
    pending_shortcut: Option<FocusToken>,
    spelling: Option<crate::spelling::Worker>,
    spelling_generation: u64,
    displayed_context: Option<(FocusToken, String)>,
    pending_tool: Option<(FocusToken, String, u64)>,
    pending_glide: Option<crate::wayland::TextEditor>,
    pending_shift_drag: Option<FocusToken>,
    pending_erase: Option<(crate::wayland::TextEditor, i32)>,
}

#[derive(Default)]
pub struct InputTargetRust {
    input: Option<Arc<Mutex<KWinInput>>>,
    pressed_key: Option<(i32, FocusToken)>,
    auto_capitalization: bool,
}

impl cxx_qt::Initialize for ffi::InputTarget {
    fn initialize(self: Pin<&mut Self>) {
        self.set_item_flag(ItemFlag(0x02), true); // QQuickItem::ItemAcceptsInputMethod
    }
}

impl ffi::NativePanel {
    unsafe fn attach(
        mut self: Pin<&mut Self>,
        window: *mut ffi::QWindow,
        has_editor: bool,
    ) -> bool {
        if self.rust().session.is_some() {
            return false;
        }
        // The QML root owns this QWindow, and invokes attach on the Qt GUI thread.
        match unsafe { attach_window(window, has_editor, self.qt_thread()) } {
            Ok(session) => {
                self.as_mut().rust_mut().session = Some(session);
                // Wait for the first presentation before allocating full-size buffers.
                self.as_mut().dock_buffers_idle();
                true
            }
            Err(error) => {
                eprintln!("Uke Keyboard panel could not attach: {error}");
                false
            }
        }
    }

    unsafe fn set_background_blur(
        &self,
        window: *mut ffi::QWindow,
        width: i32,
        height: i32,
        radius: i32,
    ) -> bool {
        let Some(session) = self.rust().session.as_ref() else {
            return false;
        };
        if window.is_null() {
            return false;
        }
        // QML provides its live QWindow on Qt's GUI thread.
        let surface = if width > 0 && height > 0 {
            unsafe { window_surface(&session.display, window) }
        } else {
            None
        };
        // Use surface coordinates, excluding the compositor's buffer scale.
        let scale = ffi::key_input_scale(unsafe { &*window });
        let native = |value: i32| (f64::from(value) * scale).round() as i32;
        session.input.lock().is_ok_and(|mut input| {
            input.set_window_blur(
                window as usize,
                surface,
                native(width),
                native(height),
                native(radius),
            )
        })
    }

    fn has_theme_icon(&self, name: &QString) -> bool {
        ffi::QIcon::has_theme_icon(name)
    }

    fn unmap_panel(&self) {
        if let Some(session) = self.rust().session.as_ref()
            && let Some(surface) = &session.surface
        {
            surface.attach(None, 0, 0);
            surface.commit();
            if let Ok(input) = session.input.try_lock() {
                let _ = input.flush();
            }
        }
    }

    fn restore_dock_surface(mut self: Pin<&mut Self>) -> bool {
        let mut state = self.as_mut().rust_mut();
        let Some(session) = state.session.as_mut() else {
            return false;
        };
        session.surface = None;
        // Qt can still be waiting for a frame from the old unmapped surface.
        // Recreate its platform window while keeping the input-method connection.
        let window = session.window;
        if let Ok(mut input) = session.input.lock() {
            input.set_window_blur(window as usize, None, 0, 0, 0);
        }
        unsafe { Pin::new_unchecked(&mut *window) }.destroy();
        let result = unsafe { dock_resources(window) }.and_then(|(_, surface, output)| {
            let (surface, output) = unsafe { wayland_objects(&session.display, surface, output) }?;
            let mut input = session
                .input
                .lock()
                .map_err(|_| "keyboard input unavailable")?;
            input.forget_panel();
            input.dock_panel(&surface, &output)?;
            input.flush()?;
            Ok(surface)
        });
        match result {
            Ok(surface) => {
                session.surface = Some(surface);
                true
            }
            Err(error) => {
                eprintln!("Uke Keyboard could not recreate the dock: {error}");
                false
            }
        }
    }

    fn set_floating(&self, floating: bool) -> bool {
        let Some(session) = self.rust().session.as_ref() else {
            return false;
        };
        if floating && session.physical_keyboard.load(Ordering::Acquire) {
            return false;
        }
        session.floating.store(floating, Ordering::Release);
        if floating {
            self.unmap_panel();
        }
        if let Some(requests) = &session.requests {
            requests.send(PanelRequest::RefreshPresentation);
        }
        true
    }

    fn request_desktop_hints(&self, serial: u32) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::DesktopHints(serial));
        }
    }

    fn request_desktop_mode(&self) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::ToggleDesktop);
        }
    }

    fn set_desktop_input(&self, enabled: bool) -> bool {
        let Some(session) = self.rust().session.as_ref() else {
            return false;
        };
        let Ok(mut input) = session.input.lock() else {
            return false;
        };
        let changed = if !enabled {
            input.disable_desktop_input();
            true
        } else {
            !session.physical_keyboard.load(Ordering::Acquire)
                && input
                    .enable_desktop_input(DesktopInputMode::Floating)
                    .is_ok()
        };
        if changed && let Some(requests) = &session.requests {
            requests.send(PanelRequest::RefreshPresentation);
        }
        changed
    }

    fn desktop_key(&self, code: u32, pressed: bool) {
        self.desktop_event(|device| device.key(code, pressed));
    }

    fn desktop_shortcut(&self, code: u32) {
        self.desktop_event(|device| device.shortcut(code));
    }

    fn desktop_button(&self, code: u32, pressed: bool) {
        self.desktop_event(|device| device.button(code, pressed));
    }

    fn desktop_touch(
        &self,
        contacts: &QList<QVariant>,
        width: f64,
        height: f64,
        palm_guard: bool,
        natural: bool,
        speed: f64,
    ) -> u32 {
        let mut points = [Contact::default(); MAX_CONTACTS];
        let Some(count) = read_contacts(contacts, &mut points) else {
            self.cancel_desktop_touch();
            return 0;
        };
        let mut waiting = 0;
        self.desktop_event(|device| {
            device.touch(&points[..count], width, height, palm_guard, natural, speed);
            waiting = device.pad_status();
        });
        waiting
    }

    fn desktop_edge_frame(&self, seconds: f64) -> bool {
        let mut active = false;
        self.desktop_event(|device| active = device.edge_frame(seconds));
        active
    }

    fn hold_desktop_touch(&self) {
        self.desktop_event(|device| device.hold_touch());
    }

    fn cancel_desktop_touch(&self) {
        self.desktop_event(|device| device.cancel_touch());
    }

    fn desktop_event(&self, event: impl FnOnce(&mut crate::desktop_input::DesktopInput)) {
        if let Some(session) = self.rust().session.as_ref()
            && let Ok(mut input) = session.input.lock()
        {
            input.desktop_input(event);
        }
    }

    fn refresh_desktop_keycaps(self: Pin<&mut Self>) {
        let labels = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.input.lock().ok()?.desktop_keycaps());
        if let Some(labels) = labels {
            self.desktop_keycaps_changed(keycap_list(&labels));
        }
    }

    fn open_dock(&self) {
        self.request_dock(PanelRequest::OpenDock);
    }

    fn vibrate(&self, milliseconds: u32) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::Vibrate(milliseconds.clamp(1, 100)));
        }
    }

    fn set_keyboard_navigation(&self, enabled: bool, select: bool) {
        if let Some(session) = &self.rust().session {
            session.navigation.store(
                u8::from(enabled) | (u8::from(select) << 1),
                Ordering::Release,
            );
        }
    }

    unsafe fn watch_key_contacts(&self, item: *mut ffi::QQuickItem) {
        // The filter is owned by this QML item and follows its window.
        let fitted = !*GREETER && crate::static_laptop::session::fitted();
        unsafe { ffi::watchKeyContacts(item, fitted) };
    }

    unsafe fn start_panel_lease(mut self: Pin<&mut Self>, item: *mut ffi::QQuickItem) {
        self.as_mut().end_panel_lease();
        let generation = self.generation;
        // The static QML component owns the item. PanelScene also tracks it by QPointer.
        let scene = unsafe { ffi::newPanelScene(item) };
        if scene.is_null() {
            self.normal_keyboard();
            return;
        }
        let target = self.qt_thread();
        let worker = dedicated::start(move |event| {
            target
                .queue(move |mut panel| {
                    if panel.generation != generation || panel.dedicated.is_none() {
                        return;
                    }
                    match event {
                        dedicated::Event::Start(fd) => {
                            match dedicated::kms::Display::from_lease(fd) {
                                Ok(mut display) => {
                                    if let Some(host) = panel.as_mut().rust_mut().dedicated.as_mut()
                                    {
                                        display.set_refresh(host.refresh, host.drawer);
                                        host.direct = display.export_targets().is_some_and(|[(a, pa), (b, pb)]| {
                                            host.scene.pin_mut().importTargets(a.as_raw_fd(), pa, b.as_raw_fd(), pb)
                                        });
                                        eprintln!("Uke DSI renderer: {}", if host.direct { "DMA-BUF" } else { "readback" });
                                        host.display = Some(display);
                                    }
                                    panel.as_mut().paint_panel_lease();
                                    panel.report_refresh();
                                }
                                Err(error) => {
                                    eprintln!("Uke DSI lease refused: {error}");
                                    panel.normal_keyboard();
                                }
                            }
                        }
                        dedicated::Event::Contacts(bytes) => {
                            if let Some(host) = panel.as_mut().rust_mut().dedicated.as_mut() {
                                host.scene
                                    .pin_mut()
                                    .contacts(&QByteArray::from(bytes.as_slice()));
                            }
                        }
                        dedicated::Event::Brightness(value) => panel.panel_brightness_changed(value),
                        dedicated::Event::Activity => {
                            panel.as_mut().panel_activity();
                            if let Some(requests) = panel.session.as_ref().and_then(|s| s.requests.as_ref()) {
                                requests.send(PanelRequest::PanelActivity);
                            }
                        }
                        dedicated::Event::Sleeping(asleep) => {
                            if asleep && let Some(host) = panel.as_mut().rust_mut().dedicated.as_mut() {
                                host.scene.pin_mut().contacts(&QByteArray::default());
                            }
                            panel.as_mut().panel_sleeping_changed(asleep);
                            panel.paint_panel_lease();
                        }
                        dedicated::Event::Check => {
                            if let Some(host) = panel.as_mut().rust_mut().dedicated.as_mut() {
                                let _ = host.signal.write_all(b"H");
                            }
                        }
                        dedicated::Event::Stopped => panel.normal_keyboard(),
                    }
                })
                .is_ok()
        });
        if let Ok(signal) = worker {
            self.as_mut().rust_mut().dedicated = Some(DedicatedPanel {
                display: None,
                direct: false,
                drawer: false,
                refresh: 60,
                scene,
                signal,
            });
        } else {
            self.normal_keyboard();
        }
    }

    fn set_panel_brightness(mut self: Pin<&mut Self>, value: i32) {
        if (0..=100).contains(&value)
            && let Some(host) = self.as_mut().rust_mut().dedicated.as_mut()
        {
            let _ = host.signal.write_all(&[128 + value as u8]);
        }
    }

    fn report_refresh(self: Pin<&mut Self>) {
        if let Some((mask, hz)) = self.dedicated.as_ref()
            .and_then(|host| host.display.as_ref()).map(|display| display.refresh_info())
        {
            self.panel_refresh_changed(mask, hz);
        }
    }

    fn set_panel_refresh(mut self: Pin<&mut Self>, hz: u32) {
        if let Some(host) = self.as_mut().rust_mut().dedicated.as_mut() {
            host.refresh = hz;
            if let Some(display) = &mut host.display {
                display.set_refresh(hz, host.drawer);
            }
        }
        self.report_refresh();
    }

    fn set_panel_drawer_visible(mut self: Pin<&mut Self>, visible: bool) {
        if let Some(host) = self.as_mut().rust_mut().dedicated.as_mut() {
            host.drawer = visible;
            if let Some(display) = &mut host.display {
                display.drawer_visible(visible);
            }
        }
        self.report_refresh();
    }

    fn paint_panel_lease(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        let Some(host) = state.dedicated.as_mut() else {
            return;
        };
        let Some(display) = host.display.as_mut() else {
            return;
        };
        if host.direct && !host.scene.pin_mut().drawShared(display.back_index()) {
            eprintln!("Uke DSI shared render failed, switching to readback");
            host.direct = false;
        }
        // An unsupported EGL stack must still be able to present a keyboard.
        // The fallback mapping is exclusively borrowed for 2136 full scanlines.
        let rendered = host.direct || display.back().is_ok_and(|(target, pitch)| {
            unsafe { host.scene.pin_mut().draw(target, pitch) }
        });
        if !rendered
            || match display.present() {
                Ok(true) => {
                    display.drawer_visible(host.drawer);
                    host.signal.write_all(b"K").is_err()
                },
                Ok(false) => false,
                Err(error) => {
                    eprintln!("Uke DSI scanout: {error}");
                    true
                }
            }
        {
            self.normal_keyboard();
        }
    }

    fn end_panel_lease(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        state.generation = state.generation.wrapping_add(1);
        state.dedicated = None;
    }

    fn refresh_wallpaper(mut self: Pin<&mut Self>, dark: bool) {
        if self.dedicated.is_none() {
            return;
        }
        let generation = self.generation;
        let request = self.wallpaper_request.wrapping_add(1);
        self.as_mut().rust_mut().wallpaper_request = request;
        let ui = self.qt_thread();
        let _ = std::thread::Builder::new()
            .name("wallpaper".into())
            .spawn(move || {
                let path = kwin_dbus::wallpaper().unwrap_or_default();
                let file = ffi::panelWallpaper(QString::from(path.as_str()), dark).to_string();
                let _ = ui.queue(move |panel| {
                    if panel.generation == generation && panel.wallpaper_request == request {
                        panel.wallpaper_ready(QString::from(file.as_str()));
                    }
                });
            });
    }

    fn request_static(&self) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::RequestStatic);
        }
    }

    fn open_settings(&self, section: &QString) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::OpenSettings(section.to_string()));
        }
    }

    fn settings_state(
        &self,
        available: bool,
        active: bool,
        light: i32,
        failed: bool,
        mask: i32,
        rate: i32,
        speaker: bool,
    ) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::SettingsState {
                available,
                active,
                light,
                failed,
                mask,
                rate,
                speaker,
            });
        }
    }

    fn configure_pad(&self, enabled: bool) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::ConfigurePad(enabled));
        }
    }

    fn answer_static(&self, id: u32, allow: bool) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|s| s.requests.as_ref())
        {
            requests.send(PanelRequest::AnswerStatic(id, allow));
        }
    }

    fn normal_keyboard(&self) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::NormalKeyboard);
        }
    }

    unsafe fn output_for_window(&self, window: *mut ffi::QWindow) -> *mut ffi::QScreen {
        // QML keeps this window alive for the duration of the call.
        unsafe { ffi::borrowed_window_screen(window) }
    }

    unsafe fn attach_static_output(
        &self,
        window: *mut ffi::QWindow,
        screen_name: &QString,
    ) -> *mut ffi::QScreen {
        // Called by QML before the static window's platform surface is created.
        unsafe { ffi::assign_named_screen(window, screen_name) }
    }

    fn set_slide_region(&self, width: i32, height: i32, top: i32) {
        if let Some(session) = self.rust().session.as_ref()
            && let Some(surface) = session.surface.as_ref()
            && let Ok(mut input) = session.input.lock()
        {
            input.set_dock_region(surface, width, height, top);
        }
    }

    fn begin_slide(mut self: Pin<&mut Self>) {
        let focus = self.rust().session.as_ref().and_then(|session| {
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            input.editor_state()?;
            input.current_focus()
        });
        self.as_mut().rust_mut().pending_slide = focus;
    }

    fn finish_slide(mut self: Pin<&mut Self>) {
        // The editor can change while the panel travels. The worker checks
        // this exact token again before dismissing the compositor's dock.
        let mut state = self.as_mut().rust_mut();
        if let Some(focus) = state.pending_slide.take()
            && let Some(requests) = state.session.as_ref().and_then(|s| s.requests.as_ref())
        {
            requests.send(PanelRequest::DismissDock(focus));
        }
    }

    fn dismiss_dock(&self) {
        self.request_dock(PanelRequest::DismissDock);
    }

    fn request_dock(&self, request: impl FnOnce(FocusToken) -> PanelRequest) {
        if let Some(session) = self.rust().session.as_ref()
            && let Some(requests) = &session.requests
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
            && let Some(focus) = input
                .current_focus()
                .filter(|_| input.editor_state().is_some())
        {
            requests.send(request(focus));
        }
    }

    fn floating_margins(&self, left: i32, top: i32) -> QMargins {
        // LayerShellQt forwards margins in compositor coordinates while Qt
        // scales the window size. Apply only Qt's additional coordinate scale.
        let scale = self.rust().session.as_ref().map_or(1.0, |session| {
            // SAFETY: the dock owns this window and supplies the floating screen.
            ffi::key_input_scale(unsafe { &*session.window })
        });
        QMargins::new(
            (f64::from(left) * scale).round() as i32,
            (f64::from(top) * scale).round() as i32,
            0,
            0,
        )
    }

    unsafe fn commit_floating_position(&self, window: *mut ffi::QWindow) {
        // Layer margins are double-buffered. Input can arrive on the handle
        // while the keyboard has no pending redraw, or vice versa. Commit
        // the moved surface itself without swapping or copying its buffer.
        if !window.is_null()
            && let Some(session) = &self.rust().session
            // SAFETY: QML provides the mapped window on the Qt GUI thread.
            && let Some(surface) = unsafe { window_surface(&session.display, window) }
        {
            surface.commit();
            let _ = session.display.flush();
        }
    }

    fn floating_screen(&self) -> *mut ffi::QScreen {
        self.rust()
            .session
            .as_ref()
            .map_or(std::ptr::null_mut(), |session| {
                // The dock owns its QWindow for the lifetime of this session.
                unsafe { ffi::borrowed_window_screen(session.window) }
            })
    }

    fn set_dictionary_locale(&self, locale: &QString) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::DictionaryLocale(locale.to_string()));
        }
    }

    fn set_touch_suggestions(mut self: Pin<&mut Self>, enabled: bool) {
        if let Some(session) = &self.rust().session
            && let Ok(mut input) = session.input.lock()
        {
            input.touch_suggestions = enabled;
        }
        if !enabled {
            let mut state = self.as_mut().rust_mut();
            state.spelling_generation = state.spelling_generation.wrapping_add(1);
            state.displayed_context = None;
            if let Some(worker) = &state.spelling {
                worker.cancel();
            }
        }
    }

    fn suggest_words(mut self: Pin<&mut Self>, locale: &QString, prefix: &QString, limit: i32) {
        let Some(session) = &self.rust().session else { return };
        let locale = locale.to_string();
        let prefix = prefix.to_string();
        if session.physical_keyboard.load(Ordering::Acquire) {
            if let Some(requests) = &session.requests {
                requests.send(PanelRequest::Suggest { locale, prefix });
            }
            return;
        }
        let context = session.input.lock().ok().and_then(|input| {
            let (history, word) = input.touch_context()?;
            let focus = input.current_focus()?;
            (word == prefix).then(|| (focus, history.to_owned()))
        });
        let generation = self.spelling_generation.wrapping_add(1);
        self.as_mut().rust_mut().spelling_generation = generation;
        self.as_mut().rust_mut().displayed_context = None;
        let Some((focus, history)) = context else {
            if let Some(worker) = &self.rust().spelling {
                worker.cancel();
            }
            self.suggestions_ready(QString::from(locale.as_str()), QString::from(prefix.as_str()), keycap_list(&[]));
            return;
        };
        let limit = limit.clamp(1, 12) as usize;
        if self.rust().spelling.is_none() {
            let ui = self.qt_thread();
            self.as_mut().rust_mut().spelling = crate::spelling::start(move |request, words| {
                let _ = ui.queue(move |mut panel| {
                    if panel.spelling_generation != request.generation { return; }
                    let current = panel.session.as_ref().is_some_and(|session| {
                        !session.physical_keyboard.load(Ordering::Acquire)
                            && session.input.lock().is_ok_and(|input| {
                                input.current_focus() == Some(request.focus)
                                    && input.touch_context() == Some((&request.history, &request.prefix))
                            })
                    });
                    if current {
                        panel.as_mut().rust_mut().displayed_context = Some((request.focus, request.history));
                        panel.suggestions_ready(
                            QString::from(request.locale.as_str()),
                            QString::from(request.prefix.as_str()),
                            keycap_list(&words),
                        );
                    }
                });
            });
        }
        if let Some(worker) = &self.rust().spelling {
            let _ = worker.send(crate::spelling::Request { focus, locale, prefix, history, limit, generation });
        }
    }

    fn begin_tool_key(mut self: Pin<&mut Self>, prefix: &QString) {
        self.as_mut().begin_key();
        let mut state = self.as_mut().rust_mut();
        let generation = state.spelling_generation;
        state.pending_tool = state.pending_key.take()
            .map(|focus| (focus, prefix.to_string(), generation));
    }

    fn choose_tool_text(mut self: Pin<&mut Self>, text: &QString) {
        let Some((focus, prefix, generation)) = self.as_mut().rust_mut().pending_tool.take() else {
            return;
        };
        let Some(session) = self.rust().session.as_ref() else {
            return;
        };
        let hardware = session.physical_keyboard.load(Ordering::Acquire);
        let Ok(mut input) = session.input.lock() else {
            return;
        };
        if input.dispatch_pending().is_err() || input.current_focus() != Some(focus) {
            return;
        }
        if !hardware {
            let Some((owner, history)) = &self.displayed_context else { return };
            if *owner != focus || generation != self.spelling_generation
                || input.touch_context() != Some((history, &prefix))
            {
                return;
            }
        }
        let Some(editor) = input
            .editor_state()
            .filter(|editor| editor.field == FocusedField::Text)
        else {
            return;
        };
        let text = text.to_string();
        let sent = if !hardware {
            let Some((commit, start, length)) = editor.surrounding.and_then(|s| s.touch_edit(&text))
            else { return };
            input.edit_text(focus, &commit, "", start, length)
        } else if prefix.is_empty() {
            input.commit_text(focus, &text)
        } else if editor.surrounding.and_then(|text| text.word_prefix()) == Some(prefix.as_str()) {
            let length = prefix.encode_utf16().count() as i32;
            input.edit_text(focus, &text, "", -length, length)
        } else {
            return;
        };
        if matches!(sent, Ok(true)) {
            let _ = input.flush();
        }
    }

    fn select_plasma_layout(&self, locale: &QString) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|s| s.requests.as_ref())
        {
            requests.send(PanelRequest::SelectLayout(locale.to_string()));
        }
    }

    fn set_private_typing(&self, enabled: bool) -> bool {
        self.rust().session.as_ref().is_some_and(|session| {
            session.input.lock().is_ok_and(|mut input| {
                let focus = input.current_focus();
                input.dispatch_pending().is_ok()
                    && focus.is_some()
                    && focus == input.current_focus()
                    && input.set_private_typing(enabled)
            })
        })
    }

    fn reclaim_idle_memory(&self) {
        if let Some(session) = &self.rust().session {
            // SAFETY: invoked on the owning Qt thread with a live panel.
            unsafe { ffi::release_hidden_resources(session.window) };
            if let Some(requests) = &session.requests {
                requests.send(PanelRequest::TrimHiddenPages);
            }
        }
    }

    fn set_surface_in_use(&self, active: bool) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::SurfaceInUse(active));
        }
    }

    fn configure_clipboard_expiry(&self, minutes: u32) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::ClipboardExpiry(minutes));
        }
    }

    fn read_clipboard(&self, request: u32, pins: &QList<QString>) -> bool {
        let Some(session) = &self.rust().session else {
            return false;
        };
        if let Some(requests) = &session.requests
            && !session.physical_keyboard.load(Ordering::Acquire)
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
            && let Some(editor) = input.text_editor()
        {
            requests.send(PanelRequest::ReadClipboard {
                request,
                editor,
                pins: pins
                    .iter()
                    .take(crate::clipboard::MAX_PINS)
                    .map(QString::to_string)
                    .collect(),
            });
            true
        } else {
            false
        }
    }

    fn glide_supported(&self, locale: &QString) -> bool {
        crate::suggestions::dictionary_path(&locale.to_string()).is_some_and(|file| file.is_file())
    }

    fn begin_glide(mut self: Pin<&mut Self>) -> bool {
        let editor = self.rust().session.as_ref().and_then(|session| {
            if session.physical_keyboard.load(Ordering::Acquire) {
                return None;
            }
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            input.glide_editor()
        });
        self.as_mut().rust_mut().pending_glide = editor;
        editor.is_some()
    }

    fn cancel_glide(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().pending_glide = None;
    }

    fn finish_glide(
        mut self: Pin<&mut Self>,
        request: u32,
        locale: &QString,
        keys: &QList<QString>,
        trace: &QList<QString>,
        shift: bool,
        caps: bool,
    ) {
        let Some(editor) = self.as_mut().rust_mut().pending_glide.take() else {
            return;
        };
        let Some(session) = self.rust().session.as_ref() else {
            return;
        };
        let Some(requests) = session.requests.as_ref() else {
            return;
        };
        let current = session.input.lock().is_ok_and(|mut input| {
            input.dispatch_pending().is_ok() && input.glide_editor() == Some(editor)
        });
        if !current || session.physical_keyboard.load(Ordering::Acquire) {
            return;
        }
        let keys: Vec<_> = keys.iter().take(96).map(QString::to_string).collect();
        let trace: Vec<_> = trace.iter().take(96).map(QString::to_string).collect();
        if let Some(stroke) = crate::glide::Stroke::from_rows(
            keys.iter().map(String::as_str),
            trace.iter().map(String::as_str),
        ) {
            requests.send(PanelRequest::Glide {
                request,
                editor,
                stroke,
                locale: locale.to_string(),
                shift,
                caps,
            });
        }
    }

    fn choose_glide(&self, request: u32, row: u32) {
        if let Some(session) = self.rust().session.as_ref()
            && let Some(requests) = &session.requests
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
        {
            requests.send(PanelRequest::ChooseGlide {
                request,
                index: row as usize,
            });
        }
    }

    fn dictation_installed(&self) -> bool {
        crate::voice::installed()
    }

    fn begin_voice(&self, locale: &QString) -> bool {
        if let Some(session) = &self.rust().session
            && let Some(requests) = &session.requests
            && !session.physical_keyboard.load(Ordering::Acquire)
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
            && let Some(editor) = input.glide_editor()
            && !input.has_pc_keyboard()
        {
            requests.send(PanelRequest::BeginVoice {
                editor,
                locale: locale.to_string(),
            });
            true
        } else {
            false
        }
    }

    fn stop_voice(&self) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::StopVoice);
        }
    }

    fn cancel_voice(&self) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::CancelVoice);
        }
    }

    fn filter_clipboard(&self, request: u32, revision: u32, query: &QString) {
        if let Some(requests) = self.rust().session.as_ref().and_then(|s| s.requests.as_ref()) {
            requests.send(PanelRequest::FilterClipboard {
                request,
                revision,
                query: query.to_string(),
            });
        }
    }

    fn paste_clipboard(&self, request: u32, revision: u32, row: u32) {
        if let Some(session) = &self.rust().session
            && let Some(requests) = &session.requests
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
        {
            requests.send(PanelRequest::PasteClipboard {
                request,
                revision,
                row,
            });
        }
    }

    fn preview_clipboard_images(&self, request: u32, revision: u32) {
        self.change_clipboard(request, revision, ClipboardAction::PreviewImages);
    }

    fn list_share_targets(&self, request: u32, revision: u32, token: u32, row: u32) {
        self.change_clipboard(request, revision, ClipboardAction::ShareTargets(token, row));
    }

    fn share_clipboard_text(&self, request: u32, revision: u32, token: u32, index: u32) {
        self.change_clipboard(request, revision, ClipboardAction::ShareText(token, index));
    }

    fn pin_clipboard(&self, request: u32, revision: u32, row: u32) {
        self.change_clipboard(request, revision, ClipboardAction::TogglePin(row));
    }

    fn clear_clipboard_history(&self, request: u32, revision: u32) {
        self.change_clipboard(request, revision, ClipboardAction::ClearHistory);
    }

    fn change_clipboard(&self, request: u32, revision: u32, action: ClipboardAction) {
        if let Some(session) = &self.rust().session
            && let Some(requests) = &session.requests
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
        {
            requests.send(PanelRequest::ChangeClipboard {
                request,
                revision,
                action,
            });
        }
    }

    fn close_clipboard(&self, request: u32) {
        if let Some(requests) = self
            .rust()
            .session
            .as_ref()
            .and_then(|session| session.requests.as_ref())
        {
            requests.send(PanelRequest::CloseClipboard(request));
        }
    }

    unsafe fn bind_editor(&self, window: *mut ffi::QWindow, editor: *mut ffi::InputTarget) -> bool {
        let Some(session) = self.rust().session.as_ref() else {
            return false;
        };
        if window.is_null() {
            return false;
        }
        let Some(editor) = (unsafe { editor.as_mut() }) else {
            return false;
        };
        unsafe { Pin::new_unchecked(editor) }.rust_mut().input = Some(session.input.clone());
        // Activate the focus item only within this Qt process. The Wayland
        // input-panel surface never requests the compositor's keyboard focus.
        unsafe { ffi::QWindowSystemInterface::activate_local_window(window, FocusReason(7)) };
        true
    }

    fn begin_key(mut self: Pin<&mut Self>) {
        let focus = self.rust().session.as_ref().and_then(|session| {
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            input.current_focus()
        });
        self.as_mut().rust_mut().pending_key = focus;
    }

    fn cancel_key(mut self: Pin<&mut Self>) {
        let mut state = self.as_mut().rust_mut();
        state.pending_key = None;
        state.pending_tool = None;
    }

    fn begin_shift_drag(mut self: Pin<&mut Self>) -> bool {
        // A second finger can press another key while Shift is held.
        let focus = self.rust().session.as_ref().and_then(|session| {
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            input.current_focus()
        });
        self.as_mut().rust_mut().pending_shift_drag = focus;
        focus.is_some()
    }

    fn finish_shift_drag(mut self: Pin<&mut Self>, text: &QString) {
        let Some(focus) = self.as_mut().rust_mut().pending_shift_drag.take() else {
            return;
        };
        let letter = text.to_string();
        if !letter.is_empty()
            && let Some(session) = &self.rust().session
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
            && input.commit_text(focus, &letter).unwrap_or(false)
        {
            let _ = input.flush();
        }
    }

    fn begin_erase(mut self: Pin<&mut Self>) -> bool {
        let candidate = self.rust().session.as_ref().and_then(|session| {
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            let editor = input.text_editor()?;
            let text = input.editor_state()?.surrounding?;
            text.erase_suffix(1)?;
            Some((editor, text.cursor()))
        });
        self.as_mut().rust_mut().pending_erase = candidate;
        candidate.is_some()
    }

    fn preview_erase(&self, steps: u32) -> QString {
        self.rust()
            .pending_erase
            .and_then(|(editor, cursor)| {
                let mut input = self.rust().session.as_ref()?.input.lock().ok()?;
                input.dispatch_pending().ok()?;
                input.watch_erase(editor)?;
                let text = input.editor_state()?.surrounding?;
                (text.cursor() == cursor).then_some(())?;
                Some(QString::from(text.erase_suffix(steps)?))
            })
            .unwrap_or_default()
    }

    fn refresh_erase(&self) -> bool {
        self.rust().pending_erase.and_then(|(editor, _)| {
            let mut input = self.rust().session.as_ref()?.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            input.refresh_erase(editor)
        }).is_some()
    }

    fn cancel_erase(mut self: Pin<&mut Self>) {
        if self.as_mut().rust_mut().pending_erase.take().is_some()
            && let Some(session) = &self.rust().session
            && let Ok(mut input) = session.input.lock()
        {
            input.stop_erase();
        }
    }

    fn finish_erase(mut self: Pin<&mut Self>, steps: u32, preview: &QString) -> bool {
        let Some((editor, cursor)) = self.as_mut().rust_mut().pending_erase.take() else {
            return false;
        };
        // Never replay a drag in another editor, on a revised context, or on
        // text that differs from what was highlighted when the finger lifted.
        self.rust().session.as_ref().is_some_and(|session| {
            session.input.lock().is_ok_and(|mut input| {
                let dispatched = input.dispatch_pending().is_ok();
                if !input.stop_erase() || !dispatched
                    || input.text_editor().map(|active| active.focus) != Some(editor.focus)
                {
                    return false;
                }
                let Some(text) = input.editor_state().and_then(|state| state.surrounding) else {
                    return false;
                };
                let Some(suffix) = text.erase_suffix(steps) else {
                    return false;
                };
                if text.cursor() != cursor || QString::from(suffix) != *preview {
                    return false;
                }
                let length = suffix.encode_utf16().count() as i32;
                input
                    .edit_text(editor.focus, "", "", -length, length)
                    .unwrap_or(false)
                    && input.flush().is_ok()
            })
        })
    }

    fn begin_shortcut(mut self: Pin<&mut Self>) -> bool {
        let focus = self.rust().session.as_ref().and_then(|session| {
            let mut input = session.input.lock().ok()?;
            input.dispatch_pending().ok()?;
            let focus = input.text_editor()?.focus;
            input.prepare_shortcuts().ok()?;
            Some(focus)
        });
        self.as_mut().rust_mut().pending_shortcut = focus;
        focus.is_some()
    }

    fn send_shortcut(
        mut self: Pin<&mut Self>,
        key: i32,
        label: &QString,
        control: bool,
        alt: bool,
    ) -> bool {
        let Some(focus) = self.as_mut().rust_mut().pending_shortcut.take() else {
            return false;
        };
        self.rust().session.as_ref().is_some_and(|session| {
            session.input.lock().is_ok_and(|mut input| {
                input.dispatch_pending().is_ok()
                    && input.shortcut(focus, key, &label.to_string(), control, alt)
            })
        })
    }

    fn cancel_shortcut(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().pending_shortcut = None;
    }

    fn navigate_editor(&self, key: i32, count: u32) -> bool {
        let (Some(focus), Some(session)) = (self.rust().pending_key, &self.rust().session) else {
            return false;
        };
        let Some(symbol) = ffi::InputTarget::special_key(key) else {
            return false;
        };
        session.input.lock().is_ok_and(|mut input| {
            input.dispatch_pending().is_ok()
                && input.current_focus() == Some(focus)
                && (0..count.clamp(1, 12)).all(|_| {
                    input.send_key(focus, symbol, true).unwrap_or(false)
                        && input.send_key(focus, symbol, false).unwrap_or(false)
                })
                && input.flush().is_ok()
        })
    }

    fn type_text(mut self: Pin<&mut Self>, text: &QString) {
        let Some(focus) = self.as_mut().rust_mut().pending_key.take() else {
            return;
        };
        let state = self.rust();
        if let Some(session) = &state.session
            && let Ok(mut input) = session.input.lock()
            && input.dispatch_pending().is_ok()
            && input.commit_text(focus, &text.to_string()).unwrap_or(false)
        {
            let _ = input.flush();
        }
    }
}

fn read_contacts(values: &QList<QVariant>, points: &mut [Contact; MAX_CONTACTS]) -> Option<usize> {
    let len = usize::try_from(values.len()).ok()?;
    if len % 3 != 0 || len / 3 > MAX_CONTACTS {
        return None;
    }
    for index in 0..len / 3 {
        let start = (index * 3) as isize;
        let id = values.get(start)?.value::<i32>()?;
        let x = values.get(start + 1)?.value::<f64>()?;
        let y = values.get(start + 2)?.value::<f64>()?;
        if id < 0
            || !x.is_finite()
            || !y.is_finite()
            || points[..index].iter().any(|point| point.id == id)
        {
            return None;
        }
        points[index] = Contact { id, x, y };
    }
    Some(len / 3)
}

impl ffi::InputTarget {
    fn set_auto_capitalization(mut self: Pin<&mut Self>, enabled: bool) {
        if self.rust().auto_capitalization != enabled {
            self.as_mut().rust_mut().auto_capitalization = enabled;
            if let Some(method) = unsafe { ffi::QGuiApplication::input_method().as_mut() } {
                unsafe { Pin::new_unchecked(method) }.update(InputMethodQueries(0x100));
            }
        }
    }

    fn input_method_query(&self, query: InputMethodQuery) -> QVariant {
        // Qt treats an empty ImEnabled reply as an unavailable editor.
        let Some(input) = self
            .rust()
            .input
            .as_ref()
            .and_then(|input| input.lock().ok())
        else {
            return QVariant::default();
        };
        let editor = input.editor_state();
        let surrounding = editor.as_ref().and_then(|state| state.surrounding);
        match query.0 {
            0x1 => QVariant::from(&editor.is_some()), // ImEnabled
            0x8 => QVariant::from(&surrounding.map_or(0, |text| text.cursor())),
            0x10 => QVariant::from(&QString::from(surrounding.map_or("", |text| text.text()))),
            0x80 => QVariant::from(&surrounding.map_or(0, |text| text.anchor())),
            0x100 => {
                // Match the stock keyboard's disabled Qt Hunspell path.
                // Sensitive or unclassified fields cannot expose suggestions.
                let hints =
                    if let Some(state) = editor.filter(|state| state.field == FocusedField::Text) {
                        if state.auto_capitalization_hint && self.rust().auto_capitalization {
                            0x40_i32
                        } else {
                            0x44_i32
                        }
                    } else {
                        0x47_i32
                    };
                QVariant::from(&hints)
            }
            _ => QVariant::default(),
        }
    }

    unsafe fn input_method_event(self: Pin<&mut Self>, event: *mut ffi::QInputMethodEvent) {
        let Some(event) = (unsafe { event.as_ref() }) else {
            return;
        };
        self.with_focus(|input, focus| {
            input.edit_text(
                focus,
                &event.commit_string().to_string(),
                &event.preedit_string().to_string(),
                event.replacement_start(),
                event.replacement_length(),
            )
        });
    }

    unsafe fn key_press_event(mut self: Pin<&mut Self>, event: *mut ffi::QKeyEvent) {
        let Some(event) = (unsafe { event.as_ref() }) else {
            return;
        };
        let key = event.key();
        let mut pressed_key = None;
        self.with_focus(|input, focus| {
            pressed_key = Some((key, focus));
            match Self::special_key(key) {
                Some(sym) => input.send_key(focus, sym, true),
                None => Ok(false),
            }
        });
        self.as_mut().rust_mut().pressed_key = pressed_key;
    }

    unsafe fn key_release_event(mut self: Pin<&mut Self>, event: *mut ffi::QKeyEvent) {
        let Some(event) = (unsafe { event.as_ref() }) else {
            return;
        };
        let key = event.key();
        let Some((pressed_key, pressed_focus)) = self.as_mut().rust_mut().pressed_key.take() else {
            return;
        };
        if pressed_key != key {
            return;
        }
        self.with_focus(|input, focus| {
            if pressed_focus != focus {
                return Ok(false);
            }
            if let Some(sym) = Self::special_key(key) {
                return input.send_key(focus, sym, false);
            }
            // Qt Virtual Keyboard also emits text through synthetic key events.
            let text = event.text().to_string();
            if text.is_empty() || text.chars().any(char::is_control) {
                return Ok(false);
            }
            input.commit_text(focus, &text)
        });
    }

    fn special_key(key: i32) -> Option<u32> {
        let sym = match key {
            0x0100_0003 => 0xff08, // Backspace
            0x0100_0004 => 0xff0d, // Return
            0x0100_0005 => 0xff8d, // Enter
            0x0100_0007 => 0xffff, // Delete
            0x0100_0001 => 0xff09, // Tab
            0x0100_0010 => 0xff50, // Home
            0x0100_0011 => 0xff57, // End
            0x0100_0012 => 0xff51, // Left
            0x0100_0013 => 0xff52, // Up
            0x0100_0014 => 0xff53, // Right
            0x0100_0015 => 0xff54, // Down
            _ => return None,
        };
        Some(sym)
    }

    fn with_focus(
        &self,
        action: impl FnOnce(&KWinInput, FocusToken) -> Result<bool, wayland_client::backend::InvalidId>,
    ) {
        if let Some(shared) = &self.rust().input
            && let Ok(mut input) = shared.lock()
            && input.dispatch_pending().is_ok()
            && input.editor_state().is_some()
            && let Some(focus) = input.current_focus()
            && action(&input, focus).unwrap_or(false)
        {
            let _ = input.flush();
        }
    }
}

type NativeWaylandResources = (
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
);

unsafe fn dock_resources(
    window: *mut ffi::QWindow,
) -> Result<NativeWaylandResources, Box<dyn Error>> {
    let qwindow = unsafe { window.as_mut() }.ok_or("missing Qt window")?;
    let screen = qwindow.screen();
    if screen.is_null() {
        return Err("Qt did not report a target screen".into());
    }
    // Opting out of Qt's default shell role lets Rust assign the input-panel
    // role before showing the window. Qt still owns the display and surface.
    unsafe { Pin::new_unchecked(qwindow) }.create();
    let native = unsafe { ffi::QGuiApplication::platform_native_interface().as_mut() }
        .ok_or("missing Qt native interface")?;
    let mut native = unsafe { Pin::new_unchecked(native) };
    let display = unsafe {
        native
            .as_mut()
            .nativeResourceForIntegration(&QByteArray::from("display"))
    };
    let surface = unsafe {
        native
            .as_mut()
            .nativeResourceForWindow(&QByteArray::from("surface"), window)
    };
    let output = unsafe {
        native
            .as_mut()
            .nativeResourceForScreen(&QByteArray::from("output"), screen)
    };
    if display.is_null() || surface.is_null() || output.is_null() {
        return Err("Qt did not expose the Wayland display, surface and output".into());
    }
    Ok((display.cast(), surface.cast(), output.cast()))
}

unsafe fn wayland_objects(
    connection: &Connection,
    surface: *mut std::ffi::c_void,
    output: *mut std::ffi::c_void,
) -> Result<(WlSurface, WlOutput), Box<dyn Error>> {
    let surface_id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }?;
    let output_id = unsafe { ObjectId::from_ptr(WlOutput::interface(), output.cast()) }?;
    Ok((
        WlSurface::from_id(connection, surface_id)?,
        WlOutput::from_id(connection, output_id)?,
    ))
}

unsafe fn window_surface(connection: &Connection, window: *mut ffi::QWindow) -> Option<WlSurface> {
    let native = unsafe { ffi::QGuiApplication::platform_native_interface().as_mut() }?;
    let surface = unsafe {
        Pin::new_unchecked(native).nativeResourceForWindow(&QByteArray::from("surface"), window)
    };
    if surface.is_null() {
        return None;
    }
    let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
    WlSurface::from_id(connection, id).ok()
}

unsafe fn attach_window(
    window: *mut ffi::QWindow,
    has_editor: bool,
    owner: cxx_qt::CxxQtThread<ffi::NativePanel>,
) -> Result<Session, Box<dyn Error>> {
    let (display, surface, output) = unsafe { dock_resources(window) }?;

    // The guest does not close Qt's Wayland connection. Dispatch only its
    // pending events after Qt reads the display.
    let connection =
        Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
    let (surface, output) = unsafe { wayland_objects(&connection, surface, output) }?;
    let mut input = KWinInput::attach(&connection)?;
    input.dock_panel(&surface, &output)?;
    input.flush()?;

    let input = Arc::new(Mutex::new(input));
    let physical_keyboard = Arc::new(AtomicBool::new(false));
    let floating = Arc::new(AtomicBool::new(false));
    let greeter = *GREETER;
    let locked = Arc::new(AtomicBool::new(greeter));
    let dock_visible = Arc::new(AtomicBool::new(false));
    let navigation = Arc::new(AtomicU8::new(0));
    let published_lock = locked.clone();
    let published_visibility = dock_visible.clone();
    let notifier = owner.clone();
    let requests = has_editor
        .then(|| {
            kwin_dbus::start(
                &input,
                physical_keyboard.clone(),
                floating.clone(),
                move |update| {
                    if let PanelUpdate::SessionLock(locked) = &update {
                        published_lock.store(*locked, Ordering::Release);
                    }
                    if let PanelUpdate::DockVisibility(visible) = &update {
                        published_visibility.store(*visible, Ordering::Release);
                    }
                    let _ = notifier.queue(move |mut panel| match update {
                        PanelUpdate::Locale(locale) => {
                            panel.plasma_layout_changed(QString::from(locale))
                        }
                        PanelUpdate::DesktopHints(serial, hints) => {
                            panel.desktop_hints_ready(serial, keycap_list(&hints))
                        }
                        PanelUpdate::KeymapGroupChanged => panel.refresh_desktop_keycaps(),
                        PanelUpdate::PhysicalMouse(attached) => panel.physical_mouse_changed(attached),
                        PanelUpdate::StaticAvailable(available) => panel.static_available_changed(available),
                        PanelUpdate::PhysicalKeyboard(attached) => {
                            panel.typing_keyboard_changed(attached)
                        }
                        PanelUpdate::MirrorTouchpad(enabled) => {
                            panel.mirror_touchpad_changed(enabled)
                        }
                        PanelUpdate::LockClearance(height, clearance) => {
                            panel.lock_clearance_changed(height, clearance)
                        }
                        PanelUpdate::WorkArea(width, height) => {
                            panel.work_area_changed(width, height)
                        }
                        PanelUpdate::DockOutput(name) => {
                            panel.dock_output_changed(QString::from(name.as_str()))
                        }
                        PanelUpdate::WallpaperChanged => panel.wallpaper_changed(),
                        PanelUpdate::StaticOffer(id) => panel.static_offer_changed(id),
                        PanelUpdate::StaticOutput(name) => {
                            if name.is_empty() {
                                panel.as_mut().end_panel_lease();
                            }
                            panel.static_output_changed(QString::from(name.as_str()))
                        }
                        PanelUpdate::GamepadActive(active) => panel.gamepad_active_changed(active),
                        PanelUpdate::GamepadInput(focus, event) => {
                            let current = panel.session.as_ref().is_some_and(|session| {
                                session.input.lock().is_ok_and(|input| {
                                    input.current_focus() == Some(focus)
                                        && input.editor_state().is_some()
                                })
                            });
                            if current {
                                match event {
                                    GamepadEvent::Button { button, pressed } => {
                                        panel.gamepad_button(QString::from(button.name()), pressed)
                                    }
                                    GamepadEvent::Reset => panel.gamepad_reset(),
                                }
                            }
                        }
                        PanelUpdate::ShareTargets(request, revision, token, devices, text) => {
                            let labels = devices.iter().map(|name| QString::from(name.as_str())).collect();
                            panel.share_targets(request, revision, token, labels, QString::from(text.as_str()));
                        }
                        PanelUpdate::ShareResult(request, revision, token, sent) => {
                            panel.share_result(request, revision, token, sent);
                        }
                        PanelUpdate::ClipboardFiltered(request, revision, query, matches) => {
                            let rows = matches.iter()
                                .map(|(i, _)| QString::from(i.to_string().as_str()))
                                .collect();
                            let captions = matches.iter()
                                .map(|(_, text)| QString::from(text.as_str()))
                                .collect();
                            panel.clipboard_filtered(
                                request, revision, QString::from(query.as_str()), rows, captions,
                            );
                        }
                        PanelUpdate::ClipboardImages(request, revision, images) => {
                            let urls = images.iter().map(|(path, _, _)| {
                                QUrl::from_local_file(&QString::from(path.as_str())).to_qstring()
                            }).collect();
                            let sizes = images.iter().map(|(_, width, height)| {
                                QString::from(format!("{width} × {height}").as_str())
                            }).collect();
                            panel.clipboard_images(request, revision, urls, sizes);
                        }
                        PanelUpdate::ClipboardLoaded(view) => {
                            if let Some(pins) = view.save_pins {
                                let pins =
                                    pins.iter().map(|pin| QString::from(pin.as_str())).collect();
                                panel.as_mut().clipboard_pins_saved(view.request, pins);
                            }
                            let labels = view
                                .previews
                                .iter()
                                .map(|entry| QString::from(entry.as_str()))
                                .collect();
                            panel.clipboard_loaded(
                                view.request,
                                view.revision,
                                view.available,
                                view.can_clear,
                                view.pinned_count,
                                labels,
                                view.has_images,
                            );
                        }
                        PanelUpdate::GlideAlternatives(request, words) => panel.glide_alternatives(
                            request,
                            words
                                .iter()
                                .map(|word| QString::from(word.as_str()))
                                .collect(),
                        ),
                        PanelUpdate::Voice(status) => panel.voice_status_changed(status as u8),
                        PanelUpdate::ToggleFloating => panel.floating_toggle_requested(),
                        PanelUpdate::ToggleDesktop => panel.desktop_toggle_requested(),
                        PanelUpdate::SessionLock(locked) => {
                            panel.as_mut().session_lock_changed(locked);
                            // Focus may have arrived while the locker was still starting.
                            if !locked {
                                let available = panel.session.as_ref().is_some_and(|session| {
                                    !session.physical_keyboard.load(Ordering::Acquire)
                                        && session.input.lock().is_ok_and(|input| {
                                            input.text_editor().is_some()
                                        })
                                });
                                panel.clipboard_context_changed(available);
                            }
                        }
                        PanelUpdate::DockVisibility(visible) => {
                            panel.dock_visibility_changed(visible)
                        }
                        PanelUpdate::PlasmaPreferencesChanged => panel.plasma_preferences_changed(),
                        PanelUpdate::UkePreferencesChanged => panel.uke_preferences_changed(),
                        PanelUpdate::ReleaseHiddenResources => {
                            panel.as_mut().dock_buffers_idle();
                            panel.reclaim_idle_memory();
                        }
                        PanelUpdate::RecoverLockDock(focus) => {
                            let current = panel.session.as_ref().is_some_and(|session| {
                                session.input.lock().is_ok_and(|input| {
                                    input.current_focus() == Some(focus)
                                        && input.editor_state().is_some()
                                })
                            });
                            if current {
                                panel.recover_lock_dock();
                            }
                        }
                        PanelUpdate::Suggestions {
                            locale,
                            prefix,
                            words,
                        } => panel.suggestions_ready(
                            QString::from(locale.as_str()),
                            QString::from(prefix.as_str()),
                            words
                                .iter()
                                .map(|word| QString::from(word.as_str()))
                                .collect(),
                        ),
                    });
                },
            )
        })
        .flatten()
        .map(Arc::new);
    if has_editor && requests.is_none() {
        let _ = owner.queue(|panel| panel.typing_keyboard_changed(false));
    }
    let panel_requests = requests.clone();
    let physical = physical_keyboard.clone();
    let pending = input.clone();
    let navigation_configuration = navigation.clone();
    let dispatcher =
        unsafe { ffi::QAbstractEventDispatcher::event_dispatcher(std::ptr::null_mut()).as_mut() }
            .ok_or("missing Qt event dispatcher")?;
    let mut previous_privacy = (false, false);
    let mut previous_editor = None;
    let mut previous_glide = None;
    let mut previous_tools = (false, String::new(), None::<String>);
    let mut previous_mirrored = false;
    let mut previous_blur = false;
    let mut previous_terminal = false;
    let fitted = crate::static_laptop::session::fitted();
    let mut previous_static_generation = (0, 0);
    let mut inspected_context = None;
    let mut previous_commit = None;
    let dispatcher_guard = unsafe { Pin::new_unchecked(dispatcher) }.on_about_to_block(move |_| {
        let hardware = physical.load(Ordering::Acquire);
        let session_locked = locked.load(Ordering::Acquire);
        let keyboard_navigation = navigation_configuration.load(Ordering::Acquire);
        let navigation_allowed =
            keyboard_navigation & 1 != 0 && !session_locked && dock_visible.load(Ordering::Acquire);
        let (
            changed,
            active,
            commit,
            privacy,
            editor,
            tools,
            labels,
            mirrored,
            glide,
            static_generation,
            blur,
            terminal,
            key_events,
        ) = {
            let Ok(mut input) = pending.lock() else {
                return;
            };
            input.set_keyboard_navigation(navigation_allowed, keyboard_navigation & 2 != 0);
            let changed = input.dispatch_pending().is_ok_and(|count| count != 0);
            input.set_keyboard_navigation(navigation_allowed, keyboard_navigation & 2 != 0);
            let active = input.current_focus();
            let state = input.editor_state();
            let editor = active
                .zip(state.as_ref())
                .map(|(focus, state)| (focus, hardware, state.field == FocusedField::Text));
            let allowed = editor.is_some_and(|(_, hardware, text)| hardware && text);
            let touch = if !hardware && !session_locked { input.touch_context() } else { None };
            let history = touch.map(|(history, _)| history);
            let prefix = if let Some((_, word)) = touch {
                word
            } else if allowed {
                state
                    .and_then(|state| state.surrounding)
                    .and_then(|text| text.word_prefix())
                    .unwrap_or_default()
            } else {
                ""
            };
            // The dispatcher also runs on animation and idle wakeups. Only
            // retain a new prefix when the editor actually changes it.
            let tools_changed = previous_tools.0 != allowed
                || previous_tools.1 != prefix
                || previous_tools.2.as_deref() != history
                || ((hardware || touch.is_some()) && previous_editor != editor);
            let tools = tools_changed.then(|| (allowed, prefix.to_owned(), history.map(str::to_owned)));
            let labels = input.desktop_keycaps();
            (
                changed,
                active,
                input.editor_commit(),
                input.privacy_context(),
                editor,
                tools,
                labels,
                input.is_mirrored(),
                input
                    .glide_editor()
                    .filter(|_| !hardware)
                    .map(|editor| editor.focus),
                input.static_display_generation(),
                input.blur_available(),
                !session_locked && !hardware && input.terminal_editor(),
                input.take_navigation_events(),
            )
        };
        for (focus, key, pressed) in key_events {
            let _ = owner.queue(move |mut panel| {
                if panel.session.as_ref().is_some_and(|session| {
                    session.input.lock().is_ok_and(|input| {
                        input.current_focus() == Some(focus)
                            && input
                                .editor_state()
                                .is_some_and(|editor| editor.field == FocusedField::Text)
                    })
                }) {
                    panel.as_mut().navigation_key(key, pressed);
                }
            });
        }
        if previous_terminal != terminal {
            previous_terminal = terminal;
            let _ = owner.queue(move |panel| panel.terminal_context_changed(terminal));
        }
        if previous_blur != blur {
            previous_blur = blur;
            let _ = owner.queue(move |panel| panel.blur_capability_changed(blur));
        }
        if fitted
            && previous_static_generation != static_generation
            && let Some(requests) = &panel_requests
        {
            requests.send(PanelRequest::StaticDisplayChanged);
        }
        previous_static_generation = static_generation;
        let mirror_changed = previous_mirrored != mirrored;
        if (mirror_changed || previous_editor != editor)
            && let Some(requests) = &panel_requests
        {
            requests.send(PanelRequest::RefreshPresentation);
        }
        previous_mirrored = mirrored;
        if let Some(labels) = labels {
            let _ = owner.queue(move |panel| panel.desktop_keycaps_changed(keycap_list(&labels)));
        }
        if has_editor
            && let Some(active) = active
            && (inspected_context.is_none()
                || (session_locked && inspected_context != Some(active)))
        {
            inspected_context = Some(active);
            if editor.is_none()
                && let Some(requests) = &panel_requests
            {
                requests.send(PanelRequest::Refresh(active));
            }
        }
        if previous_privacy != privacy {
            let _ = owner.queue(move |panel| panel.privacy_context_changed(privacy.0, privacy.1));
            previous_privacy = privacy;
        }
        if let Some(tools) = tools {
            let allowed = tools.0;
            let prefix = QString::from(tools.1.as_str());
            let _ = owner.queue(move |panel| panel.tools_context_changed(allowed, prefix));
            previous_tools = tools;
        }
        if previous_editor != editor {
            let available = editor.is_some_and(|(_, hardware, text)| !hardware && text);
            let _ = owner.queue(move |panel| panel.clipboard_context_changed(available));
        }
        if previous_glide != glide {
            let _ = owner.queue(move |mut panel| {
                panel.as_mut().cancel_glide();
                panel.glide_context_changed(glide.is_some());
            });
            previous_glide = glide;
        }
        // KWin can renew the same input context when the greeter requests to
        // show an unmapped panel. Qt's original surface may have stalled.
        // In a login session initial focus is automatic. Only KWin can
        // distinguish it from the first deliberate tap.
        if session_locked
            && !greeter
            && !dock_visible.load(Ordering::Acquire)
            && commit != previous_commit
            && let Some((focus, _)) = commit
            && let Some(requests) = &panel_requests
        {
            requests.send(PanelRequest::RecoverLockDock(focus));
        }
        previous_commit = commit;
        if has_editor
            && (changed || previous_editor != editor)
            && let Some(input_method) = unsafe { ffi::QGuiApplication::input_method().as_mut() }
        {
            // Release the context guard before Qt queries the focused item.
            let mut input_method = unsafe { Pin::new_unchecked(input_method) };
            input_method.as_mut().update(InputMethodQueries(u32::MAX));
            // A change of privacy hints alone must not reopen a dismissed dock.
            let same_dock = matches!((previous_editor, editor),
                (Some((old, false, _)), Some((new, false, _))) if old == new);
            if previous_editor != editor && !same_dock {
                if previous_editor.is_some() {
                    input_method.as_mut().hide();
                }
                if let Some((focus, hardware, text)) = editor
                    && (!hardware || text)
                {
                    input_method.show();
                    if let Some(requests) = &panel_requests {
                        requests.send(if hardware {
                            PanelRequest::OpenTools(focus)
                        } else {
                            PanelRequest::Open(focus)
                        });
                    }
                }
            }
            previous_editor = editor;
        }
    });
    Ok(Session {
        _dispatcher: dispatcher_guard,
        input,
        window,
        display: connection,
        surface: Some(surface),
        requests,
        physical_keyboard,
        floating,
        navigation,
    })
}

fn keycap_list(labels: &[String]) -> ffi::QStringList {
    labels
        .iter()
        .map(|label| QString::from(label.as_str()))
        .collect()
}

pub fn check_panel_renderer() -> Result<(), Box<dyn Error>> {
    let _app = QGuiApplication::new();
    dedicated::renderer_check::run(|first, second, pitch| {
        ffi::probePanelTargets(first, second, pitch)
    })
}

fn use_raster_panel(greeter: bool, tablet: bool, explicit_backend: bool) -> bool {
    !explicit_backend && (greeter || !tablet)
}

#[test]
fn keep_the_gl_lease_available_and_respect_explicit_renderers() {
    assert!(!use_raster_panel(false, true, false));
    assert!(use_raster_panel(true, true, false));
    assert!(use_raster_panel(false, false, false));
    assert!(use_raster_panel(true, false, false));
    for greeter in [false, true] {
        for tablet in [false, true] {
            assert!(!use_raster_panel(greeter, tablet, true));
        }
    }
}

pub fn run_panel(qml: &Path) -> Result<i32, Box<dyn Error>> {
    if std::env::var_os("WAYLAND_SOCKET").is_none() {
        return Err("launch this panel as the compositor's input method".into());
    }
    if std::env::var_os("QT_WAYLAND_USE_BYPASSWINDOWMANAGERHINT").is_none() {
        return Err("the panel requires per-window Qt Wayland shell-role control".into());
    }
    let mut app = QGuiApplication::new();
    ffi::QGuiApplication::set_quit_on_last_window_closed(false);
    app.pin_mut().set_organization_name(&QString::from("Uke"));
    app.pin_mut()
        .set_application_name(&QString::from("Uke Plasma Keyboard"));
    app.pin_mut()
        .set_application_version(&QString::from(crate::APPLICATION_VERSION.trim()));
    if !matches!(
        ffi::QGuiApplication::platform_name().to_string().as_str(),
        "wayland" | "wayland-egl"
    ) {
        return Err("the Qt Wayland platform is required".into());
    }
    // The scene graph backend is process-wide. Only user sessions on the
    // tablet can acquire the DSI lease, which needs OpenGL even after hotplug.
    let explicit_backend = ["QT_QUICK_BACKEND", "QMLSCENE_DEVICE", "QSG_RHI_BACKEND"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|v| !v.is_empty()));
    ffi::configureKeyRendering(use_raster_panel(
        *GREETER,
        crate::static_laptop::session::fitted(),
        explicit_backend,
    ));
    let mut engine = QQmlApplicationEngine::new();
    let failed = Arc::new(AtomicBool::new(false));
    let failed_signal = failed.clone();
    let _load_guard = engine.pin_mut().on_object_creation_failed(move |_, _| {
        failed_signal.store(true, Ordering::Relaxed);
    });
    let path = qml.canonicalize()?;
    let url = QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref()));
    engine.pin_mut().load(&url);
    if failed.load(Ordering::Relaxed) {
        return Err("Qt could not load the keyboard panel".into());
    }
    Ok(app.pin_mut().exec())
}

pub(crate) fn clipboard_image_ids(database: &str, statement: &str) -> Vec<String> {
    ffi::clipboardImageIds(&QString::from(database), &QString::from(statement))
        .iter()
        .map(QString::to_string)
        .collect()
}
