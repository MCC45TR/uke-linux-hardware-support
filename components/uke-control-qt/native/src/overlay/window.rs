// SPDX-License-Identifier: MIT

use super::{session::{OverlaySession, SessionEvent}, OverlayEffect};
use crate::display_cadence::{FrameEvent, Monitor};
use std::{ffi::c_void, ptr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Phase {
    NoPanel,
    Waiting,
    Measuring,
    Stopped,
    Inactive,
}

impl Phase {
    fn for_frame(frame: FrameEvent) -> Option<(Self, u32)> {
        match frame {
            FrameEvent::Idle | FrameEvent::Retry => None,
            FrameEvent::Rate(rate) => Some((Self::Measuring, rate)),
            FrameEvent::Stopped => Some((Self::Stopped, 0)),
            FrameEvent::Inactive => Some((Self::Inactive, 0)),
        }
    }

    fn ends_monitoring(self) -> bool { matches!(self, Self::Stopped | Self::Inactive) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ModeLabel { Unknown, ActiveVrr, InactiveVrr, NominalOnly }

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Update {
    phase: Phase,
    mode: ModeLabel,
    frequency: u32,
    nominal: u32,
}

impl Update {
    fn new(phase: Phase, frequency: u32, (nominal, vrr): (u32, Option<bool>)) -> Self {
        let mode = match vrr {
            Some(true) => ModeLabel::ActiveVrr,
            Some(false) => ModeLabel::InactiveVrr,
            None if nominal != 0 => ModeLabel::NominalOnly,
            None => ModeLabel::Unknown,
        };
        Self { phase, mode, frequency, nominal }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Input { Start, OutputsChanged, SessionReady, FrameReady }

impl Input {
    fn decode(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Start),
            1 => Some(Self::OutputsChanged),
            2 => Some(Self::SessionReady),
            3 => Some(Self::FrameReady),
            _ => None,
        }
    }
}

/// Synchronous presentation operations, lent during one dispatch on the GUI thread.
#[repr(C)]
pub struct Toolkit {
    context: *mut c_void,
    watch_panel: extern "C" fn(*mut c_void, i32),
    display: extern "C" fn(*mut c_void, Update),
    quit: extern "C" fn(*mut c_void),
}

pub struct Window {
    monitor: Option<Monitor>,
    effect: Option<OverlayEffect>,
    session: OverlaySession,
}

impl Window {
    fn detach_panel(&mut self, toolkit: &Toolkit) {
        if self.monitor.is_some() {
            // Disable the toolkit's watcher before closing a descriptor that can be reused.
            (toolkit.watch_panel)(toolkit.context, -1);
            self.monitor = None;
        }
    }

    fn scan(&mut self, toolkit: &Toolkit) {
        self.detach_panel(toolkit);
        self.monitor = Monitor::open();
        let update = match &self.monitor {
            Some(monitor) => {
                (toolkit.watch_panel)(toolkit.context, monitor.fd());
                Update::new(Phase::Waiting, 0, monitor.mode())
            }
            None => Update::new(Phase::NoPanel, 0, (0, None)),
        };
        (toolkit.display)(toolkit.context, update);
    }

    fn read(&mut self, toolkit: &Toolkit) {
        let Some(frame) = self.monitor.as_mut().map(Monitor::read) else { return };
        let Some((phase, frequency)) = Phase::for_frame(frame) else { return };
        if phase.ends_monitoring() {
            self.detach_panel(toolkit);
        }
        let mode = self.monitor.as_ref().map_or((0, None), Monitor::mode);
        (toolkit.display)(toolkit.context, Update::new(phase, frequency, mode));
    }

    fn dispatch(&mut self, input: Input, toolkit: &Toolkit) {
        match input {
            Input::Start => {
                self.effect = OverlayEffect::acquire();
                self.scan(toolkit);
            }
            Input::OutputsChanged => self.scan(toolkit),
            Input::FrameReady => self.read(toolkit),
            Input::SessionReady => match self.session.take() {
                SessionEvent::NoEvent => {},
                SessionEvent::ScreenAwake => self.scan(toolkit),
                SessionEvent::Quit => (toolkit.quit)(toolkit.context),
            },
        }
    }
}

#[repr(C)]
pub struct Open {
    window: *mut Window,
    status: i32,
}

#[no_mangle]
pub extern "C" fn uke_qt_overlay_window_open(wayland: bool) -> Open {
    if !wayland || unsafe { libc::geteuid() } == 0 {
        return Open { window: ptr::null_mut(), status: 77 };
    }
    let Ok(session) = OverlaySession::open() else {
        return Open { window: ptr::null_mut(), status: 69 };
    };
    let window = Window { monitor: None, effect: None, session };
    Open { window: Box::into_raw(Box::new(window)), status: 0 }
}

#[no_mangle]
pub extern "C" fn uke_qt_overlay_window_session_fd(window: &Window) -> i32 { window.session.fd() }

/// # Safety
/// The GUI thread owns the window and live callbacks during this call. Callbacks must not
/// reenter dispatch or destroy the window while its state is borrowed.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_overlay_window_dispatch(window: &mut Window, code: u32, toolkit: &Toolkit) {
    if let Some(input) = Input::decode(code) {
        window.dispatch(input, toolkit);
    }
}

/// # Safety
/// Drop a returned window once, after removing both of its socket notifiers on the GUI thread.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_overlay_window_drop(window: *mut Window) {
    if !window.is_null() { drop(unsafe { Box::from_raw(window) }); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_declared_gui_events_are_dispatched() {
        for (code, expected) in [Input::Start, Input::OutputsChanged, Input::SessionReady, Input::FrameReady]
            .into_iter().enumerate()
        {
            assert_eq!(Input::decode(code as u32), Some(expected));
        }
        for code in [4, 5, 256, 1 << 31, u32::MAX] {
            assert_eq!(Input::decode(code), None);
        }
    }

    #[test]
    fn overlay_keeps_noop_frames_quiet_and_detaches_only_after_terminal_events() {
        for frame in [FrameEvent::Retry, FrameEvent::Idle] {
            assert_eq!(Phase::for_frame(frame), None);
        }
        let (phase, frequency) = Phase::for_frame(FrameEvent::Rate(120)).unwrap();
        assert_eq!((phase, frequency), (Phase::Measuring, 120));
        assert!(!phase.ends_monitoring());
        for frame in [FrameEvent::Stopped, FrameEvent::Inactive] {
            let (phase, frequency) = Phase::for_frame(frame).unwrap();
            assert!(phase.ends_monitoring());
            assert_eq!(frequency, 0);
        }
    }

    #[test]
    fn overlay_preserves_nominal_mode_labels_and_checks_platform_before_opening_a_session() {
        for (mode, expected) in [((144, Some(true)), ModeLabel::ActiveVrr),
            ((60, Some(false)), ModeLabel::InactiveVrr), ((120, None), ModeLabel::NominalOnly),
            ((0, None), ModeLabel::Unknown)]
        {
            let update = Update::new(Phase::Measuring, 55, mode);
            assert_eq!(update.mode, expected);
            assert_eq!((update.frequency, update.nominal), (55, mode.0));
        }
        let refused = uke_qt_overlay_window_open(false);
        assert!(refused.window.is_null());
        assert_eq!(refused.status, 77);
    }
}
