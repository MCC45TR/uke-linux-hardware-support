//! Explicit, single-recipient text sharing. Never change the system clipboard.
use crate::kwin_dbus::TIMEOUT;
use dbus::blocking::Connection;
use std::collections::HashMap;
use std::time::Instant;

const SERVICE: &str = "org.kde.kdeconnect";
const DAEMON: &str = "org.kde.kdeconnect.daemon";
const ROOT: &str = "/modules/kdeconnect";

struct Device {
    id: String,
    name: String,
}

pub(crate) struct Offer {
    pub token: u32,
    pub row: usize,
    owner: String,
    devices: Vec<Device>,
}

fn owner(bus: &Connection) -> Option<String> {
    let (name,): (String,) = bus
        .with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", TIMEOUT)
        .method_call("org.freedesktop.DBus", "GetNameOwner", (SERVICE,))
        .ok()?;
    Some(name)
}

fn available(bus: &Connection, dest: &str) -> Option<HashMap<String, String>> {
    let (devices,): (HashMap<String, String>,) = bus
        .with_proxy(dest, ROOT, TIMEOUT)
        .method_call(DAEMON, "deviceNames", (true, true))
        .ok()?;
    Some(devices)
}

fn valid(id: &str, name: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.trim().is_empty()
        && name.len() <= 256
        && !name.chars().any(char::is_control)
}

fn supports_text(bus: &Connection, dest: &str, id: &str) -> bool {
    let path = format!("{ROOT}/devices/{id}");
    let supported: Result<(bool,), _> = bus.with_proxy(dest, path, TIMEOUT).method_call(
        "org.kde.kdeconnect.device",
        "hasPlugin",
        ("kdeconnect_share",),
    );
    matches!(supported, Ok((true,)))
}

impl Offer {
    pub fn load(bus: &Connection, token: u32, row: usize) -> Option<Self> {
        // Do not start a disabled daemon or keep a listener running while idle.
        let owner = owner(bus)?;
        let start = Instant::now();
        let mut devices: Vec<_> = available(bus, &owner)?
            .into_iter()
            .take_while(|_| start.elapsed() < TIMEOUT)
            .filter(|(id, name)| valid(id, name) && supports_text(bus, &owner, id))
            .map(|(id, name)| Device { id, name })
            .collect();
        devices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        Some(Self {
            token,
            row,
            owner,
            devices,
        })
    }

    pub fn labels(&self) -> Vec<String> {
        self.devices
            .iter()
            .map(|d| {
                if self
                    .devices
                    .iter()
                    .any(|other| d.name == other.name && d.id != other.id)
                {
                    format!("{} · {}", d.name, d.id)
                } else {
                    d.name.clone()
                }
            })
            .collect()
    }

    pub fn submit(
        &self,
        bus: &Connection,
        index: u32,
        text: &str,
        eligible: impl FnOnce() -> bool,
    ) -> bool {
        let Some(target) = self.devices.get(index as usize) else {
            return false;
        };
        // A reordering, rename or daemon replacement must never redirect a send.
        if owner(bus).as_ref() != Some(&self.owner)
            || !available(bus, &self.owner)
                .is_some_and(|now| now.get(&target.id) == Some(&target.name))
            || !supports_text(bus, &self.owner, &target.id)
            || !eligible()
        {
            return false;
        }
        let path = format!("{ROOT}/devices/{}/share", target.id);
        let result: Result<(), _> = bus
            .with_proxy(self.owner.as_str(), path, TIMEOUT)
            .method_call("org.kde.kdeconnect.device.share", "shareText", (text,));
        result.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_device_path_segments_and_readable_names() {
        assert!(valid("pixel_1", "Telefon 📱"));
        for id in ["", "a/b", "x.1", "../share"] {
            assert!(!valid(id, "PC"));
        }
        assert!(!valid("a", " \t"));
        assert!(!valid("a", "PC\nPhone"));
    }

    #[test]
    fn equal_names_have_distinct_labels() {
        let devices = [("one", "PC"), ("two", "PC"), ("three", "Phone")]
            .map(|(id, name)| Device {
                id: id.into(),
                name: name.into(),
            })
            .into();
        let offer = Offer {
            token: 1,
            row: 0,
            owner: ":1.1".into(),
            devices,
        };
        assert_eq!(offer.labels(), ["PC · one", "PC · two", "Phone"]);
    }
}
