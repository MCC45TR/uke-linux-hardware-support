use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;

use dbus::blocking::Connection;
use dbus::channel::{BusType, Channel};
use dbus::message::MatchRule;
use dbus::strings::BusName;
use dbus::{Error, Message, MessageType};
use rustix::time::{ClockId, clock_gettime};

use super::{LaptopPolicy, PostureSample};

const MOTION: &str = "org.senemos.Uke.Motion1";
const MOTION_PATH: &str = "/org/senemos/Uke/Motion1";
const DBUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";
const TIMEOUT: Duration = Duration::from_millis(400);

pub fn boot_time_us() -> u64 {
    let time = clock_gettime(ClockId::Boottime);
    (time.tv_sec as u64) * 1_000_000 + (time.tv_nsec as u64) / 1_000
}

/// One private system bus connection keeps the Control claim alive.
/// The caller drops it when the session no longer needs posture.
pub struct MotionLease {
    bus: Connection,
    owner: BusName<'static>,
    valid: bool,
}

impl MotionLease {
    pub fn claim(policy: &mut LaptopPolicy) -> Result<Self, Error> {
        Self::connect(Channel::get_private(BusType::System)?, policy)
    }

    fn connect(mut channel: Channel, policy: &mut LaptopPolicy) -> Result<Self, Error> {
        policy.provider_lost();
        channel.set_watch_enabled(true);
        let bus = Connection::from(channel);
        let daemon = bus.with_proxy(DBUS, DBUS_PATH, TIMEOUT);
        let owner_changed = MatchRule::new_signal(DBUS, "NameOwnerChanged")
            .with_sender(DBUS)
            .with_path(DBUS_PATH);
        bus.add_match_no_cb(&format!("{},arg0='{MOTION}'", owner_changed.match_str()))?;

        let resolve =
            || -> Result<(String,), Error> { daemon.method_call(DBUS, "GetNameOwner", (MOTION,)) };
        let (owner,) = resolve().or_else(|error| {
            if error.name() != Some("org.freedesktop.DBus.Error.NameHasNoOwner") {
                return Err(error);
            }
            let _: (u32,) = daemon.method_call(DBUS, "StartServiceByName", (MOTION, 0u32))?;
            resolve()
        })?;
        if !owner.starts_with(':') {
            return Err(Error::new_failed(
                "Motion provider did not have a unique bus name",
            ));
        }
        let owner = BusName::new(owner).map_err(|e| Error::new_failed(&e))?;
        let updates = MatchRule::new_signal(MOTION, "PostureChanged")
            .with_sender(owner.clone())
            .with_path(MOTION_PATH);
        bus.add_match_no_cb(&updates.match_str())?;
        let (known, inclination, boot_time_us) = bus
            .with_proxy(owner.clone(), MOTION_PATH, TIMEOUT)
            .method_call(MOTION, "Claim", ())?;

        let mut lease = Self {
            bus,
            owner,
            valid: true,
        };
        policy.observe(
            PostureSample {
                known,
                inclination,
                boot_time_us,
            },
            self::boot_time_us(),
        );
        // Signals sent during Claim can revoke the snapshot before the caller uses it.
        if !lease.receive(policy) || !lease.owner_is_current() {
            policy.provider_lost();
            return Err(Error::new_failed("Motion provider changed during Claim"));
        }
        Ok(lease)
    }

    /// Dispatch pending updates. A replaced provider cannot extend this lease.
    pub fn receive(&mut self, policy: &mut LaptopPolicy) -> bool {
        if self.valid && self.bus.channel().read_write(Some(Duration::ZERO)).is_ok() {
            while let Some(message) = self.bus.channel().pop_message() {
                if message.msg_type() != MessageType::Signal {
                    continue;
                }
                if signal_is(&message, DBUS, "NameOwnerChanged")
                    && message.sender().is_some_and(|sender| sender == DBUS)
                    && message
                        .read3::<String, String, String>()
                        .is_ok_and(|(name, old, _)| name == MOTION && old == &*self.owner)
                {
                    return self.revoke(policy);
                }
                if signal_is(&message, MOTION, "PostureChanged")
                    && message.sender().as_ref() == Some(&self.owner)
                    && message.path().is_some_and(|path| path == MOTION_PATH)
                {
                    match message.read3() {
                        Ok((known, inclination, boot_time_us)) => {
                            policy.observe(
                                PostureSample {
                                    known,
                                    inclination,
                                    boot_time_us,
                                },
                                self::boot_time_us(),
                            );
                        }
                        Err(_) => return self.revoke(policy),
                    }
                }
            }
            if self.bus.channel().is_connected() {
                return true;
            }
        }
        self.revoke(policy)
    }

    fn revoke(&mut self, policy: &mut LaptopPolicy) -> bool {
        self.valid = false;
        policy.provider_lost();
        false
    }

    fn owner_is_current(&self) -> bool {
        self.bus
            .with_proxy(DBUS, DBUS_PATH, TIMEOUT)
            .method_call::<(String,), _, _, _>(DBUS, "GetNameOwner", (MOTION,))
            .is_ok_and(|(owner,)| owner == &*self.owner)
    }
}

fn signal_is(message: &Message, interface: &str, member: &str) -> bool {
    message.interface().is_some_and(|value| value == interface)
        && message.member().is_some_and(|value| value == member)
}

impl AsFd for MotionLease {
    fn as_fd(&self) -> BorrowedFd<'_> {
        // The monitored descriptor belongs to the private bus connection.
        unsafe { BorrowedFd::borrow_raw(self.bus.channel().watch().fd) }
    }
}

impl Drop for MotionLease {
    fn drop(&mut self) {
        if self.valid
            && let Ok(mut release) =
                Message::new_method_call(self.owner.clone(), MOTION_PATH, MOTION, "Release")
        {
            release.set_no_reply(true);
            let _ = self.bus.channel().send(release);
            let _ = self.bus.channel().read_write(Some(Duration::ZERO));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::static_laptop::{LaptopAdmission, LaptopTransition};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Instant;

    const READY: LaptopAdmission = LaptopAdmission {
        unlocked_local_session: true,
        external_output_present: true,
        typing_keyboard_attached: Some(false),
        pointer_boundary_ready: true,
    };

    fn next_call(bus: &Connection, method: &str) -> Message {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            bus.channel()
                .read_write(Some(Duration::from_millis(20)))
                .unwrap();
            while let Some(message) = bus.channel().pop_message() {
                if message.msg_type() == MessageType::MethodCall
                    && message.member().is_some_and(|member| member == method)
                {
                    return message;
                }
            }
        }
        panic!("did not receive {method}");
    }

    fn signal(bus: &Connection, destination: BusName<'static>, known: bool, timestamp: u64) {
        let mut frame = Message::new_signal(MOTION_PATH, MOTION, "PostureChanged")
            .unwrap()
            .append3(known, 10.0, timestamp);
        frame.set_destination(Some(destination));
        bus.channel().send(frame).unwrap();
        bus.channel().flush();
    }

    #[test]
    #[ignore = "requires an isolated dbus-run-session"]
    fn claim_orders_queued_updates_checks_sender_and_releases_the_owner() {
        let (ready, started) = mpsc::channel();
        let (publish, request) = mpsc::channel();
        let (sent, published) = mpsc::channel();
        let worker = thread::spawn(move || {
            let bus = Connection::new_session().unwrap();
            bus.request_name(MOTION, false, false, true).unwrap();
            ready.send(()).unwrap();

            let claim = next_call(&bus, "Claim");
            let client = claim.sender().unwrap().into_static();
            let timestamp = boot_time_us();
            signal(&bus, client.clone(), false, timestamp);
            bus.channel()
                .send(claim.method_return().append3(true, 10.0, timestamp))
                .unwrap();
            bus.channel().flush();

            request.recv_timeout(Duration::from_secs(3)).unwrap();
            signal(&bus, client, true, boot_time_us());
            sent.send(()).unwrap();
            next_call(&bus, "Release");
        });
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        let mut policy = LaptopPolicy::default();
        let mut lease =
            MotionLease::connect(Channel::get_private(BusType::Session).unwrap(), &mut policy)
                .unwrap();
        assert_eq!(
            policy.transition(READY, false, boot_time_us()),
            LaptopTransition::Keep
        );

        let injected = Connection::new_session().unwrap();
        signal(
            &injected,
            lease.bus.unique_name().into_static(),
            true,
            boot_time_us(),
        );
        assert!(lease.receive(&mut policy));
        assert_eq!(
            policy.transition(READY, false, boot_time_us()),
            LaptopTransition::Keep
        );

        publish.send(()).unwrap();
        published.recv_timeout(Duration::from_secs(3)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            assert!(lease.receive(&mut policy));
            if policy.transition(READY, false, boot_time_us()) == LaptopTransition::Enter {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        drop(lease);
        worker.join().unwrap();
    }

    #[test]
    #[ignore = "requires an isolated dbus-run-session"]
    fn owner_replacement_invalidates_a_live_posture() {
        let (ready, started) = mpsc::channel();
        let (remove, requested) = mpsc::channel();
        let worker = thread::spawn(move || {
            let bus = Connection::new_session().unwrap();
            bus.request_name(MOTION, false, false, true).unwrap();
            ready.send(()).unwrap();
            let claim = next_call(&bus, "Claim");
            bus.channel()
                .send(claim.method_return().append3(true, 10.0, boot_time_us()))
                .unwrap();
            bus.channel().flush();
            requested.recv_timeout(Duration::from_secs(3)).unwrap();
            bus.release_name(MOTION).unwrap();
        });
        started.recv_timeout(Duration::from_secs(3)).unwrap();
        let mut policy = LaptopPolicy::default();
        let mut lease =
            MotionLease::connect(Channel::get_private(BusType::Session).unwrap(), &mut policy)
                .unwrap();
        assert_eq!(
            policy.transition(READY, false, boot_time_us()),
            LaptopTransition::Enter
        );
        remove.send(()).unwrap();
        worker.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(1);
        while lease.receive(&mut policy) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            policy.transition(READY, true, boot_time_us()),
            LaptopTransition::Restore
        );
    }
}
