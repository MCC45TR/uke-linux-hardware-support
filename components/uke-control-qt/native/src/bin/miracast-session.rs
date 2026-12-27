// SPDX-License-Identifier: MIT
use ashpd::desktop::{
    screencast::{
        CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType,
        StartCastOptions,
    },
    CreateSessionOptions, PersistMode,
};
use gstreamer as gst;
use gst::prelude::*;
use std::{
    error::Error,
    io::{self, BufRead, Write},
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    os::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd},
    process::Command,
    time::Duration,
};
use tokio::{io::unix::AsyncFd, time};
#[cfg(test)]
use tokio::net::TcpListener;
use tokio::runtime::Builder;
use uke_control_qt_native::miracast::{
    rtsp::{Control, Frame, METHODS},
    AudioMode, CaptureMode, ReceiverOffer, AUDIO_PID, VIDEO_PID,
};

#[path = "../miracast/sink.rs"]
mod sink;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PORT: u16 = 7236;
const SOURCE_RTP: u16 = 19000;
const HANDSHAKE: Duration = Duration::from_secs(20);

struct Media {
    pipeline: gst::Pipeline,
    held_tracks: Vec<(gst::Pad, gst::PadProbeId)>,
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn default_audio_monitor() -> Result<String> {
    let output = Command::new("/usr/bin/pactl").arg("get-default-sink").output()?;
    let name = std::str::from_utf8(&output.stdout)?.trim();
    if !output.status.success() || name.is_empty() || name.len() > 240
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Could not identify the current desktop audio output".into());
    }
    Ok(format!("{name}.monitor"))
}

// On Uke both H.264 decoders have the same autoplug rank. decodebin
// can expose DMA_DRM from the raw V4L2 decoder before the software
// scaler has advertised its required memory type. The Iris VA frontend
// negotiates linear NV12, keeping decode and encode on the same VPU.
// Only this file sender process changes its in-memory plugin registry.
fn file_decoder_ranks(compatible: &[u8], va: bool, direct: bool) -> Option<(i32, i32)> {
    (va && direct && compatible.split(|&c| c == 0).any(|board| board == b"xiaomi,uke"))
        .then_some((512, 0))
}

fn prefer_iris_file_decoder() {
    let Some(va) = gst::ElementFactory::find("vah264dec") else { return; };
    let Some(direct) = gst::ElementFactory::find("v4l2h264dec") else { return; };
    let Ok(compatible) = std::fs::read("/proc/device-tree/compatible") else { return; };
    if let Some((va_rank, direct_rank)) = file_decoder_ranks(&compatible,
        va.rank() > gst::Rank::NONE, direct.rank() > gst::Rank::NONE) {
        va.set_rank(va_rank.into());
        direct.set_rank(direct_rank.into());
    }
}

enum Input {
    Portal(RawFd, u32),
    File { path: String, video: bool, audio: bool, duration_ms: u64, nv12: bool },
}

fn linear_nv12(caps: &gst::CapsRef) -> bool {
    caps.is_fixed() && caps.structure(0).is_some_and(|s|
        s.name() == "video/x-raw" && s.get::<&str>("format").ok() == Some("NV12"))
        && caps.features(0).is_some_and(|f| f.contains("memory:SystemMemory"))
}

impl Input {
    fn file(path: String) -> Result<Self> {
        prefer_iris_file_decoder();
        let file = std::path::Path::new(&path);
        if !file.is_absolute() || !file.is_file() {
            return Err("Choose a local media file".into());
        }
        // Preroll to private sinks before contacting the receiver. Missing tracks
        // get a finite black or silent companion for the negotiated WFD format.
        let probe = gst::ElementFactory::make("playbin").build()?;
        let video_sink = gst::ElementFactory::make("fakesink").build()?;
        probe.set_property("video-sink", &video_sink);
        for key in ["audio-sink", "text-sink"] {
            probe.set_property(key, gst::ElementFactory::make("fakesink").build()?);
        }
        probe.set_property("uri", gst::glib::filename_to_uri(file, None)?.as_str());
        let ready = probe.set_state(gst::State::Paused).is_ok()
            && probe.state(gst::ClockTime::from_seconds(8)).1 == gst::State::Paused;
        let video = probe.property::<i32>("n-video") > 0;
        let audio = probe.property::<i32>("n-audio") > 0;
        let nv12 = video && video_sink.static_pad("sink")
            .and_then(|pad| pad.current_caps()).is_some_and(|caps| linear_nv12(&caps));
        let duration_ms = probe.query_duration::<gst::ClockTime>().map_or(0, |t| t.mseconds());
        probe.set_state(gst::State::Null)?;
        if !ready || !(audio || video) || (!(audio && video) && !(1..=86400000).contains(&duration_ms)) {
            return Err("This media file cannot be played".into());
        }
        Ok(Self::File { path, video, audio, duration_ms, nv12 })
    }

    fn tracks(&self, fps: u16) -> (String, String, &'static str) {
        match self {
            Self::Portal(..) => (
                format!("pipewiresrc name=desktop keepalive-time={} ! video/x-raw,pixel-aspect-ratio=1/1", 2000 / fps),
                "pulsesrc name=system_audio latency-time=10000 buffer-time=50000".into(), ""),
            Self::File { video, audio, duration_ms, .. } => (
                if *video { "decoded. ! video/x-raw ! queue".into() }
                else { format!("videotestsrc pattern=black num-buffers={} ! video/x-raw,framerate={fps}/1", (duration_ms * u64::from(fps)).div_ceil(1000)) },
                if *audio { "decoded. ! audio/x-raw ! queue".into() }
                else { format!("audiotestsrc wave=silence samplesperbuffer=480 num-buffers={} ! audio/x-raw,rate=48000", duration_ms.div_ceil(10)) },
                "filesrc name=input ! decodebin name=decoded"),
        }
    }
}

// Discard stale input before scaling. Do not put the leaky queue after
// duplication: a quiet desktop can supply several frame periods at once.
// Keep low fixed capture rates, but negotiate a nonzero upper rate even
// for variable-rate PipeWire input. Repeat only the smaller NV12 frames.
fn video_path(input: &Input, fps: u8) -> String {
    // Iris can already deliver NV12 in system memory. Avoid worker
    // synchronization on a scale-only file while keeping parallel RGB
    // conversion for screens and other file formats.
    let workers = if matches!(input, Input::File { nv12: true, .. }) { 1 } else { 4 };
    let scale = format!("videoconvertscale add-borders=true n-threads={workers}");
    if matches!(input, Input::File { .. }) {
        return format!("videorate skip-to-first=true ! video/x-raw,framerate={fps}/1 ! {scale}");
    }
    format!("queue max-size-buffers=2 max-size-bytes=0 max-size-time=0 leaky=downstream \
             ! videorate drop-only=true max-rate={fps} skip-to-first=true \
             ! video/x-raw,framerate={fps}/1;video/x-raw,framerate=[1/1000,{fps}/1] \
             ! {scale} ! videorate name=pace skip-to-first=true max-duplication-time=150000000")
}

// Keep RTP on the selected group when two adapters have overlapping
// private prefixes. Use the kernel's per-socket video queue, never a
// global qdisc, CPU boost or a persistent Wi-Fi power policy.
fn bind_group(socket: &impl AsRawFd, device: &str) -> io::Result<()> {
    if !device.starts_with("p2p-") || device.len() >= libc::IFNAMSIZ {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = std::ffi::CString::new(device).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: the nonempty NUL-terminated name is alive across setsockopt.
    let rc = unsafe { libc::setsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_BINDTODEVICE,
        name.as_ptr().cast(), name.as_bytes_with_nul().len() as libc::socklen_t) };
    if rc != 0 { return Err(io::Error::last_os_error()); }
    Ok(())
}

fn group_for(local: Ipv4Addr) -> io::Result<String> {
    let mut matches = std::fs::read_dir("/sys/class/net")?.flatten()
        .filter_map(|d| d.file_name().into_string().ok()).filter(|name| {
            uke_control_qt_native::miracast::p2p_link(name).is_some_and(|(address, _)| address == local)
        });
    let device = matches.next().ok_or_else(|| io::Error::other("Wi-Fi Direct group disappeared"))?;
    if matches.next().is_some() { return Err(io::Error::other("Ambiguous Wi-Fi Direct interface")); }
    Ok(device)
}

fn media_socket(local: Ipv4Addr, port: u16, device: &str) -> io::Result<std::net::UdpSocket> {
    let socket = std::net::UdpSocket::bind((local, port))?;
    bind_group(&socket, device)?;
    Ok(socket)
}

fn transmitter(local: Ipv4Addr, peer: Ipv4Addr, port: u16, live: bool) -> io::Result<std::net::UdpSocket> {
    let socket = media_socket(local, SOURCE_RTP, &group_for(local)?)?;
    socket.connect((peer, port))?;
    let set = |level, option, value: libc::c_int| {
        // SAFETY: the kernel copies one integer from the live stack slot.
        let rc = unsafe { libc::setsockopt(socket.as_raw_fd(), level, option,
            std::ptr::addr_of!(value).cast(), std::mem::size_of_val(&value) as libc::socklen_t) };
        if rc != 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
    };
    set(libc::IPPROTO_IP, libc::IP_TOS, if live { 32 << 2 } else { 26 << 2 })?;
    set(libc::SOL_SOCKET, libc::SO_PRIORITY, if live { 5 } else { 4 })?;
    Ok(socket)
}

impl Media {
    // A live aggregator can time out with just the audio caps negotiated.
    // Allow both sets of caps through before the first program map. The
    // first IDR stays queued. The startup timer can still abort both pads.
    fn prime_tracks(&mut self) -> Result<()> {
        let mux = self.pipeline.by_name("mux").ok_or("Missing transport multiplexer")?;
        for pid in [VIDEO_PID, AUDIO_PID] {
            let pad = mux.static_pad(&format!("sink_{pid}")).ok_or("Missing Miracast track")?;
            let id = pad.add_probe(gst::PadProbeType::BUFFER | gst::PadProbeType::BLOCK,
                |_, _| gst::PadProbeReturn::Ok).ok_or("Cannot hold the first media buffer")?;
            self.held_tracks.push((pad, id));
        }
        Ok(())
    }

    fn release_if_ready(&mut self) {
        if self.held_tracks.iter().all(|(pad, _)| pad.is_blocking() && pad.current_caps().is_some()) {
            for (pad, id) in self.held_tracks.drain(..) {
                pad.remove_probe(id);
            }
        }
    }

    fn start(input: &Input, local: Ipv4Addr, peer: Ipv4Addr, offer: &ReceiverOffer) -> Result<Self> {
        if offer.audio != Some(AudioMode::Aac) {
            return Err("This receiver did not offer a compatible AAC audio mode".into());
        }
        let size = offer.video;
        let fps = size.fps;
        let level = size.h264_level();
        let bitrate = match size.width {
            3840 => 36_000,
            2560 => 24_000,
            1920 => 16_000,
            1280 => 8_000,
            _ => 4_000,
        };
        let encoder = if gst::ElementFactory::find("v4l2h264enc").is_some() {
            format!("v4l2h264enc name=encoder extra-controls=\"controls,video_bitrate_mode=1,video_bitrate={},video_gop_size={},video_b_frames=0\"",
                bitrate * 1000, fps - 1)
        } else {
            format!("vah264enc name=encoder bitrate={bitrate} cpb-size={} rate-control=cbr key-int-max={fps} \
                     ref-frames=1 b-frames=0 cabac=false dct8x8=false", bitrate / 10)
        };
        let (video_in, audio_in, file) = input.tracks(u16::from(fps));
        let live = matches!(input, Input::Portal(..));
        let convert = video_path(input, fps);
        // WMM video, scoped to the unicast stream. CS4 for interactive
        // sharing and AF31 for file playback (RFC 8325).
        let source = format!(
            "{video_in} \
             ! {convert} \
             ! video/x-raw,format=NV12,width={},height={},pixel-aspect-ratio=1/1,framerate={fps}/1,colorimetry=bt709 \
             ! {encoder} ! video/x-h264,profile=constrained-baseline,level=(string){level} ! h264parse config-interval=-1 \
             ! video/x-h264,stream-format=byte-stream,alignment=au \
             ! queue max-size-time=100000000 max-size-buffers=0 max-size-bytes=0 ! mux.sink_{VIDEO_PID}",
            size.width, size.height
        );
        let audio = format!(
            "{audio_in} \
             ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=2 \
             ! fdkaacenc bitrate=128000 ! aacparse ! audio/mpeg,mpegversion=4,stream-format=adts \
             ! queue max-size-time=100000000 max-size-buffers=0 max-size-bytes=0 ! mux.sink_{AUDIO_PID}"
        );
        // Read ahead after compression. Delay the packet clock by the same
        // amount so the initial buffers never go out as a burst. Interactive
        // screen and window sharing must not pay this startup latency.
        let (ahead, delay) = if live { ("", 0) } else {
            ("queue name=read_ahead max-size-time=1500000000 max-size-bytes=8388608 max-size-buffers=0 ! ", 750_000_000)
        };
        let description = format!(
            "mpegtsmux name=mux alignment=7 ! {ahead}rtpmp2tpay pt=33 ssrc=1 seqnum-offset=0 timestamp-offset=0 perfect-rtptime=false \
             ! udpsink name=transport close-socket=false host={peer} port={} ts-offset={delay} sync=true async=false {file} {source} {audio}",
            offer.rtp_port
        );
        let pipeline = gst::parse::launch(&description)?.downcast::<gst::Pipeline>()
            .map_err(|_| "The Miracast media graph is not a pipeline")?;
        let mut media = Self { pipeline, held_tracks: Vec::new() };
        let socket = transmitter(local, peer, offer.rtp_port, live)?;
        media.pipeline.by_name("transport").ok_or("Missing transport socket")?
            .set_property("socket", gio::Socket::from_fd(socket.into())?);
        match input {
            Input::Portal(remote, node) => {
                let desktop = media.pipeline.by_name("desktop").ok_or("PipeWire capture is unavailable")?;
                desktop.set_property("fd", *remote);
                desktop.set_property("path", node.to_string());
                let audio = media.pipeline.by_name("system_audio").ok_or("Desktop audio capture is unavailable")?;
                audio.set_property("device", default_audio_monitor()?);
            }
            Input::File { path, .. } => {
                media.pipeline.by_name("input").ok_or("Missing media input")?.set_property("location", path.as_str());
            }
        }
        if live { media.prime_tracks()?; }
        media.pipeline.set_state(gst::State::Playing)?;
        Ok(media)
    }

    fn bytes_sent(&self) -> u64 {
        self.pipeline.by_name("transport").expect("named UDP sink").property("bytes-served")
    }

    fn request_keyframe(&self) {
        if let Some(pad) = self.pipeline.by_name("encoder").and_then(|encoder| encoder.static_pad("src")) {
            let event = gst::event::CustomUpstream::new(gst::Structure::builder("GstForceKeyUnit")
                .field("running-time", u64::MAX).field("all-headers", true).field("count", 0u32).build());
            pad.send_event(event);
        }
    }
}

fn source_type(mode: CaptureMode) -> SourceType {
    match mode {
        CaptureMode::Mirror => SourceType::MONITOR,
        CaptureMode::Extend => SourceType::VIRTUAL,
        CaptureMode::Window => SourceType::WINDOW,
        CaptureMode::File | CaptureMode::Sink => unreachable!("file input bypasses screenshot portals"),
    }
}

async fn portal_session(mode: CaptureMode) -> Result<()> {
    let portal = time::timeout(HANDSHAKE, Screencast::new()).await??;
    let session = time::timeout(HANDSHAKE, portal.create_session(CreateSessionOptions::default())).await??;
    let result = async {
        let source = source_type(mode);
        let options = SelectSourcesOptions::default().set_sources(source).set_multiple(false)
            .set_cursor_mode(if mode == CaptureMode::Window { CursorMode::HIDDEN } else { CursorMode::EMBEDDED }).set_persist_mode(PersistMode::DoNot);
        time::timeout(HANDSHAKE, portal.select_sources(&session, options)).await??.response()?;
        let response = time::timeout(Duration::from_secs(75), portal.start(&session, None, StartCastOptions::default()))
            .await??.response()?;
        let [stream] = response.streams() else { return Err("Choose exactly one screen to share".into()); };
        if stream.source_type() != Some(source) || stream.pipe_wire_node_id() == 0 {
            return Err("Plasma did not provide the requested screen type".into());
        }
        let fd = time::timeout(HANDSHAKE, portal.open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default())).await??;
        share(Input::Portal(fd.as_raw_fd(), stream.pipe_wire_node_id())).await
    }.await;
    let _ = time::timeout(Duration::from_secs(4), session.close()).await;
    result
}

async fn share(input: Input) -> Result<()> {
    println!("portal-ready");
    io::stdout().flush()?;
    let (local, prefix) = time::timeout(Duration::from_secs(85), tokio::task::spawn_blocking(read_link)).await???;
    serve(local, prefix, input).await
}

fn read_link() -> io::Result<(Ipv4Addr, u8)> {
    use std::io::Read;
    let mut line = String::new();
    io::stdin().lock().take(64).read_line(&mut line)?;
    let Some((address, mask)) = line.trim().split_once('/') else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let ip: Ipv4Addr = address.parse().map_err(|_| io::ErrorKind::InvalidInput)?;
    let prefix: u8 = mask.parse().map_err(|_| io::ErrorKind::InvalidInput)?;
    if !uke_control_qt_native::miracast::valid_link(ip, prefix) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok((ip, prefix))
}

async fn response(control: &mut Control, sequence: u32) -> Result<Frame> {
    time::timeout(HANDSHAKE, async {
        loop {
            let frame = control.read().await?;
            if frame.sequence == sequence && frame.method().is_none() {
                if frame.success() {
                    return Ok(frame);
                }
                return Err("The receiver rejected the Miracast request".into());
            }
            match frame.method() {
                Some("OPTIONS") => control.respond(frame.sequence, &format!("Public: {METHODS}\r\n")).await?,
                Some("GET_PARAMETER" | "SET_PARAMETER") => control.respond(frame.sequence, "").await?,
                _ => return Err("Unexpected RTSP response during negotiation".into()),
            }
        }
    }).await?
}

// A sink may send OPTIONS or a keepalive between the response to the
// SETUP trigger and SETUP itself, or between SETUP and PLAY. Bound the
// entire wait, including replies, so chatter cannot extend the deadline.
async fn next_request(control: &mut Control, expected: &str, header: &str) -> Result<Frame> {
    time::timeout(HANDSHAKE, async {
        loop {
            let frame = control.read().await?;
            match frame.method() {
                Some(method) if method == expected => return Ok(frame),
                Some("OPTIONS") => control.respond(frame.sequence, &format!("Public: {METHODS}\r\n")).await?,
                Some("GET_PARAMETER") => control.respond(frame.sequence, header).await?,
                _ => return Err("Unexpected Miracast playback request".into()),
            }
        }
    }).await?
}

fn valid_transport(value: &str, rtp: u16) -> bool {
    if rtp == 0 || rtp == u16::MAX || value.contains(',') { return false; }
    let mut fields = value.split(';').map(str::trim);
    if !fields.next().is_some_and(|scheme| scheme.eq_ignore_ascii_case("RTP/AVP/UDP")) {
        return false;
    }
    let mut unicast = false;
    let mut ports = None;
    for field in fields {
        if field.eq_ignore_ascii_case("unicast") { unicast = true; }
        if field.eq_ignore_ascii_case("multicast") { return false; }
        if let Some((key, val)) = field.split_once('=') {
            if key.trim().eq_ignore_ascii_case("client_port") && ports.replace(val.trim()).is_some() {
                return false;
            }
        }
    }
    let Some(ports) = ports else { return false; };
    let mut pair = ports.split('-').map(|port| port.trim().parse::<u16>().ok());
    unicast && pair.next() == Some(Some(rtp))
        && pair.next().is_none_or(|second| second == Some(rtp + 1))
        && pair.next().is_none()
}

fn media_events(bus: &gst::Bus) -> io::Result<AsyncFd<OwnedFd>> {
    let fd = bus.pollfd();
    if fd < 0 { return Err(io::Error::other("Cannot monitor the media graph")); }
    // SAFETY: the live bus owns the poll descriptor during this duplication.
    // GStreamer remains the only reader of the underlying event source.
    let owned = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    // SAFETY: the registration exclusively owns the duplicate until
    // deregistration, independently of the lifetime of the bus.
    unsafe { AsyncFd::register_with_interest(owned, tokio::io::Interest::READABLE) }
        .map_err(io::Error::from)
}

async fn serve(local: Ipv4Addr, prefix: u8, input: Input) -> Result<()> {
    let local = SocketAddrV4::new(local, PORT);
    let server = tokio::net::TcpSocket::new_v4()?;
    server.set_reuseaddr(true)?;
    bind_group(&server, &group_for(*local.ip())?)?;
    server.bind(local.into())?;
    let server = server.listen(1)?;
    let (socket, endpoint) = time::timeout(HANDSHAKE, server.accept()).await??;
    let SocketAddr::V4(peer) = endpoint else { return Err("Expected an IPv4 Wi-Fi Direct peer".into()); };
    let mask = u32::MAX << (32 - prefix);
    if peer.ip() == local.ip() || (u32::from(*peer.ip()) & mask) != (u32::from(*local.ip()) & mask) {
        return Err("The receiver is outside the negotiated Wi-Fi Direct link".into());
    }
    drop(server);
    socket.set_nodelay(true)?;
    let mut control = Control::new(socket);
    control.request("OPTIONS", 1, "Require: org.wfa.wfd1.0\r\n", "").await?;
    response(&mut control, 1).await?;
    control.request("GET_PARAMETER", 2, "", concat!(
        "wfd_video_formats\r\nwfd_audio_codecs\r\nwfd_client_rtp_ports\r\n",
        "wfd_content_protection\r\nwfd2_video_formats\r\nwfd2_audio_codecs\r\n"
    )).await?;
    let ceiling = match std::env::var("UKE_MIRACAST_MAX_HEIGHT").as_deref() {
        Ok("2160") => 2160,
        Ok("1440") => 1440,
        _ => 1080,
    };
    let offer = ReceiverOffer::select(&response(&mut control, 2).await?.body, ceiling)
        .ok_or("No supported screen mode or network transport was offered")?;
    if offer.video.fps != 60 || offer.video.height < 1080 {
        return Err("The display does not offer a compatible 60 Hz mode".into());
    }
    if offer.audio != Some(AudioMode::Aac) {
        return Err("The receiver did not offer a compatible AAC audio mode".into());
    }
    control.request("SET_PARAMETER", 3, "", &offer.presentation(local)).await?;
    response(&mut control, 3).await?;
    control.request("SET_PARAMETER", 4, "", "wfd_trigger_method: SETUP\r\n").await?;
    response(&mut control, 4).await?;
    let setup = next_request(&mut control, "SETUP", "").await?;
    let rtp = offer.rtp_port;
    if !setup.headers.get("transport").is_some_and(|value| valid_transport(value, rtp)) {
        return Err("The receiver proposed an incompatible RTP transport".into());
    }
    let session = format!("{:08x}", std::process::id());
    let header = format!("Session: {session}\r\n");
    control.respond(setup.sequence, &format!(
        "Session: {session};timeout=60\r\nTransport: RTP/AVP/UDP;unicast;client_port={rtp}-{};server_port={SOURCE_RTP}-{}\r\n",
        rtp + 1, SOURCE_RTP + 1)).await?;
    let play = next_request(&mut control, "PLAY", &header).await?;
    let play_session = play.headers.get("session").and_then(|value| value.split(';').next());
    if play_session.map(str::trim) != Some(session.as_str()) {
        return Err("The receiver did not start the negotiated playback session".into());
    }
    control.respond(play.sequence, &header).await?;
    let mut media = Media::start(&input, *local.ip(), *peer.ip(), &offer)?;
    // Playing is asynchronous. Do not claim streaming when the encoder
    // has failed to negotiate or the transport has not sent any data.
    let mut sent = 0;
    let start = time::Instant::now();
    let mut first_packet = time::interval(Duration::from_millis(25));
    let bus = media.pipeline.bus().ok_or("The media graph has no event bus")?;
    let events = media_events(&bus)?;
    let interval = Duration::from_secs(12);
    let mut keepalive = time::interval_at(time::Instant::now() + interval, interval);
    keepalive.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let mut sequence = 4;
    let mut last_idr: Option<time::Instant> = None;
    let mut pending = 0u8;
    loop {
        tokio::select! {
            frame = control.read() => {
                let frame = frame?;
                match frame.method() {
                    Some("TEARDOWN") => {
                        control.respond(frame.sequence, &header).await?;
                        return Ok(());
                    }
                    Some("SET_PARAMETER") => {
                        if frame.body.lines().any(|line| line.trim().eq_ignore_ascii_case("wfd_idr_request"))
                            && last_idr.is_none_or(|when| when.elapsed() >= Duration::from_millis(250))
                        {
                            media.request_keyframe();
                            last_idr = Some(time::Instant::now());
                        }
                        control.respond(frame.sequence, &header).await?;
                    }
                    Some("OPTIONS") => control.respond(frame.sequence, &format!("Public: {METHODS}\r\n")).await?,
                    Some("GET_PARAMETER") => {
                        control.respond(frame.sequence, &header).await?;
                    }
                    None if frame.sequence == sequence && frame.success() => pending = 0,
                    _ => (),
                }
            }
            _ = first_packet.tick(), if sent == 0 => {
                media.release_if_ready();
                sent = media.bytes_sent();
                if sent != 0 {
                    println!("streaming {} {} {}", offer.video.width, offer.video.height, offer.video.fps);
                    io::stdout().flush()?;
                } else if start.elapsed() >= Duration::from_secs(8) {
                    return Err("No Miracast media reached the network".into());
                }
            }
            _ = keepalive.tick() => {
                let now = media.bytes_sent();
                if now == sent { return Err("Miracast media output stalled".into()); }
                sent = now;
                // Allow a second heartbeat inside the advertised 60 s session.
                if pending >= 2 { return Err("The receiver stopped acknowledging the stream".into()); }
                sequence += 1;
                control.request("GET_PARAMETER", sequence, &header, "").await?;
                pending += 1;
            }
            event = events.readable() => {
                let mut event = event?;
                while let Some(message) = bus.pop() {
                    match message.view() {
                        gst::MessageView::Eos(_) if media.bytes_sent() == 0 => return Err("No media was sent".into()),
                        gst::MessageView::Eos(_) => return Ok(()),
                        gst::MessageView::Latency(_) => { media.pipeline.recalculate_latency()?; }
                        gst::MessageView::Error(error) => return Err(format!("Media stream: {}", error.error()).into()),
                        _ => (),
                    }
                }
                event.clear_ready();
            }
        }
    }
}

fn run() -> Result<()> {
    let mut arguments = std::env::args().skip(1);
    let action = arguments.next().ok_or("Missing wireless display action")?;
    if unsafe { libc::geteuid() } == 0 { return Err("Use the desktop account".into()); }
    if action == "android-auto" && arguments.next().is_none() {
        use std::os::unix::process::CommandExt;
        if !uke_control_qt_native::miracast::uke_qt_android_auto_available() {
            return Err("The OpenAuto Android Auto receiver is unavailable".into());
        }
        return Err(Command::new("/usr/bin/autoapp").exec().into());
    }
    if action == "sources" || action == "receive" {
        let id = if action == "receive" { Some(arguments.next().ok_or("Choose a source ID")?) } else { None };
        if arguments.next().is_some() { return Err("Unexpected wireless display arguments".into()); }
        let runtime = Builder::new_current_thread().enable_io().enable_time().build()?;
        return runtime.block_on(async {
            if let Some(id) = id {
                std::env::set_var("GST_VA_ALL_DRIVERS", "1");
                gst::init()?;
                let (link, local, prefix) = uke_control_qt_native::miracast::receive_from(&id).await?;
                tokio::select! {
                    result = sink::play(local, prefix) => result,
                    _ = link.ended() => Err("Wi-Fi Direct group closed".into()),
                }
            } else {
                println!("{}", uke_control_qt_native::miracast::sources().await?);
                Ok(())
            }
        });
    }
    let mode = CaptureMode::from_argument(&action)
        .ok_or("Expected mirror, extend, window, file or sink")?;
    let file = if mode == CaptureMode::File { Some(arguments.next().ok_or("Missing media file")?) } else { None };
    if arguments.next().is_some() || unsafe { libc::geteuid() } == 0 {
        return Err("Run Miracast as the desktop session user".into());
    }
    // The registered Iris VA driver is needed for the proven 1080p60 path.
    std::env::set_var("GST_VA_ALL_DRIVERS", "1");
    gst::init()?;
    let runtime = Builder::new_current_thread().enable_io().enable_time().build()?;
    let result = match file {
        None if mode == CaptureMode::Sink => runtime.block_on(sink::receive()),
        Some(path) => runtime.block_on(share(Input::file(path)?)),
        None => runtime.block_on(portal_session(mode)),
    };
    runtime.shutdown_timeout(Duration::from_millis(250));
    result
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn live_mux_waits_for_both_first_buffers_and_releases_once() {
        gst::init().unwrap();
        // Use core elements to exercise the same probes without an encoder.
        let description = format!(
            "funnel name=mux ! fakesink sync=false async=false \
             fakesrc is-live=true num-buffers=1 sizetype=fixed sizemax=64 ! application/octet-stream ! mux.sink_{VIDEO_PID} \
             fakesrc is-live=true num-buffers=1 sizetype=fixed sizemax=64 ! application/octet-stream ! mux.sink_{AUDIO_PID}"
        );
        let pipeline = gst::parse::launch(&description).unwrap().downcast::<gst::Pipeline>().unwrap();
        let mut media = Media { pipeline, held_tracks: Vec::new() };
        media.prime_tracks().unwrap();
        media.release_if_ready();
        assert_eq!(media.held_tracks.len(), 2);
        let bus = media.pipeline.bus().unwrap();
        media.pipeline.set_state(gst::State::Playing).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !media.held_tracks.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
            media.release_if_ready();
        }
        assert!(media.held_tracks.is_empty());
        media.release_if_ready();
        let result = bus.timed_pop_filtered(gst::ClockTime::from_seconds(3),
            &[gst::MessageType::Eos, gst::MessageType::Error]).unwrap();
        assert!(matches!(result.view(), gst::MessageView::Eos(_)));
    }

    use super::*;
    #[test]
    fn file_decoder_selection_requires_the_board_and_both_frontends() {
        let board = b"xiaomi,uke\0qcom,sm7675\0";
        assert_eq!(file_decoder_ranks(board, true, true), Some((512, 0)));
        assert_eq!(file_decoder_ranks(board, false, true), None);
        assert_eq!(file_decoder_ranks(board, true, false), None);
        assert_eq!(file_decoder_ranks(b"xiaomi,uke-other\0qcom,sm7675", true, true), None);
        assert_eq!(file_decoder_ranks(b"", true, true), None);
    }


    #[test]
    fn transport_requires_the_advertised_unicast_port_and_valid_pair() {
        for fields in ["unicast;client_port=19000", " Unicast ; Client_Port = 19000-19001;mode=play"] {
            assert!(valid_transport(&format!("RTP/AVP/UDP;{fields}"), 19000));
        }
        for fields in ["multicast;client_port=19000", "unicast;client_port=19000-malformed",
            "unicast;client_port=19000-19002", "unicast;client_port=19000;client_port=1234",
            "unicast;client_port=19001", "unicast;client_port=19000-19001-19002", "unicast"] {
            assert!(!valid_transport(&format!("RTP/AVP/UDP;{fields}"), 19000));
        }
        assert!(!valid_transport("RTP/AVP/TCP;unicast;client_port=19000", 19000));
        assert!(!valid_transport("RTP/AVP/UDP;unicast;client_port=65535", 65535));
    }

    fn sample_file(nv12: bool) -> Input {
        Input::File { path: String::new(), video: true, audio: true, duration_ms: 1000, nv12 }
    }

    #[test]
    fn only_linear_nv12_files_use_a_single_scaler_worker() {
        gst::init().unwrap();
        for (caps, expected) in [
            ("video/x-raw,format=NV12", true),
            ("video/x-raw(memory:DMABuf),format=NV12", false),
            ("video/x-raw,format=I420", false),
            ("video/x-raw,format=(string){ NV12, BGRx }", false),
            ("video/x-raw", false),
        ] {
            let nv12 = linear_nv12(&caps.parse::<gst::Caps>().unwrap());
            assert_eq!(nv12, expected, "{caps}");
            let path = video_path(&sample_file(nv12), 60);
            assert!(path.ends_with(if expected { "n-threads=1" } else { "n-threads=4" }));
            assert!(!path.contains("leaky"));
        }
    }

    #[test]
    fn live_capture_bounds_duplicate_work_before_scaling_without_dropping_file_frames() {
        let live = video_path(&Input::Portal(-1, 1), 60);
        assert!(live.contains("max-duplication-time=150000000"));
        assert!(live.starts_with("queue max-size-buffers=2"));
        assert!(live.contains("leaky=downstream ! videorate drop-only=true max-rate=60"));
        assert!(live.contains("videoconvertscale add-borders=true n-threads=4 ! videorate name=pace"));
        assert!(Input::Portal(-1, 1).tracks(60).0.contains("keepalive-time=33"));
        let file = video_path(&sample_file(false), 30);
        assert!(file.contains("framerate=30/1 ! videoconvertscale"));
        assert!(!file.contains("leaky") && !file.contains("max-duplication"));
    }

    #[test]
    fn dsi_and_media_keep_their_active_picture_inside_a_square_pixel_output() {
        gst::init().unwrap();
        // The tablet panel is 3200 × 2136. Check the pixels, not just
        // the negotiated caps, including a non-square-pixel media file.
        for (live, geometry, active_width) in [
            (true, "width=1600,height=1068,pixel-aspect-ratio=1/1", 810),
            (false, "width=720,height=576,pixel-aspect-ratio=16/15", 720),
            (false, "width=1280,height=720,pixel-aspect-ratio=1/1", 960),
        ] {
            let input = if live { Input::Portal(-1, 1) } else { sample_file(false) };
            let description = format!(
                "videotestsrc num-buffers=1 pattern=white ! video/x-raw,format=BGRx,{geometry},framerate=60/1 \
                 ! {} ! video/x-raw,format=NV12,width=960,height=540,pixel-aspect-ratio=1/1,framerate=60/1,colorimetry=bt709 \
                 ! fakesink name=end sync=false", video_path(&input, 60));
            let pipeline = gst::parse::launch(&description).unwrap().downcast::<gst::Pipeline>().unwrap();
            let bus = pipeline.bus().unwrap();
            pipeline.set_state(gst::State::Playing).unwrap();
            let result = bus.timed_pop_filtered(gst::ClockTime::from_seconds(4),
                &[gst::MessageType::Eos, gst::MessageType::Error]);
            let frame = pipeline.by_name("end").unwrap().property::<Option<gst::Sample>>("last-sample");
            pipeline.set_state(gst::State::Null).unwrap();
            assert_eq!(result.unwrap().type_(), gst::MessageType::Eos);
            let frame = frame.unwrap();
            let pixels = frame.buffer().unwrap().map_readable().unwrap();
            let line = &pixels[960 * 270..960 * 271];
            let width = line.iter().filter(|&&v| v > 180).count();
            assert!(width.abs_diff(active_width) <= 3, "{geometry} active width {width}");
            assert!(line.iter().position(|&v| v > 180).unwrap().abs_diff((960 - width) / 2) <= 3);
        }
    }

    #[test]
    fn sparse_desktop_repeats_scaled_frames_without_losing_the_output_cadence() {
        gst::init().unwrap();
        let description = format!(
            "videotestsrc is-live=true num-buffers=31 pattern=ball \
             ! video/x-raw,format=BGRx,width=128,height=72,framerate=30/1 \
             ! {} ! video/x-raw,format=NV12,width=96,height=54,framerate=60/1 \
             ! fakesink sync=false", video_path(&Input::Portal(-1, 1), 60));
        let pipeline = gst::parse::launch(&description).unwrap().downcast::<gst::Pipeline>().unwrap();
        let pace = pipeline.by_name("pace").unwrap();
        let bus = pipeline.bus().unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        let result = bus.timed_pop_filtered(gst::ClockTime::from_seconds(5),
            &[gst::MessageType::Eos, gst::MessageType::Error]);
        let converted = pace.property::<u64>("in");
        let encoded = pace.property::<u64>("out");
        pipeline.set_state(gst::State::Null).unwrap();
        assert_eq!(result.unwrap().type_(), gst::MessageType::Eos);
        assert!((1..=31).contains(&converted));
        assert!((59..=63).contains(&encoded), "{converted} scaled, {encoded} sent to encoder");
    }

    #[test]
    fn accepts_interleaved_options_and_keepalive_while_waiting_for_play() {
        Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let mut sink = Control::new(tokio::net::TcpStream::connect(listener.local_addr().unwrap()).await.unwrap());
            let mut source = Control::new(listener.accept().await.unwrap().0);
            sink.request("OPTIONS", 1, "", "").await.unwrap();
            sink.request("GET_PARAMETER", 2, "", "").await.unwrap();
            sink.request("PLAY", 3, "Session: 1234\r\n", "").await.unwrap();
            let play = next_request(&mut source, "PLAY", "Session: 1234\r\n").await.unwrap();
            assert_eq!(play.sequence, 3);
            assert_eq!(sink.read().await.unwrap().headers["public"], METHODS);
            assert_eq!(sink.read().await.unwrap().headers["session"], "1234");
            sink.request("TEARDOWN", 4, "", "").await.unwrap();
            assert!(next_request(&mut source, "SETUP", "").await.is_err());
        });
    }

    #[test]
    fn media_watcher_leaves_the_bus_descriptor_and_messages_to_gstreamer() {
        gst::init().unwrap();
        Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let bus = gst::Bus::new();
            let original = bus.pollfd();
            for _ in 0..3 {
                let events = media_events(&bus).unwrap();
                assert_ne!(events.as_raw_fd(), original);
                bus.post(gst::message::Eos::new()).unwrap();
                let ready = time::timeout(Duration::from_secs(2), events.readable()).await.unwrap().unwrap();
                drop(ready);
                drop(events);
                assert_eq!(bus.pollfd(), original);
                assert!(matches!(bus.pop().unwrap().view(), gst::MessageView::Eos(_)));
                assert!(bus.pop().is_none());
            }
        });
    }

    #[test]
    fn sharing_modes_are_explicit_and_local_files_never_capture_the_session() {
        assert_eq!(source_type(CaptureMode::Window), SourceType::WINDOW);
        assert_eq!(source_type(CaptureMode::Mirror), SourceType::MONITOR);
        assert_eq!(source_type(CaptureMode::Extend), SourceType::VIRTUAL);
        for (video, audio) in [(true, true), (true, false), (false, true)] {
            let file = Input::File { path: "/test ! sentinel".into(), video, audio, duration_ms: 1050, nv12: false };
            let (v, a, source) = file.tracks(60);
            assert!(source.starts_with("filesrc "));
            assert_eq!(v.starts_with("decoded."), video);
            assert_eq!(a.starts_with("decoded."), audio);
            for text in [&v[..], &a[..], source] {
                assert!(!text.contains("pipewiresrc") && !text.contains("pulsesrc") && !text.contains("sentinel"));
            }
        }
    }
}
