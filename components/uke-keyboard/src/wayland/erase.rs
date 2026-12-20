//! Track PRIMARY changes only during a word swipe. Never request offer contents.
//! An empty commit can otherwise replace an unreported selection.
use super::protocol::zwp_input_method_context_v1::Request;
use super::{KWinInput, State, WlSeat};
use crate::presentation::FocusedField;
use std::time::{Duration, Instant};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

mod protocol {
    use wayland_client;
    use wayland_client::protocol::*;
    mod __interfaces {
        use wayland_client::backend as wayland_backend;
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/ext-data-control-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocols/ext-data-control-v1.xml");
}
use protocol::{
    ext_data_control_device_v1::{self as device, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1,
};

pub(super) struct Watch {
    device: ExtDataControlDeviceV1,
    serial: u32,
    ready: bool,
    invalid: bool,
    check: Refresh,
}

// Only an unchanged surrounding buffer counts as a response. Once an editor
// reports repeated text for a probe, require that proof again at release.
// Qt and Chromium may suppress unchanged text altogether.
#[derive(Default)]
struct Refresh {
    reported: bool,
    require_reply: bool,
    released: Option<Instant>,
}

impl Refresh {
    fn report(&mut self) {
        self.reported = true;
    }

    fn release(&mut self) {
        self.require_reply = self.reported;
        self.reported = false;
        self.released = Some(Instant::now());
    }

    fn permits_delete(&self) -> bool {
        self.released
            .is_some_and(|time| time.elapsed() <= Duration::from_millis(250))
            && (!self.require_reply || self.reported)
    }
}

impl Watch {
    pub(super) fn updated(&mut self, unchanged: bool) {
        self.invalid |= !unchanged;
        if self.ready && !self.invalid {
            self.check.report();
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.device.destroy();
    }
}

impl KWinInput {
    pub(crate) fn watch_erase(&mut self, editor: super::TextEditor) -> Option<()> {
        let current = self.text_editor()?;
        if current.focus != editor.focus {
            return None;
        }
        let active = self.state.active.as_mut()?;
        if let Some(watch) = &active.erase {
            return (!watch.invalid).then_some(());
        }
        if current != editor {
            return None;
        }
        let q = self.queue.handle();
        let manager: ExtDataControlManagerV1 = self.globals.bind(&q, 1..=1, ()).ok()?;
        let device = self
            .globals
            .bind::<WlSeat, _, _>(&q, 5..=9, ())
            .ok()
            .map(|seat| {
                let device = manager.get_data_device(&seat, &q, ());
                seat.release();
                device
            });
        manager.destroy();
        active.erase = Some(Watch {
            device: device?,
            serial: editor.serial,
            ready: false,
            invalid: false,
            check: Refresh::default(),
        });
        self.flush().ok()
    }

    pub(crate) fn refresh_erase(&mut self, editor: super::TextEditor) -> Option<()> {
        let current = self.text_editor()?;
        if current.focus != editor.focus {
            return None;
        }
        let watch = self.state.active.as_mut()?.erase.as_mut()?;
        if !watch.ready
            || watch.invalid
            || watch.check.released.is_some()
            || (!watch.check.reported && current.serial != watch.serial)
        {
            return None;
        }
        watch.serial = current.serial;
        watch.check.release();
        // GTK publishes a fresh surrounding buffer on an empty commit.
        // Qt and Chromium can suppress duplicate updates.
        self.commit_text(editor.focus, "").ok()?.then_some(())?;
        self.flush().ok()
    }

    pub(crate) fn stop_erase(&mut self) -> bool {
        let Some(watch) = self
            .state
            .active
            .as_mut()
            .and_then(|active| active.erase.take())
        else {
            return false;
        };
        let ok = watch.check.permits_delete()
            && !watch.invalid
            && (watch.check.reported
                || self
                    .text_editor()
                    .is_some_and(|editor| editor.serial == watch.serial));
        drop(watch);
        self.flush().is_ok() && ok
    }
}

wayland_client::delegate_noop!(State: ignore ExtDataControlManagerV1);
wayland_client::delegate_noop!(State: ignore ExtDataControlOfferV1);
impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        device: &ExtDataControlDeviceV1,
        event: device::Event,
        _: &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = match &event {
            device::Event::Selection { id } | device::Event::PrimarySelection { id } => id.as_ref(),
            _ => None,
        };
        if let Some(offer) = id {
            offer.destroy();
        }
        let Some(active) = &mut state.active else {
            return;
        };
        let ordinary = active.effective_field() == FocusedField::Text;
        let Some(watch) = active
            .erase
            .as_mut()
            .filter(|watch| watch.device == *device)
        else {
            return;
        };
        match event {
            device::Event::PrimarySelection { id } => {
                if id.is_some()
                    || watch.ready
                    || watch.invalid
                    || !ordinary
                    || state.context.commit_serial(active.focus) != Some(watch.serial)
                {
                    watch.invalid = true;
                    return;
                }
                watch.ready = active
                    .proxy
                    .send_request(Request::CommitString {
                        serial: watch.serial,
                        text: String::new(),
                    })
                    .is_ok()
                    && connection.flush().is_ok();
            }
            device::Event::Finished => watch.invalid = true,
            _ => {}
        }
    }
    wayland_client::event_created_child!(State, ExtDataControlDeviceV1, [
        device::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ())
    ]);
}

#[cfg(test)]
mod tests {
    use super::{Duration, Instant, Refresh};

    #[test]
    fn overdue_timer_cannot_delete_after_resume() {
        let mut check = Refresh::default();
        check.release();
        check.report();
        check.released = Some(Instant::now() - Duration::from_secs(1));
        assert!(!check.permits_delete());
    }

    #[test]
    fn editor_that_responds_must_refresh_again_on_release() {
        let mut check = Refresh::default();
        check.report();
        assert!(!check.permits_delete());
        check.release();
        assert!(!check.permits_delete());
        check.report();
        assert!(check.permits_delete());
    }

    #[test]
    fn suppressing_identical_surrounding_text_still_allows_ordinary_swipes() {
        let mut check = Refresh::default();
        assert!(!check.permits_delete());
        check.release();
        assert!(check.permits_delete());
    }
}
