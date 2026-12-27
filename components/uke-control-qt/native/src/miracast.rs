// SPDX-License-Identifier: MIT

use std::net::{Ipv4Addr, SocketAddrV4};

pub mod rtsp;
mod desktop;
mod network;
pub use network::address_for as p2p_link;
pub use network::{sources, receive_from};
mod sender;
pub use sender::uke_qt_android_auto_available;
pub const VIDEO_PID: u16 = 0x1011;
pub const AUDIO_PID: u16 = 0x1100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureMode {
    Mirror,
    Extend,
    Window,
    File,
    Sink,
}

impl CaptureMode {
    pub fn from_argument(value: &str) -> Option<Self> {
        match value {
            "mirror" => Some(Self::Mirror),
            "extend" => Some(Self::Extend),
            "window" => Some(Self::Window),
            "file" => Some(Self::File),
            "sink" => Some(Self::Sink),
            _ => None,
        }
    }
}

pub fn valid_link(address: Ipv4Addr, prefix: u8) -> bool {
    address.is_private() && (16..=30).contains(&prefix)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VideoMode {
    pub width: u16,
    pub height: u16,
    pub fps: u8,
    cea_bit: u8,
    minimum_level: u8,
}

const VIDEO_MODES: [VideoMode; 5] = [
    VideoMode { width: 1920, height: 1080, fps: 60, cea_bit: 8, minimum_level: 0x10 },
    VideoMode { width: 1920, height: 1080, fps: 30, cea_bit: 7, minimum_level: 0x04 },
    VideoMode { width: 1280, height: 720, fps: 60, cea_bit: 6, minimum_level: 0x02 },
    VideoMode { width: 1280, height: 720, fps: 30, cea_bit: 5, minimum_level: 0x01 },
    VideoMode { width: 640, height: 480, fps: 60, cea_bit: 0, minimum_level: 0x01 },
];

impl VideoMode {
    pub fn full_hd_60(self) -> bool { self == VIDEO_MODES[0] }

    pub fn h264_level(self) -> &'static str {
        match self.minimum_level {
            0x10 => "4.2",
            0x04 => "4",
            0x02 => "3.2",
            _ => "3.1",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioMode {
    Aac,
    Lpcm,
}

#[derive(Default, Debug, Eq, PartialEq)]
pub struct InputCapabilities {
    pub keyboard_usb: bool,
    pub keyboard_bluetooth: bool,
    pub mouse_usb: bool,
    pub mouse_bluetooth: bool,
    pub single_touch: bool,
    pub multi_touch: bool,
}

impl InputCapabilities {
    fn parse(value: &str) -> Self {
        let mut result = Self::default();
        for section in value.split(';') {
            let Some((key, list)) = section.trim().split_once('=') else { continue };
            let has = |name: &str| list.split(',').any(|item| item.trim().eq_ignore_ascii_case(name));
            if key.eq_ignore_ascii_case("hidc_cap_list") {
                result.keyboard_usb = has("Keyboard/USB");
                result.keyboard_bluetooth = has("Keyboard/BT");
                result.mouse_usb = has("Mouse/USB");
                result.mouse_bluetooth = has("Mouse/BT");
            } else if key.eq_ignore_ascii_case("generic_cap_list") {
                result.single_touch = has("SingleTouch");
                result.multi_touch = has("MultiTouch");
            }
        }
        result
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct ReceiverOffer {
    pub video: VideoMode,
    pub audio: Option<AudioMode>,
    pub rtp_port: u16,
    pub rtcp_port: u16,
    pub input: InputCapabilities,
}

impl ReceiverOffer {
    pub fn parse(value: &str) -> Option<Self> {
        if value.len() > 16384 {
            return None;
        }
        let get = |key: &str| value.lines().find_map(|line| {
            let (name, text) = line.split_once(':')?;
            name.eq_ignore_ascii_case(key).then(|| text.trim())
        });
        let video = get("wfd_video_formats")?;
        // Different descriptors may appear in one reply. The first is preceded
        // by the native-mode and preferred-display bytes.
        let descriptors = video.split(',').enumerate().filter_map(|(index, item)| {
            let mut words = item.split_ascii_whitespace().skip(if index == 0 { 2 } else { 0 });
            let profile = u8::from_str_radix(words.next()?, 16).ok()?;
            let levels = u8::from_str_radix(words.next()?, 16).ok()?;
            let cea = u32::from_str_radix(words.next()?, 16).ok()?;
            Some((profile, levels, cea))
        }).collect::<Vec<_>>();
        let video = *VIDEO_MODES.iter().find(|mode| descriptors.iter().any(|(profile, levels, cea)| {
            profile & 1 != 0 && cea & (1 << mode.cea_bit) != 0 && levels & !(mode.minimum_level - 1) != 0
        }))?;
        let audio = get("wfd_audio_codecs").and_then(|offer| {
            let supports = |name: &str, mask| offer.split(',').any(|descriptor| {
                let mut parts = descriptor.split_ascii_whitespace();
                parts.next().is_some_and(|codec| codec.eq_ignore_ascii_case(name)) &&
                    parts.next().and_then(|modes| u32::from_str_radix(modes, 16).ok())
                        .is_some_and(|modes| modes & mask != 0)
            });
            if supports("AAC", 1) { Some(AudioMode::Aac) }
            else if supports("LPCM", 2) { Some(AudioMode::Lpcm) }
            else { None }
        });
        let mut ports = get("wfd_client_rtp_ports")?.split_ascii_whitespace();
        if !ports.next()?.eq_ignore_ascii_case("RTP/AVP/UDP;unicast") {
            return None;
        }
        let rtp_port = ports.next()?.parse().ok()?;
        let rtcp_port = ports.next()?.parse().ok()?;
        if rtp_port == 0 || ports.next()? != "mode=play" {
            return None;
        }
        let input = get("wfd_uibc_capability").map(InputCapabilities::parse).unwrap_or_default();
        Some(Self { video, audio, rtp_port, rtcp_port, input })
    }

    pub fn presentation(&self, local: SocketAddrV4) -> String {
        let audio = match self.audio {
            Some(AudioMode::Aac) => "AAC 00000001 00",
            Some(AudioMode::Lpcm) => "LPCM 00000002 00",
            None => "none",
        };
        format!(concat!(
            "wfd_video_formats: 00 00 01 {:02x} {:08x} 00000000 00000000 00 0000 0000 00 none none\r\n",
            "wfd_audio_codecs: {}\r\n",
            "wfd_presentation_URL: rtsp://{}/wfd1.0/streamid=0 none\r\n",
            "wfd_client_rtp_ports: RTP/AVP/UDP;unicast {} {} mode=play\r\n",
            "wfd_content_protection: none\r\n"),
            self.video.minimum_level, 1u32 << self.video.cea_bit, audio, local, self.rtp_port, self.rtcp_port)
    }
}

pub fn available_sink(elements: &[u8]) -> bool { available_peer(elements, false) }

fn available_peer(mut elements: &[u8], receiving: bool) -> bool {
    while let [id, high, low, rest @ ..] = elements {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let Some(payload) = rest.get(..length) else { return false };
        if *id == 0 {
            let [first, second, ..] = payload else { return false };
            let information = u16::from_be_bytes([*first, *second]);
            if length != 6 || information & 0x30 != 0x10 { return false; }
            return if receiving {
                matches!(information & 3, 0 | 3) && u16::from_be_bytes([payload[2], payload[3]]) == 7236
            } else { matches!(information & 3, 1 | 3) };
        }
        elements = &rest[length..];
    }
    false
}

/// # Safety
/// `elements` must identify `length` readable bytes for the duration of the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_wfd_available_sink(elements: *const u8, length: usize) -> bool {
    if elements.is_null() || length > 4096 {
        return false;
    }
    available_sink(unsafe { std::slice::from_raw_parts(elements, length) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M7: &str = concat!(
        "wfd_audio_codecs: LPCM 00000003 00, AAC 00000001 00\r\n",
        "wfd_video_formats: 40 00 01 10 000001e3 0f3fffff 00000fff 00 0000 00c8 01 none none\r\n",
        "wfd_uibc_capability: input_category_list=GENERIC, HIDC; generic_cap_list=SingleTouch, MultiTouch; hidc_cap_list=Keyboard/USB, Keyboard/BT, MultiTouch/USB;port=none\r\n",
        "wfd_client_rtp_ports: RTP/AVP/UDP;unicast 19000 0 mode=play\r\n",
    );

    #[test]
    fn selects_the_samsungs_advertised_1080p60_aac_profile_and_input_intersection() {
        let offer = ReceiverOffer::parse(M7).unwrap();
        assert_eq!(offer.video, VIDEO_MODES[0]);
        assert_eq!(offer.audio, Some(AudioMode::Aac));
        assert!(offer.input.keyboard_usb && offer.input.keyboard_bluetooth);
        assert!(!offer.input.mouse_usb && !offer.input.mouse_bluetooth);
        assert!(offer.input.single_touch && offer.input.multi_touch);
        let reply = offer.presentation("10.42.0.1:7236".parse().unwrap());
        assert!(reply.contains("00 00 01 10 00000100"));
        assert!(reply.ends_with("wfd_content_protection: none\r\n"));
        assert_eq!((VIDEO_PID, AUDIO_PID), (4113, 4352));
    }

    #[test]
    fn refuses_invalid_transport_and_handles_a_lower_video_level() {
        assert!(ReceiverOffer::parse(&M7.replace("19000", "65536")).is_none());
        let lower = M7.replace("01 10 000001e3", "01 04 000001e3");
        assert_eq!(ReceiverOffer::parse(&lower).unwrap().video.fps, 30);
        assert!(ReceiverOffer::parse(&M7.replace("000001e3", "invalid!")).is_none());
    }

    #[test]
    fn filters_busy_and_source_only_peers_and_rejects_truncation() {
        let element = [0, 0, 6, 1, 17, 28, 68, 0, 54];
        assert!(available_sink(&element));
        assert!(!available_sink(&element[..7]));
        let mut busy = element;
        busy[4] = 1;
        assert!(!available_sink(&busy));
        let mut source = element;
        source[4] = 16;
        assert!(!available_sink(&source));
    }
}
