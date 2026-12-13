use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;

use dbus::blocking::{Connection, stdintf::org_freedesktop_dbus::Properties};
use dbus::channel::{BusType, Channel};
use dbus::message::MatchRule;
use dbus::strings::BusName;
use dbus::{Error, Message, MessageType};

const KWIN: &str = "org.kde.KWin";
const MANAGER: &str = "org.kde.KWin.Plugins";
const PLUGIN: &str = "uke_static_pointer";
const BOUNDARY: &str = "org.uke.PlasmaKeyboardRust.StaticPointer1";
const BOUNDARY_PATH: &str = "/org/uke/PlasmaKeyboardRust/StaticPointer1";
const DBUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const TIMEOUT: Duration = Duration::from_millis(750);

/// Holds the cursor constraint while this connection and the KWin instance exist.
pub struct PointerBoundary {
    bus: Connection,
    compositor: BusName<'static>,
    active: bool,
}

impl PointerBoundary {
    pub fn acquire(tablet: &str, external: &str) -> Result<Self, Error> {
        let mut channel = Channel::get_private(BusType::Session)?;
        channel.set_watch_enabled(true);
        let bus = Connection::from(channel);
        let daemon = bus.with_proxy(DBUS, DBUS_PATH, TIMEOUT);
        let owner_changed = MatchRule::new_signal(DBUS, "NameOwnerChanged")
            .with_sender(DBUS)
            .with_path(DBUS_PATH);
        bus.add_match_no_cb(&format!("{},arg0='{KWIN}'", owner_changed.match_str()))?;
        let (compositor,): (String,) = daemon.method_call(DBUS, "GetNameOwner", (KWIN,))?;
        if !compositor.starts_with(':') {
            return Err(Error::new_failed("KWin did not have a unique bus name"));
        }
        let compositor = BusName::new(compositor).map_err(|error| Error::new_failed(&error))?;
        let (support,): (String,) = bus
            .with_proxy(compositor.clone(), "/KWin", TIMEOUT)
            .method_call(KWIN, "supportInformation", ())?;
        if !supports_boundary(&support) {
            return Err(Error::new_failed(
                "KWin does not match the static pointer extension ABI",
            ));
        }
        let revoked = MatchRule::new_signal(BOUNDARY, "Revoked")
            .with_sender(compositor.clone())
            .with_path(BOUNDARY_PATH);
        bus.add_match_no_cb(&revoked.match_str())?;

        let manager = bus.with_proxy(compositor.clone(), "/Plugins", TIMEOUT);
        let loaded: Vec<String> = manager.get(MANAGER, "LoadedPlugins")?;
        if !loaded.iter().any(|name| name == PLUGIN) {
            let (loaded,): (bool,) = manager.method_call(MANAGER, "LoadPlugin", (PLUGIN,))?;
            if !loaded {
                return Err(Error::new_failed(
                    "KWin could not load the static pointer extension",
                ));
            }
        }
        let (active,): (bool,) = bus
            .with_proxy(compositor.clone(), BOUNDARY_PATH, TIMEOUT)
            .method_call(BOUNDARY, "Acquire", (tablet, external))?;
        let mut lease = Self {
            bus,
            compositor,
            active,
        };
        if !lease.receive() {
            return Err(Error::new_failed(
                "KWin declined the static pointer boundary",
            ));
        }
        Ok(lease)
    }

    pub fn receive(&mut self) -> bool {
        if self.active && self.bus.channel().read_write(Some(Duration::ZERO)).is_ok() {
            while let Some(message) = self.bus.channel().pop_message() {
                if message.msg_type() != MessageType::Signal {
                    continue;
                }
                let sender = message.sender();
                let path = message.path();
                let interface = message.interface();
                let member = message.member();
                let revoked = sender.as_ref() == Some(&self.compositor)
                    && path.is_some_and(|value| value == BOUNDARY_PATH)
                    && interface.as_ref().is_some_and(|value| value == BOUNDARY)
                    && member.as_ref().is_some_and(|value| value == "Revoked");
                let compositor_lost = sender.is_some_and(|value| value == DBUS)
                    && message.path().is_some_and(|value| value == DBUS_PATH)
                    && interface.is_some_and(|value| value == DBUS)
                    && member.is_some_and(|value| value == "NameOwnerChanged")
                    && message
                        .read3::<String, String, String>()
                        .is_ok_and(|(name, old, _)| name == KWIN && old == &*self.compositor);
                if revoked || compositor_lost {
                    self.active = false;
                    return false;
                }
            }
            if self.bus.channel().is_connected() {
                return true;
            }
        }
        self.active = false;
        false
    }

    pub fn release(mut self) -> Result<bool, Error> {
        let (released,) = self
            .bus
            .with_proxy(self.compositor.clone(), BOUNDARY_PATH, TIMEOUT)
            .method_call(BOUNDARY, "Release", ())?;
        self.active = false;
        Ok(released)
    }
}

const KWIN_VERSION: &str = include_str!("../../packaging/KWIN_VERSION");

fn supports_boundary(support: &str) -> bool {
    let version = KWIN_VERSION.trim();
    support
        .lines()
        .any(|line| line.strip_prefix("KWin version: ") == Some(version))
        && support
            .lines()
            .any(|line| line == "Operation Mode: Wayland")
}

impl AsFd for PointerBoundary {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // The descriptor belongs to this private D-Bus connection.
        unsafe { BorrowedFd::borrow_raw(self.bus.channel().watch().fd) }
    }
}

#[cfg(test)]
mod tests {
    use super::supports_boundary;

    #[test]
    fn requires_the_current_kwin_wayland_abi() {
        let kwin_version = super::KWIN_VERSION.trim();
        assert!(supports_boundary(&format!(
            "KWin version: {kwin_version}\nOperation Mode: Wayland\n"
        )));
        assert!(!supports_boundary(&format!(
            "KWin version: {kwin_version}1\nOperation Mode: Wayland\n"
        )));
        assert!(!supports_boundary(&format!(
            "KWin version: {kwin_version}\nOperation Mode: X11\n"
        )));
    }
}

impl Drop for PointerBoundary {
    fn drop(&mut self) {
        if self.active
            && let Ok(mut release) = Message::new_method_call(
                self.compositor.clone(),
                BOUNDARY_PATH,
                BOUNDARY,
                "Release",
            )
        {
            release.set_no_reply(true);
            let _ = self.bus.channel().send(release);
            self.bus.channel().flush();
        }
    }
}
