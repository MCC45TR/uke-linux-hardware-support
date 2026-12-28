// SPDX-License-Identifier: MIT
use super::tr;
use adw::{gio, glib, gtk, prelude::*};
use serde_json::Value;
use std::{fs, io::Read};

#[derive(Debug, PartialEq, Default, Clone, Copy)]
enum Connection {
    #[default]
    Unknown,
    Disconnected,
    Connected(Option<u8>),
}

impl Connection {
    fn label(self) -> String {
        match self {
            Self::Unknown => tr("Unavailable", "Bilgi alınamadı").into(),
            Self::Disconnected => tr("Disconnected", "Bağlı değil").into(),
            Self::Connected(None) => tr("Connected", "Bağlı").into(),
            Self::Connected(Some(level)) => {
                if super::turkish() {
                    format!("Bağlı · %{level}")
                } else {
                    format!("Connected · {level}%")
                }
            }
        }
    }
}

fn pen_status(data: &[u8]) -> Connection {
    let Ok(status) = serde_json::from_slice::<Value>(data) else {
        return Connection::Unknown;
    };
    if status["schema"] != "org.uke.control.battery.focus-pen.v1" {
        return Connection::Unknown;
    }
    match status["connected"].as_bool() {
        Some(true) => Connection::Connected(
            status["percentage"]
                .as_u64()
                .filter(|v| *v <= 100)
                .map(|v| v as u8),
        ),
        Some(false) => Connection::Disconnected,
        _ => Connection::Unknown,
    }
}

fn read_pen() -> Connection {
    super::helper::status("/usr/bin/ukectl", &["battery", "pen", "--json"])
        .map(|out| pen_status(out.as_bytes()))
        .unwrap_or_default()
}

fn keyboard_status(health: &str) -> Connection {
    // The input device itself also exists with an empty connector.
    match health.lines().find(|line| line.starts_with("attached=")) {
        Some("attached=1") => Connection::Connected(None),
        Some("attached=0") => Connection::Disconnected,
        _ => Connection::Unknown,
    }
}

fn read_keyboard() -> Connection {
    let Ok(nodes) = fs::read_dir("/sys/bus/i2c/drivers/hid-nanosic-uke") else {
        return Connection::Unknown;
    };
    let mut state = Connection::Unknown;
    for node in nodes
        .flatten()
        .filter(|n| n.file_name().as_encoded_bytes().ends_with(b"-004c"))
    {
        let mut health = String::new();
        if fs::File::open(node.path().join("bridge_health"))
            .and_then(|file| file.take(512).read_to_string(&mut health))
            .is_ok()
        {
            match keyboard_status(&health) {
                Connection::Connected(_) => return Connection::Connected(None),
                Connection::Disconnected => state = Connection::Disconnected,
                _ => (),
            }
        }
    }
    state
}

pub(super) fn append(body: &gtk::Box) {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Accessories", "Aksesuarlar"))
        .build();
    let refresh = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text(tr("Refresh accessories", "Aksesuarları yenile"))
        .css_classes(["flat"])
        .build();
    group.set_header_suffix(Some(&refresh));
    let keyboard = adw::ActionRow::builder()
        .title(tr("Pogo keyboard", "Pogo klavye"))
        .build();
    let pen = adw::ActionRow::builder().title("Focus Pen").build();
    group.add(&keyboard);
    group.add(&pen);
    body.append(&group);
    // Read once per visit or explicit refresh. No timer or persistent bus watch.
    refresh.connect_clicked(move |button| {
        if !button.is_sensitive() {
            return;
        }
        button.set_sensitive(false);
        for row in [&keyboard, &pen] {
            row.set_subtitle(tr("Checking…", "Denetleniyor…"));
        }
        let (keyboard, pen, button) = (keyboard.downgrade(), pen.downgrade(), button.downgrade());
        glib::spawn_future_local(async move {
            let (keys, stylus) = gio::spawn_blocking(|| (read_keyboard(), read_pen()))
                .await
                .unwrap_or_default();
            if let (Some(keyboard), Some(pen), Some(button)) =
                (keyboard.upgrade(), pen.upgrade(), button.upgrade())
            {
                keyboard.set_subtitle(&keys.label());
                pen.set_subtitle(&stylus.label());
                button.set_sensitive(true);
            }
        });
    });
    refresh.emit_clicked();
}

#[cfg(test)]
mod tests {
    use super::*;
    use Connection::*;

    #[test]
    fn require_explicit_attachment() {
        assert_eq!(keyboard_status("attached=1\nframes=0"), Connected(None));
        assert_eq!(keyboard_status("attached=0\n"), Disconnected);
        for bad in ["", "not_attached=1", "attached=11", "attached=yes"] {
            assert_eq!(keyboard_status(bad), Unknown);
        }
    }

    #[test]
    fn distinguish_unknown_and_empty_battery() {
        let parse = |attached: &str, level: &str| {
            pen_status(
            format!(r#"{{"schema":"org.uke.control.battery.focus-pen.v1","connected":{attached},"percentage":{level}}}"#).as_bytes())
        };
        assert_eq!(parse("true", "0"), Connected(Some(0)));
        assert_eq!(parse("true", "100"), Connected(Some(100)));
        assert_eq!(parse("true", "101"), Connected(None));
        for v in ["255", "-1", "10.5", "\"50\""] {
            let status = parse("true", v);
            assert_eq!(status, Connected(None));
            assert!(!status.label().contains('%'));
        }
        assert_eq!(
            parse("true", "35").label(),
            tr("Connected · 35%", "Bağlı · %35")
        );
        assert_eq!(parse("true", "null"), Connected(None));
        assert_eq!(parse("false", "90"), Disconnected);
        assert!(!parse("false", "90").label().contains('%'));
        assert_eq!(parse("null", "90"), Unknown);
        assert_eq!(parse("null", "null"), Unknown);
        assert_eq!(pen_status(br#"{"connected":true}"#), Unknown);
    }
}
