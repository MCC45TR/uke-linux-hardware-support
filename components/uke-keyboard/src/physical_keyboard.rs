use std::ffi::OsStr;
use std::io;

use udev::{Device, Enumerator, MonitorBuilder, MonitorSocket};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Peripherals {
    pub keyboard: bool,
    pub mouse: bool,
}

pub(crate) struct KeyboardMonitor {
    pub socket: MonitorSocket,
    seat: String,
}

impl KeyboardMonitor {
    pub(crate) fn new() -> Option<Self> {
        let seat = std::env::var("XDG_SEAT")
            .ok()
            .filter(|name| !name.is_empty())?;
        let socket = MonitorBuilder::new()
            .ok()?
            .match_subsystem("input")
            .ok()?
            .listen()
            .ok()?;
        Some(Self { socket, seat })
    }

    pub(crate) fn seat(&self) -> &str {
        &self.seat
    }

    // A single snapshot per udev event batch avoids transiently treating
    // the consumer-control node on a Bluetooth mouse as a keyboard dock.
    pub(crate) fn connected(&self) -> io::Result<Peripherals> {
        let mut input = Enumerator::new()?;
        input.match_subsystem("input")?;
        let mut found = Peripherals::default();
        for device in input.scan_devices()? {
            if !physical_event(&device, &self.seat) {
                continue;
            }
            let flag = |name: &str| device.property_value(name) == Some(OsStr::new("1"));
            let touchpad = flag("ID_INPUT_TOUCHPAD");
            let mouse = flag("ID_INPUT_MOUSE");
            let auxiliary = flag("UKE_MOUSE_AUXILIARY");
            found.mouse |= mouse && !touchpad && !auxiliary && !flag("ID_INPUT_TOUCHSCREEN");
            found.keyboard |= flag("ID_INPUT_KEYBOARD") && !mouse_controls(
                auxiliary, mouse, touchpad,
                device.property_value("CURRENT_TAGS").or_else(|| device.property_value("TAGS")),
            );
            if found.mouse && found.keyboard {
                break;
            }
        }
        Ok(found)
    }

    pub(crate) fn devices_changed(&self) -> bool {
        let mut changed = false;
        for event in self.socket.iter() {
            changed |= event.sysname().as_encoded_bytes().starts_with(b"event");
        }
        changed
    }
}

fn physical_event(device: &Device, seat: &str) -> bool {
    if !device.sysname().as_encoded_bytes().starts_with(b"event")
        || device
            .property_value("ID_SEAT")
            .unwrap_or(OsStr::new("seat0"))
            != seat
    {
        return false;
    }

    // Bluetooth HID devices can come through UHID under /devices/virtual.
    !device
        .devpath()
        .as_encoded_bytes()
        .starts_with(b"/devices/virtual/")
        || device
            .parent()
            .is_some_and(|parent| parent.attribute_value("id/bustype") == Some(OsStr::new("0005")))
}

// A combined mouse can advertise keyboard shortcuts on the pointer itself.
// Follow the tablet's KWin policy for that node. A separate typing keyboard
// on the same receiver must still count, as must a dock with a touchpad.
fn mouse_controls(auxiliary: bool, mouse: bool, touchpad: bool, tags: Option<&OsStr>) -> bool {
    auxiliary
        || (mouse
            && !touchpad
            && tags.is_some_and(|tags| {
                tags.as_encoded_bytes()
                    .split(|byte| *byte == b':')
                    .any(|tag| tag == b"kwin-ignore-tablet-mode")
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_collections_do_not_hide_a_separate_keyboard() {
        let tags = Some(OsStr::new(":seat:kwin-ignore-tablet-mode:uaccess:"));
        assert!(mouse_controls(true, false, false, None));
        assert!(mouse_controls(false, true, false, tags));
        assert!(!mouse_controls(false, false, false, tags));
        assert!(!mouse_controls(false, true, true, tags));
        assert!(!mouse_controls(false, true, false, None));
        assert!(!mouse_controls(
            false,
            true,
            false,
            Some(OsStr::new(":kwin-ignore-tablet-mode-other:"))
        ));
    }
}
