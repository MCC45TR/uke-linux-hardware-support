#[cfg(feature = "qt-panel")]
mod clipboard;
#[cfg(feature = "qt-panel")]
mod clipboard_share;
#[cfg(feature = "qt-panel")]
mod desktop_input;
#[cfg(feature = "qt-panel")]
mod gamepad;
#[cfg(feature = "qt-panel")]
mod gestures;
#[cfg(feature = "qt-panel")]
mod glide;
pub mod input;
#[cfg(feature = "qt-panel")]
mod kwin_dbus;
#[cfg(feature = "qt-panel")]
pub use kwin_dbus::{toggle_desktop, toggle_floating};
#[cfg(feature = "qt-panel")]
mod layout;
#[cfg(feature = "qt-panel")]
mod output_topology;
#[cfg(feature = "qt-panel")]
mod physical_keyboard;
pub mod presentation;
pub mod static_laptop;
#[cfg(feature = "qt-panel")]
mod qt_panel;
#[cfg(feature = "qt-panel")]
mod suggestions;
#[cfg(feature = "qt-panel")]
mod spelling;
#[cfg(feature = "qt-panel")]
mod touchpad;
#[cfg(feature = "qt-panel")]
mod voice;
pub mod wayland;

pub const APPLICATION_VERSION: &str = include_str!("../VERSION");

#[cfg(feature = "qt-panel")]
pub use qt_panel::{check_panel_renderer, run_panel};

#[cfg(feature = "qt-panel")]
use kwin_dbus::{TIMEOUT, release_free_pages};
