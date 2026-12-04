// SPDX-License-Identifier: MIT

use crate::drm_abi::{
    drmCrtcQueueSequence, drmModeFreeConnector, drmModeFreeCrtc, drmModeFreeEncoder,
    drmModeGetConnectorCurrent, drmModeGetCrtc, drmModeGetEncoder, drmSetClientCap, property,
    Owned, OBJECT_CRTC,
};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::fd::{AsRawFd, RawFd},
    os::unix::fs::{FileTypeExt, OpenOptionsExt},
    path::Path,
};

const CLIENT_CAP_ATOMIC: u64 = 3;
const SEQUENCE_RELATIVE: u32 = 1;
const SEQUENCE_NEXT_ON_MISS: u32 = 2;

pub struct Panel {
    card: File,
    crtc: u32,
}

fn internal_card(name: &str) -> Option<&str> {
    let (card, connector) = name.split_once('-')?;
    let (kind, index) = connector.split_once('-')?;
    let number = card.strip_prefix("card")?;
    if !matches!(kind, "DSI" | "eDP")
        || number.parse::<u32>().ok()?.to_string() != number
        || index.parse::<u32>().ok()?.to_string() != index
    {
        return None;
    }
    Some(card)
}

fn candidate(connector: &Path, card: &Path) -> Option<Panel> {
    let mut id = String::new();
    File::open(connector.join("connector_id")).ok()?.take(32).read_to_string(&mut id).ok()?;
    let id = id.trim().parse::<u32>().ok().filter(|id| *id != 0)?;
    let card = OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(card).ok()?;
    if !card.metadata().ok()?.file_type().is_char_device() {
        return None;
    }
    let fd = card.as_raw_fd();
    // GetConnectorCurrent queries the cached connector without reprobe.
    let connector = unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }?;
    if connector.encoder_id == 0 {
        return None;
    }
    let encoder = unsafe { Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder) }?;
    if encoder.crtc_id == 0 {
        return None;
    }
    // Atomic capability is local to this file descriptor and exposes the VRR property.
    unsafe { drmSetClientCap(fd, CLIENT_CAP_ATOMIC, 1) };
    Some(Panel { card, crtc: encoder.crtc_id })
}

impl Panel {
    pub fn open() -> Option<Self> {
        let mut connectors: Vec<_> = fs::read_dir("/sys/class/drm").ok()?.take(256).flatten()
            .filter(|entry| entry.file_name().to_str().and_then(internal_card).is_some())
            .collect();
        connectors.sort_by_key(|entry| entry.file_name().to_ascii_lowercase());
        connectors.into_iter().find_map(|entry| {
            let name = entry.file_name();
            let card = Path::new("/dev/dri").join(internal_card(name.to_str()?)?);
            candidate(&entry.path(), &card).filter(|panel| panel.queue(1))
        })
    }

    pub fn fd(&self) -> RawFd {
        self.card.as_raw_fd()
    }

    pub fn queue_next(&self) -> bool {
        self.queue(10)
    }

    fn queue(&self, frames: u64) -> bool {
        let mut sequence = 0;
        unsafe {
            drmCrtcQueueSequence(self.fd(), self.crtc, SEQUENCE_RELATIVE | SEQUENCE_NEXT_ON_MISS,
                                 frames, &mut sequence, 0) == 0
        }
    }

    pub fn mode(&self) -> (u32, Option<bool>) {
        let fd = self.fd();
        let nominal = unsafe { Owned::new(drmModeGetCrtc(fd, self.crtc), drmModeFreeCrtc) }
            .filter(|crtc| crtc.mode_valid != 0)
            .map_or(0, |crtc| crtc.mode.vrefresh);
        let vrr = match property(fd, self.crtc, OBJECT_CRTC, b"VRR_ENABLED\0") {
            Some(0) => Some(false),
            Some(1) => Some(true),
            _ => None,
        };
        (nominal, vrr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_builtin_connector_names_select_drm_cards() {
        assert_eq!(internal_card("card1-DSI-1"), Some("card1"));
        assert_eq!(internal_card("card14-eDP-1"), Some("card14"));
        for name in ["card0", "card0-DP-1", "card-DSI-1", "card+1-DSI-1", "card1-DSI-1-extra"] {
            assert_eq!(internal_card(name), None, "{name}");
        }
    }
}
