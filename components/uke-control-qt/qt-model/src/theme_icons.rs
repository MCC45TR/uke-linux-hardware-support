// SPDX-License-Identifier: MIT

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QMap, QMapPair_QString_QVariant, QString, QVariant};

#[cxx_qt::bridge(namespace = "uq::qt")]
mod ffi {
    #[namespace = ""]
    unsafe extern "C++" {
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "C++" {
        include!("uke-control-qt-model/theme-icon-provider.h");
        #[rust_name = "has_theme_icon"]
        fn hasThemeIcon(name: &QString) -> bool;
    }

    extern "RustQt" {
        #[qobject]
        #[qproperty(QMap_QString_QVariant, names, READ, NOTIFY = changed)]
        type RustThemeIcons = super::ThemeIcons;

        #[qinvokable]
        fn refresh(self: Pin<&mut RustThemeIcons>);

        #[qsignal]
        fn changed(self: Pin<&mut RustThemeIcons>);
    }
}

#[derive(Default)]
pub struct ThemeIcons {
    names: QMap<QMapPair_QString_QVariant>,
}

impl ffi::RustThemeIcons {
    pub fn refresh(mut self: Pin<&mut Self>) {
        let mut names = QMap::default();
        for &role in STANDARD_NAMES {
            let candidates: &[&str] = match role {
                "application-menu" => &["open-menu-symbolic", role],
                "window-close" => &["window-close-symbolic", role],
                "battery-charging" => &[role, "battery-100-charging", "battery-full-charging", "battery"],
                "camera-flash" => &[role, "flashlight-on", "camera-photo"],
                _ => &[role],
            };
            let resolved = candidates.iter().copied()
                .chain(["preferences-system", "dialog-information"])
                .map(QString::from)
                .find(ffi::has_theme_icon);
            if let Some(icon) = resolved {
                names.insert_clone(&QString::from(role), &QVariant::from(&icon));
            }
        }
        self.as_mut().rust_mut().names = names;
        // A theme change can replace artwork while keeping every icon name.
        self.changed();
    }
}

const STANDARD_NAMES: &[&str] = &[
    "dialog-information", "dialog-warning", "dialog-error", "dialog-ok",
    "battery", "battery-charging", "video-display", "network-wired",
    "network-wireless", "audio-card", "audio-input-microphone", "system-software-update",
    "system-software-install", "preferences-system", "preferences-desktop", "preferences-desktop-display",
    "preferences-system-power-management", "preferences-system-time", "preferences-desktop-color",
    "camera-photo", "camera-flash", "drive-harddisk", "drive-removable-media-usb", "cpu",
    "input-touchpad", "input-gaming", "utilities-system-monitor", "utilities-terminal",
    "document-open", "document-save", "document-preview", "document-export", "document-send",
    "document-properties", "folder", "view-list-details", "view-refresh", "view-filter", "edit-find",
    "edit-clear", "configure", "system-run", "system-reboot", "system-shutdown", "system-switch-user",
    "security-high", "go-previous", "go-next", "media-playback-stop", "application-menu", "window-close",
];
