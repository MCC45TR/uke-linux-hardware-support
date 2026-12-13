use std::collections::BTreeSet;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::time::{Duration, Instant};

use wayland_client::protocol::wl_keyboard::WlKeyboard;
use wayland_client::protocol::wl_seat::WlSeat;
use xkbcommon::xkb;

use crate::gestures::{Contact, Gestures};
use crate::touchpad::{MotionRemainder, PadAction, Touchpad};

const MODIFIER_KEYS: [u32; 8] = [29, 42, 54, 56, 97, 100, 125, 126];

mod protocol {
    use wayland_client;

    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        wayland_scanner::generate_interfaces!("protocols/fake-input.xml");
    }

    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/fake-input.xml");
}

pub(crate) use protocol::org_kde_kwin_fake_input::OrgKdeKwinFakeInput as KWinDesktopDevice;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DesktopInputMode {
    Floating,
    Mirror,
    Static,
}

pub(crate) struct DesktopInput {
    pub(crate) mode: DesktopInputMode,
    device: KWinDesktopDevice,
    pub(crate) keyboard: Option<(WlSeat, WlKeyboard)>,
    keys: BTreeSet<u32>,
    buttons: BTreeSet<u32>,
    keycaps: Vec<Vec<String>>,
    shown_group: Option<u32>,
    touchpad: Touchpad,
    gestures: Gestures,
    typing_at: Option<Instant>,
    pad_drag: bool,
    contact_count: usize,
    finger_id: Option<i32>,
    motion: MotionRemainder,
    wheel: MotionRemainder,
    edge: (f64, f64),
}

impl DesktopInput {
    pub(crate) fn new(
        mode: DesktopInputMode,
        device: KWinDesktopDevice,
        keyboard: Option<(WlSeat, WlKeyboard)>,
    ) -> Self {
        let reason = match mode {
            DesktopInputMode::Floating => "Floating PC keyboard and touchpad",
            DesktopInputMode::Mirror => "On-screen touchpad for mirrored displays",
            DesktopInputMode::Static => "Tablet keyboard and touchpad for the external display",
        };
        device.authenticate("Uke Plasma Keyboard".into(), reason.into());
        Self {
            mode,
            device,
            keyboard,
            keys: BTreeSet::new(),
            buttons: BTreeSet::new(),
            keycaps: Vec::new(),
            shown_group: None,
            touchpad: Touchpad::default(),
            gestures: Gestures::new(),
            typing_at: None,
            pad_drag: false,
            contact_count: 0,
            finger_id: None,
            motion: MotionRemainder::default(),
            wheel: MotionRemainder::default(),
            edge: (0.0, 0.0),
        }
    }

    pub(crate) fn key(&mut self, code: u32, pressed: bool) {
        if self.mode != DesktopInputMode::Mirror
            && (1..=248).contains(&code)
            && change(&mut self.keys, code, pressed)
        {
            self.device.keyboard_key(code, u32::from(pressed));
            if !MODIFIER_KEYS.contains(&code) {
                self.typing_at = Some(Instant::now());
            }
        }
    }

    pub(crate) fn shortcut(&mut self, code: u32) {
        if !matches!(code, 46 | 47) || self.keys.contains(&code) {
            return;
        }
        let ctrl = !(self.keys.contains(&29) || self.keys.contains(&97));
        if ctrl {
            self.key(29, true);
        }
        self.key(code, true);
        self.key(code, false);
        if ctrl {
            self.key(29, false);
        }
    }

    pub(crate) fn button(&mut self, code: u32, pressed: bool) {
        if code == 272 && !pressed && !self.pad_drag {
            self.edge = (0.0, 0.0);
        }
        if (272..=274).contains(&code)
            && change(&mut self.buttons, code, pressed)
            && (code != 272 || !self.pad_drag)
        {
            self.device.button(code, u32::from(pressed));
        }
    }

    pub(crate) fn move_pointer(&mut self, x: f64, y: f64) {
        if let Some((x, y)) = deltas(x, y) {
            let (x, y) = self.motion.take(x, y);
            if x != 0.0 || y != 0.0 {
                self.device.pointer_motion(x, y);
            }
        }
    }

    pub(crate) fn scroll(&mut self, x: f64, y: f64) {
        if let Some((x, y)) = deltas(x, y) {
            let (x, y) = self.wheel.take(x, y);
            if y != 0.0 {
                self.device.axis(0, y); // wl_pointer.axis.vertical_scroll
            }
            if x != 0.0 {
                self.device.axis(1, x); // wl_pointer.axis.horizontal_scroll
            }
        }
    }

    pub(crate) fn update_keymap(&mut self, fd: OwnedFd, size: u32) {
        self.keycaps = read_keycaps(fd, size).unwrap_or_default();
        self.shown_group = None;
    }

    pub(crate) fn group_keycaps(&mut self, group: u32) -> Option<Vec<String>> {
        if self.shown_group.replace(group) == Some(group) {
            return None;
        }
        Some(
            self.keycaps
                .get(group as usize)
                .cloned()
                .unwrap_or_default(),
        )
    }

    pub(crate) fn pad_status(&self) -> u32 {
        u32::from(self.touchpad.waiting_for_retouch()) |
            (u32::from(self.edge != (0.0, 0.0)) << 1) |
            (u32::from(self.buttons.is_empty() && self.touchpad.can_hold()) << 2) |
            (u32::from(self.touchpad.tap_held()) << 3)
    }

    pub(crate) fn hold_touch(&mut self) {
        if self.buttons.is_empty() && self.touchpad.hold() {
            self.drag(true);
        }
    }

    pub(crate) fn edge_frame(&mut self, seconds: f64) -> bool {
        if !(self.pad_drag || self.buttons.contains(&272)) || self.edge == (0.0, 0.0) || !seconds.is_finite() {
            return false;
        }
        let dt = seconds.clamp(0.0, 0.05);
        self.move_pointer(self.edge.0 * dt, self.edge.1 * dt);
        true
    }

    pub(crate) fn touch(
        &mut self,
        contacts: &[Contact],
        width: f64,
        height: f64,
        palm_guard: bool,
        natural: bool,
        speed: f64,
    ) {
        let now = Instant::now();
        let guarded = palm_guard
            && self
                .typing_at
                .is_some_and(|when| now.duration_since(when) < Duration::from_millis(180))
            && !MODIFIER_KEYS.iter().any(|code| self.keys.contains(code));
        self.edge = (0.0, 0.0);
        let id = if let [point] = contacts { Some(point.id) } else { None };
        let replaced = self.finger_id.is_some() && id.is_some() && id != self.finger_id;
        self.finger_id = id;
        if replaced {
            self.touchpad.rebase();
        }
        if (contacts.len() != self.contact_count || replaced) && !guarded {
            // KWin hides the cursor on every physical touch-down. Reassert
            // pointer input immediately without changing the hit position.
            self.device.pointer_motion(0.0, 0.0);
        }
        self.contact_count = contacts.len();
        if self.gestures.update(contacts, width, height, guarded) {
            self.cancel_basic_touch();
            return;
        }
        let fingers = contacts.len() as u32;
        let (x, y) = contacts
            .iter()
            .fold((0.0, 0.0), |(x, y), point| (x + point.x, y + point.y));
        let count = f64::from(fingers.max(1));
        let speed = if speed.is_finite() {
            speed.clamp(0.4, 3.0)
        } else {
            1.0
        };
        match self
            .touchpad
            .update(fingers, x / count, y / count, guarded, now)
        {
            PadAction::Idle => {}
            PadAction::Move(x, y) => self.move_pointer(x * speed, y * speed),
            PadAction::Scroll(x, y) => {
                let sign = if natural { -1.0 } else { 1.0 };
                self.scroll(x * sign, y * sign);
            }
            PadAction::Tap(button) => {
                if !self.buttons.contains(&button) && (button != 272 || !self.pad_drag) {
                    self.device.button(button, 1);
                    self.device.button(button, 0);
                }
            }
            PadAction::Drag(pressed) => self.drag(pressed),
            PadAction::FinishDoubleTap => {
                self.drag(false);
                if !self.buttons.contains(&272) {
                    self.device.button(272, 1);
                    self.device.button(272, 0);
                }
            }
        }
        let (vx, vy) = self.touchpad.edge_velocity(width, height, self.buttons.contains(&272));
        self.edge = (vx * speed, vy * speed);
    }

    // A hardware keyboard can take over while a virtual modifier or a pad
    // button is held. End the old contact before the surface changes size.
    pub(crate) fn reset_layout(&mut self) {
        self.cancel_touch();
        for key in std::mem::take(&mut self.keys) {
            self.device.keyboard_key(key, 0);
        }
        for button in std::mem::take(&mut self.buttons) {
            self.device.button(button, 0);
        }
        self.typing_at = None;
    }

    pub(crate) fn cancel_touch(&mut self) {
        self.contact_count = 0;
        self.finger_id = None;
        self.edge = (0.0, 0.0);
        self.gestures.cancel();
        self.cancel_basic_touch();
    }

    fn cancel_basic_touch(&mut self) {
        if self.touchpad.cancel() == PadAction::Drag(false) {
            self.drag(false);
        }
    }

    fn drag(&mut self, pressed: bool) {
        if std::mem::replace(&mut self.pad_drag, pressed) != pressed && !self.buttons.contains(&272)
        {
            self.device.button(272, u32::from(pressed));
        }
    }
}

impl Drop for DesktopInput {
    fn drop(&mut self) {
        if let Some((seat, keyboard)) = &self.keyboard {
            keyboard.release();
            seat.release();
        }
        // KWin releases this device's held inputs when destroying the resource.
        self.device.destroy();
    }
}

pub(crate) fn read_keycaps(fd: OwnedFd, size: u32) -> Option<Vec<Vec<String>>> {
    if !(2..=4 * 1024 * 1024).contains(&size) {
        return None;
    }
    let mut source = vec![0; size as usize];
    std::fs::File::from(fd).read_exact_at(&mut source, 0).ok()?;
    if source.pop() != Some(0) {
        return None;
    }
    let text = String::from_utf8(source).ok()?;
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let map = xkb::Keymap::new_from_string(
        &context,
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )?;
    // QML indexes the resulting list by evdev position and level.
    Some(
        (0..map.num_layouts())
            .map(|layout| {
                (0u32..=86)
                    .flat_map(|code| {
                        (0..4).map({
                            let map = &map;
                            move |level| {
                                map.key_get_syms_by_level((code + 8).into(), layout, level)
                                    .first()
                                    .map(|sym| xkb::keysym_to_utf8(*sym))
                                    .filter(|label| {
                                        !label.is_empty() && !label.chars().any(char::is_control)
                                    })
                                    .unwrap_or_default()
                            }
                        })
                    })
                    .collect()
            })
            .collect(),
    )
}

fn change(held: &mut BTreeSet<u32>, code: u32, pressed: bool) -> bool {
    if pressed {
        held.insert(code)
    } else {
        held.remove(&code)
    }
}

fn deltas(x: f64, y: f64) -> Option<(f64, f64)> {
    (x.is_finite() && y.is_finite() && (x != 0.0 || y != 0.0))
        .then(|| (x.clamp(-2048.0, 2048.0), y.clamp(-2048.0, 2048.0)))
}
