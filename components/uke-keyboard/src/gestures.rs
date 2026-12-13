use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType, connect, recv,
    send, socket_with, sockopt,
};

pub(crate) const MAX_CONTACTS: usize = 5;
const WIDTH: f64 = 1200.0;
const HEIGHT: f64 = 756.0;
const FRAME_BYTES: usize = MAX_CONTACTS * 6;
const READY: &[u8; 5] = b"UPAD\x01";
const RETRY_DELAY: Duration = Duration::from_secs(1);
const GESTURE_START_DISTANCE: f64 = 7.0;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Contact {
    pub(crate) id: i32,
    pub(crate) x: f64,
    pub(crate) y: f64,
}

#[derive(Default)]
pub(crate) struct Gestures {
    broker: Option<Broker>,
    retry_at: Option<Instant>,
    route: Route,
    pair: Option<[Contact; 2]>,
    multi: [Contact; MAX_CONTACTS],
    multi_count: usize,
}

#[derive(Default)]
enum Route {
    #[default]
    Released,
    Basic,
    Watching(Surface),
    Native(Surface),
    Suppressed,
}

impl Gestures {
    pub(crate) fn new() -> Self {
        let mut gestures = Self::default();
        gestures.connect();
        gestures
    }

    // Return true once the gesture owns this contact sequence so the basic
    // pad cannot produce a second scroll, pointer motion or release tap.
    pub(crate) fn update(
        &mut self,
        contacts: &[Contact],
        width: f64,
        height: f64,
        guarded: bool,
    ) -> bool {
        if contacts.is_empty() {
            return self.cancel();
        }
        // A late broker handshake may promote a three-finger sequence.
        // Never steal a one-finger drag or a two-finger scroll.
        if matches!(self.route, Route::Released)
            || (contacts.len() >= 3 && matches!(self.route, Route::Basic))
        {
            self.route = match (self.ready(), Surface::new(width, height)) {
                (true, Some(surface)) => Route::Watching(surface),
                _ => Route::Basic,
            };
        }

        match self.route {
            Route::Native(surface) => {
                if guarded || contacts.len() < self.multi_count.max(2) {
                    self.release_contacts();
                } else if !self.send(surface, contacts) {
                    self.route = Route::Suppressed;
                }
                true
            }
            Route::Watching(surface) if !guarded => match contacts {
                [first, second] => {
                    self.multi_count = 0;
                    let mut pair = [*first, *second];
                    pair.sort_unstable_by_key(|point| point.id);
                    match self.pair {
                        Some(start) if same_pair(start, pair) => {
                            if pinch_or_rotation(start, pair) {
                                self.start(surface, &start, contacts);
                                return true;
                            }
                        }
                        _ => self.pair = Some(pair),
                    }
                    false
                }
                [_, _, _, ..] => {
                    self.pair = None;
                    let count = contacts.len().min(MAX_CONTACTS);
                    let mut points = [Contact::default(); MAX_CONTACTS];
                    points[..count].copy_from_slice(&contacts[..count]);
                    points[..count].sort_unstable_by_key(|contact| contact.id);
                    let anchor = self.multi;
                    if self.multi_count != count
                        || anchor[..count]
                            .iter()
                            .zip(&points)
                            .any(|(a, b)| a.id != b.id)
                    {
                        self.multi = points;
                        self.multi_count = count;
                        return false;
                    }
                    if anchor[..count]
                        .iter()
                        .zip(&points)
                        .any(|(a, b)| (a.x - b.x).hypot(a.y - b.y) >= GESTURE_START_DISTANCE)
                    {
                        // Normalize swipes independently on each axis, even
                        // on a shallow pad. Pinches retain their aspect ratio.
                        self.start(surface.swipe(width, height), &anchor[..count], &points[..count]);
                        return true;
                    }
                    false
                }
                _ => {
                    self.pair = None;
                    self.multi_count = 0;
                    false
                }
            },
            Route::Watching(_) => {
                self.pair = None;
                self.multi_count = 0;
                false
            }
            Route::Suppressed => true,
            Route::Released | Route::Basic => false,
        }
    }

    pub(crate) fn cancel(&mut self) -> bool {
        let consumed = matches!(self.route, Route::Native(_) | Route::Suppressed);
        self.release_contacts();
        self.route = Route::Released;
        self.pair = None;
        self.multi_count = 0;
        consumed
    }

    fn release_contacts(&mut self) {
        if let Route::Native(surface) = self.route {
            self.send(surface, &[]);
            self.route = Route::Suppressed;
        }
    }

    fn start(&mut self, surface: Surface, anchor: &[Contact], contacts: &[Contact]) {
        self.route =
            if (anchor.is_empty() || self.send(surface, anchor)) && self.send(surface, contacts) {
                Route::Native(surface)
            } else {
                Route::Suppressed
            };
    }

    fn ready(&mut self) -> bool {
        self.connect();
        match self.broker.as_mut().map(Broker::ready) {
            Some(Ok(ready)) => ready,
            Some(Err(_)) => {
                self.broker = None;
                false
            }
            None => false,
        }
    }

    fn connect(&mut self) {
        let now = Instant::now();
        if self.broker.is_none() && self.retry_at.is_none_or(|after| now >= after) {
            self.broker = Broker::connect().ok();
            self.retry_at = Some(now + RETRY_DELAY);
        }
    }

    fn send(&mut self, surface: Surface, contacts: &[Contact]) -> bool {
        if let Some(broker) = self.broker.as_mut()
            && broker.send(surface, contacts).is_ok()
        {
            return true;
        }
        // Losing the connection destroys its device and releases all slots,
        // even if the socket filled before accepting an end frame.
        self.broker = None;
        false
    }
}

struct Broker {
    socket: OwnedFd,
    ready: bool,
    slots: [Option<(i32, u16)>; MAX_CONTACTS],
    next_id: u16,
}

impl Broker {
    fn connect() -> rustix::io::Result<Self> {
        let socket = socket_with(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::NONBLOCK | SocketFlags::CLOEXEC,
            None,
        )?;
        let address = SocketAddrUnix::new("/run/uke-touchpad.sock")?;
        connect(&socket, &address)?;
        if !sockopt::socket_peercred(&socket)?.uid.is_root() {
            return Err(Errno::PERM);
        }
        Ok(Self::new(socket))
    }

    fn new(socket: OwnedFd) -> Self {
        Self {
            socket,
            ready: false,
            slots: [None; MAX_CONTACTS],
            next_id: 0,
        }
    }

    fn ready(&mut self) -> rustix::io::Result<bool> {
        let mut reply = [0; READY.len()];
        match recv(&self.socket, &mut reply[..], RecvFlags::TRUNC) {
            Ok((_, bytes)) if !self.ready && bytes == READY.len() && reply == *READY => {
                self.ready = true;
            }
            Ok(_) => return Err(Errno::PROTO),
            Err(Errno::AGAIN | Errno::INTR) => {}
            Err(error) => return Err(error),
        };
        Ok(self.ready)
    }

    fn send(&mut self, surface: Surface, contacts: &[Contact]) -> rustix::io::Result<()> {
        let previous = self.slots;
        for slot in &mut self.slots {
            if slot.is_some_and(|(id, _)| !contacts.iter().any(|contact| contact.id == id)) {
                *slot = None;
            }
        }
        let mut frame = [0; FRAME_BYTES];
        for contact in contacts {
            let (index, id) = match self.slots.iter().enumerate().find_map(|(index, slot)| {
                slot.and_then(|(qt, wire)| (qt == contact.id).then_some((index, wire)))
            }) {
                Some(slot) => slot,
                None => {
                    let index = self
                        .slots
                        .iter()
                        .position(Option::is_none)
                        .ok_or(Errno::INVAL)?;
                    let id = loop {
                        self.next_id = self.next_id.wrapping_add(1).max(1);
                        if !previous
                            .iter()
                            .chain(&self.slots)
                            .flatten()
                            .any(|(_, id)| *id == self.next_id)
                        {
                            break self.next_id;
                        }
                    };
                    self.slots[index] = Some((contact.id, id));
                    (index, id)
                }
            };
            let (x, y) = surface.position(contact);
            let start = index * 6;
            // Keep surviving ids stable when Qt reorders its list or places a
            // different contact in a slot released in this same frame.
            frame[start..start + 2].copy_from_slice(&id.to_le_bytes());
            frame[start + 2..start + 4].copy_from_slice(&x.to_le_bytes());
            frame[start + 4..start + 6].copy_from_slice(&y.to_le_bytes());
        }
        if send(&self.socket, &frame, SendFlags::NOSIGNAL)? != frame.len() {
            return Err(Errno::IO);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Surface {
    scale: f64,
    vertical: f64,
    x: f64,
    y: f64,
}

impl Surface {
    fn new(width: f64, height: f64) -> Option<Self> {
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
            return None;
        }
        let scale = (WIDTH / width).min(HEIGHT / height);
        Some(Self {
            scale,
            vertical: scale,
            x: (WIDTH - width * scale) * 0.5,
            y: (HEIGHT - height * scale) * 0.5,
        })
    }

    fn swipe(self, width: f64, height: f64) -> Self {
        if Self::new(width, height).is_none() {
            return self;
        }
        Self { scale: WIDTH / width, vertical: HEIGHT / height, x: 0., y: 0. }
    }

    fn position(self, point: &Contact) -> (u16, u16) {
        let x = (self.x + self.scale * point.x).round().clamp(0.0, WIDTH);
        let y = (self.y + self.vertical * point.y).round().clamp(0.0, HEIGHT);
        (x as u16, y as u16)
    }
}

fn same_pair(start: [Contact; 2], current: [Contact; 2]) -> bool {
    start[0].id == current[0].id && start[1].id == current[1].id
}

fn pinch_or_rotation(start: [Contact; 2], current: [Contact; 2]) -> bool {
    let (x, y) = (start[1].x - start[0].x, start[1].y - start[0].y);
    let (dx, dy) = (current[1].x - current[0].x, current[1].y - current[0].y);
    let original = x.hypot(y);
    let length = dx.hypot(dy);
    original >= 8.0
        && ((length - original).abs() >= (original * 0.06).max(4.0)
            || (length >= 8.0 && x * dx + y * dy < original * length * 7f64.to_radians().cos()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::net::socketpair;

    fn lease() -> (Gestures, OwnedFd) {
        let (client, server) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::NONBLOCK,
            None,
        )
        .unwrap();
        (
            Gestures {
                broker: Some(Broker::new(client)),
                ..Gestures::default()
            },
            server,
        )
    }

    fn frame(server: &OwnedFd) -> [u8; FRAME_BYTES] {
        let mut bytes = [0; FRAME_BYTES];
        let (_, length) = recv(server, &mut bytes[..], RecvFlags::TRUNC).unwrap();
        assert_eq!(length, FRAME_BYTES);
        bytes
    }

    fn point(id: i32, x: f64, y: f64) -> Contact {
        Contact { id, x, y }
    }

    #[test]
    fn scroll_stays_local_and_pinch_replays_its_original_pair() {
        let (mut pad, server) = lease();
        send(&server, READY, SendFlags::empty()).unwrap();
        assert!(!pad.update(
            &[point(13, 20.0, 30.0), point(27, 70.0, 30.0)],
            100.0,
            100.0,
            false
        ));
        assert!(!pad.update(
            &[point(27, 70.0, 38.0), point(13, 20.0, 38.0)],
            100.0,
            100.0,
            false
        ));
        assert!(pad.update(
            &[point(27, 85.0, 38.0), point(13, 15.0, 38.0)],
            100.0,
            100.0,
            false
        ));
        let original = frame(&server);
        let changed = frame(&server);
        assert_eq!(&original[..2], &changed[..2]);
        assert_eq!(&original[6..8], &changed[6..8]);
        assert_ne!(&original[2..4], &changed[2..4]);
        assert!(
            u16::from_le_bytes([changed[8], changed[9]])
                > u16::from_le_bytes([original[8], original[9]])
        );
        assert!(pad.update(&[point(13, 16.0, 38.0)], 100.0, 100.0, false));
        assert_eq!(frame(&server), [0; FRAME_BYTES]);
        assert!(pad.update(&[], 100.0, 100.0, false));
    }

    #[test]
    fn late_ready_starts_a_continuous_vertical_swipe_on_a_wide_pad() {
        let (mut pad, server) = lease();
        let points = |y| [point(10, 200., y), point(20, 310., y), point(30, 420., y)];
        assert!(!pad.update(&points(10.), 1200., 100., false));
        send(&server, READY, SendFlags::empty()).unwrap();
        assert!(!pad.update(&points(10.), 1200., 100., false));
        for y in [33., 57., 74., 90.] {
            assert!(pad.update(&points(y), 1200., 100., false));
        }
        for y in [76, 249, 431, 559, 680] {
            let packet = frame(&server);
            assert_eq!(u16::from_le_bytes([packet[4], packet[5]]), y);
        }
        assert!(pad.update(&[], 1200., 100., false));
        assert_eq!(frame(&server), [0; FRAME_BYTES]);
    }

    #[test]
    fn ready_does_not_take_over_a_contact_already_using_the_local_pad() {
        let (mut pad, server) = lease();
        let contacts = [point(1, 1.0, 2.0), point(2, 9.0, 2.0), point(3, 16.0, 2.0)];
        assert!(!pad.update(&contacts, 100.0, 100.0, false));
        send(&server, READY, SendFlags::empty()).unwrap();
        assert!(!pad.update(&contacts, 100.0, 100.0, false));
        assert!(!pad.update(&[], 100.0, 100.0, false));
        assert!(!pad.update(&contacts, 100.0, 100.0, false));
        let moved = contacts.map(|point| Contact {
            y: point.y + 9.0,
            ..point
        });
        assert!(pad.update(&moved, 100.0, 100.0, false));
        assert_eq!(frame(&server)[12..14], [3, 0]);
        assert_eq!(frame(&server)[12..14], [3, 0]);
        assert!(pad.update(&moved, 100.0, 100.0, true));
        assert_eq!(frame(&server), [0; FRAME_BYTES]);
    }

    #[test]
    fn three_finger_swipes_end_on_first_lift_without_a_two_finger_tail() {
        for (dx,dy) in [(24.0,0.0),(-24.0,0.0),(0.0,24.0),(0.0,-24.0)] {
            let (mut pad, server) = lease();
            send(&server, READY, SendFlags::empty()).unwrap();
            let contacts = [point(9,40.0,50.0), point(1,50.0,50.0), point(3,60.0,50.0)];
            let moved = contacts.map(|p| point(p.id, p.x + dx, p.y + dy));
            assert!(!pad.update(&contacts,100.0,100.0,false));
            assert!(pad.update(&moved,100.0,100.0,false));
            let start=frame(&server);
            let end=frame(&server);
            for n in [0,6,12] {
                assert_ne!(start[n],0);
                assert_eq!(start[n],end[n]);
                for (offset,delta) in [(n+2,dx),(n+4,dy)] {
                    let value=|data: &[u8]| u16::from_le_bytes([data[offset],data[offset+1]]);
                    assert_eq!(value(&end).cmp(&value(&start)),delta.partial_cmp(&0.0).unwrap());
                }
            }
            assert!(pad.update(&moved[..2],100.0,100.0,false));
            assert_eq!(frame(&server), [0;FRAME_BYTES]);
            assert!(pad.update(&moved[..1],100.0,100.0,false));
            assert!(pad.update(&[],100.0,100.0,false));
        }
    }

    #[test]
    fn same_frame_replacement_receives_a_new_wire_id() {
        let (mut pad, server) = lease();
        send(&server, READY, SendFlags::empty()).unwrap();
        assert!(!pad.update(
            &[point(1, 1.0, 2.0), point(2, 9.0, 2.0), point(3, 16.0, 2.0)],
            100.0,
            100.0,
            false
        ));
        assert!(pad.update(
            &[
                point(1, 10.0, 2.0),
                point(2, 18.0, 2.0),
                point(3, 25.0, 2.0)
            ],
            100.0,
            100.0,
            false
        ));
        assert_eq!(frame(&server)[..2], [1, 0]);
        assert_eq!(frame(&server)[..2], [1, 0]);
        assert!(pad.update(
            &[point(4, 1.0, 2.0), point(2, 9.0, 2.0), point(3, 16.0, 2.0)],
            100.0,
            100.0,
            false
        ));
        assert_eq!(frame(&server)[..2], [4, 0]);
        drop(server);
        assert!(pad.update(
            &[point(2, 4.0, 4.0), point(3, 9.0, 8.0)],
            100.0,
            100.0,
            false
        ));
        assert!(pad.cancel());
        assert!(!pad.update(&[point(2, 4.0, 4.0)], 100.0, 100.0, false));
    }

    #[test]
    fn three_finger_tap_does_not_open_a_native_gesture() {
        let (mut pad, server) = lease();
        send(&server, READY, SendFlags::empty()).unwrap();
        let fingers = [
            point(1, 10.0, 10.0),
            point(2, 20.0, 10.0),
            point(3, 30.0, 10.0),
        ];
        assert!(!pad.update(&fingers, 100.0, 100.0, false));
        assert!(!pad.update(&fingers[..2], 100.0, 100.0, false));
        assert!(!pad.update(&[], 100.0, 100.0, false));
        let mut bytes = [0; FRAME_BYTES];
        assert_eq!(
            recv(&server, &mut bytes[..], RecvFlags::empty()),
            Err(Errno::AGAIN)
        );
    }

    #[test]
    fn a_mismatched_ready_packet_is_rejected() {
        let (mut pad, server) = lease();
        send(&server, b"UPAD\x01\x00", SendFlags::empty()).unwrap();
        assert!(!pad.ready());
        assert!(pad.broker.is_none());
    }

    #[test]
    fn an_idle_revoked_lease_returns_the_next_contact_to_the_local_pad() {
        let (mut pad, server) = lease();
        send(&server, READY, SendFlags::empty()).unwrap();
        assert!(pad.ready());
        drop(server);
        let contacts = [point(1, 1.0, 2.0), point(2, 9.0, 2.0), point(3, 16.0, 2.0)];
        assert!(!pad.update(&contacts, 100.0, 100.0, false));
        assert!(pad.broker.is_none());
    }

    #[test]
    fn rotating_a_pair_keeps_its_shape_for_libinput() {
        let start = [point(1, 0.0, 0.0), point(2, 60.0, 0.0)];
        assert!(!pinch_or_rotation(
            start,
            [point(1, 10.0, 20.0), point(2, 70.0, 20.0)]
        ));
        assert!(pinch_or_rotation(
            start,
            [point(1, 10.0, 20.0), point(2, 68.0, 35.0)]
        ));
    }
}
