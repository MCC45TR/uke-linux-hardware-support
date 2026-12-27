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
            0x80 => "5.2",
            0x40 => "5.1",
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
    revision_two: bool,
    pub video: VideoMode,
    pub audio: Option<AudioMode>,
    pub rtp_port: u16,
    pub rtcp_port: u16,
    pub input: InputCapabilities,
}

impl ReceiverOffer {
    pub fn parse(value: &str) -> Option<Self> {
        Self::select(value, 1080)
    }

    pub fn select(value: &str, ceiling: u16) -> Option<Self> {
        if !matches!(ceiling, 1080 | 1440 | 2160) { return None; }
        if value.len() > 16384 {
            return None;
        }
        let get = |key: &str| value.lines().find_map(|line| {
            let (name, text) = line.split_once(':')?;
            name.eq_ignore_ascii_case(key).then(|| text.trim())
        });
        let r2 = get("wfd2_video_formats").filter(|v| !v.eq_ignore_ascii_case("none"));
        let video = if let Some(list) = r2 {
            extended_mode(list, ceiling)?
        } else {
            legacy_mode(get("wfd_video_formats")?)?
        };
        let revision_two = r2.is_some();
        let audio = get(if revision_two { "wfd2_audio_codecs" } else { "wfd_audio_codecs" }).and_then(|offer| {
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
        Some(Self { revision_two, video, audio, rtp_port, rtcp_port, input })
    }
}

fn legacy_mode(video: &str) -> Option<VideoMode> {
    // Different descriptors may appear in one reply. The first is preceded
    // by the native-mode and preferred-display bytes.
    let descriptors = video.split(',').enumerate().filter_map(|(index, item)| {
        let mut words = item.split_ascii_whitespace().skip(if index == 0 { 2 } else { 0 });
        let profile = u8::from_str_radix(words.next()?, 16).ok()?;
        let levels = u8::from_str_radix(words.next()?, 16).ok()?;
        let cea = u32::from_str_radix(words.next()?, 16).ok()?;
        Some((profile, levels, cea))
    }).collect::<Vec<_>>();
    VIDEO_MODES.iter().find(|mode| descriptors.iter().any(|(profile, levels, cea)| {
        profile & 1 != 0 && cea & (1 << mode.cea_bit) != 0 && levels & !(mode.minimum_level - 1) != 0
    })).copied()
}

// Miracast R2 tables 71, 72 and 76–78. A mode and its level must
// belong to the same AVC constrained-baseline descriptor.
const UHD: VideoMode = VideoMode { width: 3840, height: 2160, fps: 60, cea_bit: 21, minimum_level: 0x80 };
const QHD: VideoMode = VideoMode { width: 2560, height: 1440, fps: 60, cea_bit: 0, minimum_level: 0x40 };

fn extended_mode(value: &str, ceiling: u16) -> Option<VideoMode> {
    let fields: Vec<_> = value.split_ascii_whitespace().collect();
    let (native, fields) = fields.split_first()?;
    let (direct, fields) = fields.split_last()?;
    if native.len() != 2 || !native.bytes().all(|c| c.is_ascii_hexdigit()) ||
       !matches!(*direct, "00" | "01") || fields.is_empty() || fields.len() % 10 != 0 {
        return None;
    }
    let mut best = None;
    for (i, row) in fields.chunks_exact(10).enumerate() {
        let mut numbers = [0u64; 10];
        for (j, bytes) in [2, 2, 4, 12, 12, 12, 2, 4, 4, 2].into_iter().enumerate() {
            let part = if j == 9 && (i + 1) * 10 < fields.len() {
                row[j].strip_suffix(',')?
            } else { row[j] };
            if part.len() != bytes || !part.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
            numbers[j] = u64::from_str_radix(part, 16).ok()?;
        }
        let [codec, profile, level, cea, vesa, ..] = numbers;
        if codec != 1 || profile != 1 || level > 0x80 || !level.is_power_of_two() { continue; }
        for mode in [UHD, QHD, VIDEO_MODES[0]] {
            let present = if mode == QHD { vesa & (1 << 31) != 0 } else { cea & (1 << mode.cea_bit) != 0 };
            if present && mode.height <= ceiling && level >= u64::from(mode.minimum_level)
                && best.is_none_or(|old: VideoMode| old.height < mode.height) {
                best = Some(mode);
            }
        }
    }
    best
}

impl ReceiverOffer {
    pub fn presentation(&self, local: SocketAddrV4) -> String {
        let audio = match self.audio {
            Some(AudioMode::Aac) => "AAC 00000001 00",
            Some(AudioMode::Lpcm) => "LPCM 00000002 00",
            None => "none",
        };
        let audio_field = if self.revision_two { "wfd2_audio_codecs" } else { "wfd_audio_codecs" };
        let level = self.video.minimum_level;
        let video = if self.revision_two {
            let (cea, vesa) = if self.video == QHD { (0, 1u64 << 31) } else { (1u64 << self.video.cea_bit, 0) };
            format!("wfd2_video_formats: 00 01 01 {level:04x} {cea:012x} {vesa:012x} 000000000000 00 0000 0000 00 00")
        } else {
            format!("wfd_video_formats: 00 00 01 {level:02x} {:08x} 00000000 00000000 00 0000 0000 00 none none", 1u32 << self.video.cea_bit)
        };
        format!(concat!(
            "{}\r\n",
            "{}: {}\r\n",
            "wfd_presentation_URL: rtsp://{}/wfd1.0/streamid=0 none\r\n",
            "wfd_client_rtp_ports: RTP/AVP/UDP;unicast {} {} mode=play\r\n",
            "wfd_content_protection: none\r\n"),
            video, audio_field, audio, local, self.rtp_port, self.rtcp_port)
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
    fn selects_only_matching_avc_descriptors_at_or_below_the_requested_60hz_limit() {
        let other = M7.lines().filter(|s| !s.starts_with("wfd_video_formats")).collect::<Vec<_>>().join("\r\n")
            .replace("wfd_audio_codecs", "wfd2_audio_codecs");
        let avc = "01 01 0080 000000200100 000080000000 000000000000 00 0000 0000 00";
        let offer = format!("{other}\r\nwfd2_video_formats: 20 {avc} 00\r\n");
        for (height, mode, masks) in [
            (1080, VIDEO_MODES[0], "0010 000000000100 000000000000"),
            (1440, QHD, "0040 000000000000 000080000000"),
            (2160, UHD, "0080 000000200000 000000000000"),
        ] {
            let selected = ReceiverOffer::select(&offer, height).unwrap();
            assert_eq!(selected.video, mode);
            assert_eq!(selected.audio, Some(AudioMode::Aac));
            let reply = selected.presentation("10.42.0.1:7236".parse().unwrap());
            assert!(reply.starts_with(&format!("wfd2_video_formats: 00 01 01 {masks}")));
            assert!(reply.contains("wfd2_audio_codecs: AAC 00000001 00\r\n"));
            assert!(!reply.contains("wfd_audio_codecs:"));
            assert!(!reply.contains("wfd_video_formats:"));
            assert_eq!(ReceiverOffer::select(&reply, height).unwrap().video, mode);
        }
        let mismatch = offer.replace("wfd2_audio_codecs", "wfd_audio_codecs");
        assert_eq!(ReceiverOffer::select(&mismatch, 2160).unwrap().audio, None);
        let capped = offer.replace(" 0080 ", " 0040 ");
        assert_eq!(ReceiverOffer::select(&capped, 2160).unwrap().video, QHD);
        let hevc = avc.replacen("01 01", "02 01", 1);
        let mixed = capped.replace("20 01", &format!("20 {hevc}, 01"));
        assert_eq!(ReceiverOffer::select(&mixed, 2160).unwrap().video, QHD);
        assert!(ReceiverOffer::select(&offer.replace(avc, &hevc), 2160).is_none());
        assert!(ReceiverOffer::select(&offer.replace(" 0080 ", " 00ff "), 2160).is_none());
        assert!(ReceiverOffer::select(&offer.replace("000080000000", "80000000"), 2160).is_none());
        assert_eq!(ReceiverOffer::select(M7, 2160).unwrap().video, VIDEO_MODES[0]);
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
