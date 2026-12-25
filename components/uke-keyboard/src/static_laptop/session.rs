use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::desktop_input::DesktopInputMode;
use crate::gamepad::ActiveSession;
use crate::kwin_dbus::PanelUpdate;
use crate::wayland::KWinInput;

use super::{
    LaptopAdmission, LaptopPolicy, LaptopTransition, MotionLease, boot_time_us,
};
use super::panel::{self, PanelPreference};

const MOTION_RETRY: Duration = Duration::from_millis(500);
const MOTION_ATTEMPTS: u8 = 5;

pub(crate) fn fitted() -> bool {
    std::fs::read("/sys/firmware/devicetree/base/compatible").is_ok_and(|brands| {
        brands
            .split(|byte| *byte == 0)
            .any(|brand| brand == b"xiaomi,uke")
    })
}

#[derive(Default)]
pub(crate) struct StaticEvents {
    pub(crate) session: bool,
    pub(crate) motion: bool,
}

#[cfg_attr(test, derive(Default))]
pub(crate) struct StaticSession {
    seat: String,
    invitation: Invitation,
    policy: LaptopPolicy,
    local_session: Option<ActiveSession>,
    local_attempted: bool,
    local_active: bool,
    motion: Option<MotionLease>,
    motion_attempts: u8,
    retry_motion: Option<Instant>,
    dedicated: bool,
    pad_with_keyboard: bool,
    manual_session: bool,
    reoffer_after_lock: bool,
    manual_pad: bool,
    pub(crate) available: bool,
}

impl StaticSession {
    pub(crate) fn new(seat: &str) -> Option<Self> {
        (!seat.is_empty() && fitted()).then(|| Self {
            seat: seat.into(),
            invitation: Invitation::default(),
            policy: LaptopPolicy::default(),
            local_session: None,
            local_attempted: false,
            local_active: false,
            motion: None,
            motion_attempts: 0,
            retry_motion: None,
            dedicated: false,
            pad_with_keyboard: false,
            manual_session: false,
            reoffer_after_lock: false,
            manual_pad: false,
            available: false,
        })
    }

    pub(crate) fn configure_pad(&mut self, enabled: bool) {
        self.pad_with_keyboard = enabled;
    }

    pub(crate) fn request_entry(&mut self, keyboard: Option<bool>) -> bool {
        if self.available && !self.dedicated && keyboard.is_some() {
            // An earlier connection failure leaves no session fd to wake us.
            // Retry on user action, preserving any live lease and backoff.
            if self.local_session.is_none() {
                self.local_attempted = false;
            }
            if self.motion.is_none() && self.motion_attempts == MOTION_ATTEMPTS {
                self.motion_attempts = 0;
            }
            self.manual_session = true;
            self.manual_pad = keyboard == Some(true);
            self.policy.request_entry();
            return true;
        }
        false
    }

    pub(crate) fn keep_pad(&self) -> bool {
        self.dedicated && (self.pad_with_keyboard || self.manual_pad)
    }

    pub(crate) fn normal_keyboard(&mut self) {
        self.manual_session = false;
        self.reoffer_after_lock = false;
        self.manual_pad = false;
        self.policy.normal_keyboard();
    }

    pub(crate) fn active(&self) -> bool {
        self.dedicated
    }

    pub(crate) fn answer(&mut self, id: u32, allow: bool) {
        if self.invitation.answer(id, allow) && !allow {
            self.normal_keyboard();
        }
    }

    pub(crate) fn session_fd(&self) -> Option<BorrowedFd<'_>> {
        self.local_session.as_ref().map(AsFd::as_fd)
    }

    pub(crate) fn motion_fd(&self) -> Option<BorrowedFd<'_>> {
        self.motion.as_ref().map(AsFd::as_fd)
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        let expiry = self.policy.fresh_until_us().and_then(|expiry| {
            let remaining = expiry.checked_sub(boot_time_us())?;
            Some(Instant::now() + Duration::from_micros(remaining))
        });
        [self.retry_motion, expiry]
            .into_iter()
            .flatten()
            .min()
    }

    pub(crate) fn update(
        &mut self,
        input: &Mutex<KWinInput>,
        unlocked: bool,
        keyboard: Option<bool>,
        floating: bool,
        events: &StaticEvents,
    ) -> Option<PanelUpdate> {
        // Losing the desktop DSI is expected during a lease. Only unplugging
        // the external display clears a dismissal for this connection.
        let (external, tablet) = input.lock().map_or((false, false), |input| {
            (input.active_output("DP-1"), input.active_output("DSI-1"))
        });
        let preference = panel::preference();
        let usable = unlocked && external && (self.dedicated || tablet) && !floating
            && keyboard.is_some() && preference != PanelPreference::Off;
        self.available = usable && !self.dedicated;
        // Preserve only the request for an already running manual session.
        // A lock always revokes the lease, seat and previous consent. Offer
        // again only after unlock, fresh posture and both outputs returning.
        if !unlocked && self.dedicated && self.manual_session {
            self.reoffer_after_lock = true;
        }
        if !external || floating || preference == PanelPreference::Off {
            self.reoffer_after_lock = false;
        }
        if !usable && !self.reoffer_after_lock {
            self.manual_session = false;
            self.manual_pad = false;
        }
        if usable {
            self.reoffer_after_lock = false;
        }
        let pad = self.pad_with_keyboard || self.manual_pad;
        let candidate = usable && (preference == PanelPreference::Auto || self.manual_session)
            && !self.policy.dismissed() && (keyboard == Some(false) || pad);
        if !candidate {
            self.local_session = None;
            self.local_active = false;
            self.local_attempted = false;
        } else if !self.local_attempted {
            self.local_attempted = true;
            self.local_session = ActiveSession::connect(&self.seat);
            self.local_active = self
                .local_session
                .as_ref()
                .is_some_and(ActiveSession::active);
        } else if events.session
            && let Some(session) = &mut self.local_session
        {
            session.receive();
            self.local_active = session.active();
            if !session.valid() {
                self.local_session = None;
                self.local_attempted = false;
            }
        }

        let now = Instant::now();
        self.update_motion(candidate && self.local_active, events.motion, now);
        let admission = LaptopAdmission {
            unlocked_local_session: candidate && self.local_active,
            external_output_present: external,
            typing_keyboard_attached: keyboard,
            pointer_boundary_ready: true,
        };
        let decision = self
            .policy
            .transition_with_pad(admission, self.dedicated, boot_time_us(), pad);
        if self.dedicated {
            if decision == LaptopTransition::Restore {
                self.dedicated = false;
                if !self.reoffer_after_lock {
                    self.manual_session = false;
                    self.manual_pad = false;
                }
                if let Ok(mut input) = input.lock() {
                    input.disable_static_desktop_input();
                }
                return Some(PanelUpdate::StaticOutput(String::new()));
            }
            return None;
        }
        if decision != LaptopTransition::Enter {
            return self.invitation.cancel().then_some(PanelUpdate::StaticOffer(0));
        }
        if self.invitation.approved {
            self.invitation.cancel();
            if input.lock().is_ok_and(|mut input| {
                input.active_output("DP-1") && input.active_output("DSI-1")
                    && input.enable_desktop_input(DesktopInputMode::Static).is_ok()
            }) {
                self.dedicated = true;
                self.available = false;
                return Some(PanelUpdate::StaticOutput("lease:DSI-1".into()));
            }
            self.normal_keyboard();
            return Some(PanelUpdate::StaticOffer(0));
        }
        self.invitation.offer().map(PanelUpdate::StaticOffer)
    }

    fn update_motion(&mut self, eligible: bool, ready: bool, now: Instant) {
        if !eligible {
            self.motion = None;
            self.motion_attempts = 0;
            self.retry_motion = None;
            self.policy.provider_lost();
            return;
        }
        if ready
            && let Some(motion) = &mut self.motion
            && !motion.receive(&mut self.policy)
        {
            self.motion = None;
            self.motion_attempts = 0;
            self.retry_motion = Some(now + MOTION_RETRY);
        }
        if self.motion.is_none()
            && self.motion_attempts < MOTION_ATTEMPTS
            && self.retry_motion.is_none_or(|deadline| now >= deadline)
        {
            self.motion_attempts += 1;
            match MotionLease::claim(&mut self.policy) {
                Ok(motion) => {
                    self.motion = Some(motion);
                    self.retry_motion = None;
                }
                Err(error) if self.motion_attempts == MOTION_ATTEMPTS => {
                    self.retry_motion = None;
                    eprintln!("Uke static keyboard could not claim posture: {error}");
                }
                Err(_) => {
                    let delay = MOTION_RETRY * 2_u32.pow(u32::from(self.motion_attempts - 1));
                    self.retry_motion = Some(Instant::now() + delay);
                }
            }
        }
    }
}

// An answer belongs only to the current eligible display and posture interval.
// A disconnection, lock or revoked seat invalidates even a queued Yes.
#[derive(Default)]
struct Invitation {
    serial: u32,
    pending: bool,
    approved: bool,
}

impl Invitation {
    fn offer(&mut self) -> Option<u32> {
        if self.pending {
            return None;
        }
        self.serial = self.serial.wrapping_add(1).max(1);
        self.pending = true;
        Some(self.serial)
    }

    fn answer(&mut self, id: u32, allow: bool) -> bool {
        if !self.pending || self.approved || id != self.serial {
            return false;
        }
        self.approved = allow;
        self.pending = allow;
        true
    }

    fn cancel(&mut self) -> bool {
        self.approved = false;
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_request_retries_a_failed_session_connection() {
        let mut session = StaticSession {
            available: true,
            local_attempted: true,
            ..Default::default()
        };
        assert!(session.request_entry(Some(false)));
        assert!(!session.local_attempted);
        assert!(!session.local_active);
        assert!(!session.invitation.approved);
        assert!(!session.active());
    }

    #[test]
    fn explicit_request_retries_an_exhausted_motion_claim() {
        let mut session = StaticSession {
            available: true,
            motion_attempts: MOTION_ATTEMPTS,
            ..Default::default()
        };
        assert!(session.request_entry(Some(false)));
        assert_eq!(session.motion_attempts, 0);
        assert!(session.retry_motion.is_none());
        assert!(!session.invitation.approved);
        assert!(!session.active());
    }

    #[test]
    fn another_press_preserves_backoff_and_pending_consent() {
        let deadline = Instant::now() + MOTION_RETRY;
        let mut session = StaticSession {
            available: true,
            motion_attempts: 2,
            retry_motion: Some(deadline),
            ..Default::default()
        };
        let serial = session.invitation.offer().unwrap();
        for _ in 0..4 {
            assert!(session.request_entry(Some(true)));
            assert_eq!(session.motion_attempts, 2);
            assert_eq!(session.retry_motion, Some(deadline));
            assert_eq!(session.invitation.offer(), None);
            assert!(!session.invitation.approved);
        }
        assert!(session.invitation.answer(serial, false));
    }

    #[test]
    fn ineligible_requests_cannot_restart_or_authorize_a_panel() {
        let mut session = StaticSession {
            local_attempted: true,
            motion_attempts: MOTION_ATTEMPTS,
            ..Default::default()
        };
        assert!(!session.request_entry(Some(true)));
        session.available = true;
        assert!(!session.request_entry(None));
        session.dedicated = true;
        assert!(!session.request_entry(Some(false)));
        assert!(session.local_attempted);
        assert_eq!(session.motion_attempts, MOTION_ATTEMPTS);
        assert!(!session.manual_session);
        assert!(!session.invitation.approved);
    }


    #[test]
    fn no_repeated_or_stale_approval() {
        let mut dialog = Invitation::default();
        let original = dialog.offer().unwrap();
        assert!(!dialog.approved);
        assert_eq!(dialog.offer(), None);
        assert!(dialog.cancel());
        let second = dialog.offer().unwrap();
        assert!(!dialog.answer(original, true));
        assert!(dialog.answer(second, false));
        assert!(!dialog.answer(second, true));
        assert!(!dialog.approved);
        let current = dialog.offer().unwrap();
        assert!(dialog.answer(current, true));
        assert!(dialog.approved);
        assert!(dialog.cancel());
        assert!(!dialog.approved);
    }
}
