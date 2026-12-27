// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::collections::BTreeMap;

const MAX_SENDER_OUTPUT: usize = 1024;
const MAX_RECEIVERS: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SenderEvent {
    pub(super) kind: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) fps: u32,
}

pub(super) const PORTAL_READY: u32 = 1;
pub(super) const STREAMING: u32 = 2;

#[derive(Default)]
pub(super) struct Sender {
    output: Vec<u8>,
    portal_seen: bool,
}

impl Sender {
    pub(super) fn append(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() > MAX_SENDER_OUTPUT - self.output.len() {
            return false;
        }
        self.output.extend_from_slice(bytes);
        true
    }

    pub(super) fn next(&mut self) -> SenderEvent {
        while let Some(end) = self.output.iter().position(|byte| *byte == b'\n') {
            let line = self.output[..end].trim_ascii();
            let event = if line == b"portal-ready" && !self.portal_seen {
                self.portal_seen = true;
                Some(SenderEvent { kind: PORTAL_READY, ..SenderEvent::default() })
            } else {
                std::str::from_utf8(line).ok().and_then(streaming)
            };
            self.output.drain(..=end);
            if let Some(event) = event {
                return event;
            }
        }
        SenderEvent::default()
    }
}

fn streaming(line: &str) -> Option<SenderEvent> {
    let mut fields = line.split(' ');
    if fields.next()? != "streaming" {
        return None;
    }
    let width = fields.next()?.parse::<u16>().ok()?;
    let height = fields.next()?.parse::<u16>().ok()?;
    let fps = fields.next()?.parse::<u8>().ok()?;
    if fields.next().is_some() || width == 0 || height == 0 || fps == 0 {
        return None;
    }
    Some(SenderEvent {
        kind: STREAMING, width: width.into(), height: height.into(), fps: fps.into(),
    })
}

#[derive(Default)]
pub(super) struct Discovery {
    pub(super) receiving: bool,
    generation: u64,
    scanning: bool,
    next_peer: u64,
    pending: BTreeMap<String, u64>,
    receivers: BTreeMap<String, String>,
}

impl Discovery {
    pub(super) fn start(&mut self) -> u64 {
        if self.scanning {
            return 0;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.scanning = true;
        self.receivers.clear();
        self.generation
    }

    fn current(&self) -> u64 {
        if self.scanning { self.generation } else { 0 }
    }

    pub(super) fn finish(&mut self) {
        self.scanning = false;
        self.pending.clear();
    }

    pub(super) fn begin_peer(&mut self, generation: u64, peer: &str) -> u64 {
        if generation == 0 || self.current() != generation {
            return 0;
        }
        self.next_peer = self.next_peer.wrapping_add(1).max(1);
        self.pending.insert(peer.to_owned(), self.next_peer);
        self.next_peer
    }

    pub(super) fn observe(&mut self, peer: &str, token: u64, name: &str, elements: &[u8]) -> bool {
        if self.pending.get(peer).copied() != Some(token) {
            return false;
        }
        self.pending.remove(peer);
        if name.is_empty() || elements.len() > 4096 || !super::available_peer(elements, self.receiving)
            || self.receivers.get(peer).is_some_and(|previous| previous == name)
            || (self.receivers.len() >= MAX_RECEIVERS && !self.receivers.contains_key(peer))
        {
            return false;
        }
        self.receivers.insert(peer.to_owned(), name.to_owned());
        true
    }

    pub(super) fn remove(&mut self, peer: &str) -> bool {
        self.pending.remove(peer);
        self.receivers.remove(peer).is_some()
    }

    pub(super) fn contains(&self, peer: &str) -> bool {
        self.receivers.contains_key(peer)
    }

    pub(super) fn document(&self) -> Value {
        Value::Array(self.receivers.iter().map(|(path, name)| json!({"path": path, "name": name})).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AVAILABLE: &[u8] = &[0, 0, 6, 1, 17, 28, 68, 0, 54];

    #[test]
    fn ignores_out_of_order_and_removed_peers_across_scans() {
        let mut discovery = Discovery::default();
        let first = discovery.start();
        assert_eq!(discovery.start(), 0);
        let older = discovery.begin_peer(first, "/one");
        let newer = discovery.begin_peer(first, "/one");
        assert!(!discovery.observe("/one", older, "Stale", AVAILABLE));
        assert!(discovery.observe("/one", newer, "M7", AVAILABLE));
        let pending = discovery.begin_peer(first, "/one");
        assert!(discovery.remove("/one"));
        assert!(!discovery.observe("/one", pending, "Removed", AVAILABLE));
        let late = discovery.begin_peer(first, "/two");
        discovery.finish();
        assert_eq!(discovery.current(), 0);
        let second = discovery.start();
        let recent = discovery.begin_peer(second, "/two");
        assert_eq!(discovery.begin_peer(first, "/another"), 0);
        assert!(!discovery.observe("/two", late, "Previous scan", AVAILABLE));
        assert!(discovery.observe("/two", recent, "Receiver", AVAILABLE));
        discovery.finish();
        assert_eq!(discovery.receivers.get("/two").unwrap(), "Receiver");
        discovery.start();
        assert!(discovery.receivers.is_empty());
    }

    #[test]
    fn late_wfd_information_exposes_receiver_in_the_same_scan() {
        let mut discovery = Discovery::default();
        let generation = discovery.start();
        let token = discovery.begin_peer(generation, "/peer");
        assert!(!discovery.observe("/peer", token, "M7", &[]));
        let token = discovery.begin_peer(generation, "/peer");
        assert!(discovery.observe("/peer", token, "M7", AVAILABLE));
        assert!(discovery.contains("/peer"));
    }

    #[test]
    fn receives_only_available_wfd_sources_on_the_supported_port() {
        let mut discovery = Discovery { receiving: true, ..Default::default() };
        let generation = discovery.start();
        for (role, port, accepted) in [(17,68,false), (16,67,false), (0,68,false), (16,68,true), (19,68,true)] {
            let path = format!("/source/{role}");
            let token = discovery.begin_peer(generation, &path);
            assert_eq!(discovery.observe(&path, token, "Phone", &[0,0,6,0,role,28,port,0,54]), accepted);
        }
    }

    #[test]
    fn keeps_last_valid_receiver_when_a_reply_is_missing_or_busy() {
        let mut discovery = Discovery::default();
        let generation = discovery.start();
        let token = discovery.begin_peer(generation, "/peer");
        assert!(discovery.observe("/peer", token, "M7", AVAILABLE));
        let token = discovery.begin_peer(generation, "/peer");
        assert!(!discovery.observe("/peer", token, "", &[]));
        assert!(!discovery.observe("/peer", token, "Late duplicate", AVAILABLE));
        let token = discovery.begin_peer(generation, "/peer");
        assert!(!discovery.observe("/peer", token, "M7", AVAILABLE));
        assert_eq!(discovery.receivers.get("/peer").unwrap(), "M7");
    }

    #[test]
    fn sender_records_are_bounded_fragmented_and_only_request_activation_once() {
        let mut sender = Sender::default();
        assert!(sender.append(b"portal-"));
        assert_eq!(sender.next(), SenderEvent::default());
        assert!(sender.append(b"ready\r\nportal-ready\ninvalid\nstreaming 1920 1080 "));
        assert_eq!(sender.next().kind, PORTAL_READY);
        assert_eq!(sender.next(), SenderEvent::default());
        assert!(sender.append(b"60\nstreaming 0 1080 60\nstreaming 1280 720 wrong\n"));
        assert_eq!(sender.next(), SenderEvent { kind: STREAMING, width: 1920, height: 1080, fps: 60 });
        assert_eq!(sender.next(), SenderEvent::default());
        assert!(sender.append(&[b'a'; MAX_SENDER_OUTPUT]));
        assert!(!sender.append(b"\n"));
        assert_eq!(sender.output.len(), MAX_SENDER_OUTPUT);
    }
}
