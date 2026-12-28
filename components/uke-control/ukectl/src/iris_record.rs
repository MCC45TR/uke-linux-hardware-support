// SPDX-License-Identifier: MIT

pub mod high_rate;

use crate::{media_output::Recording, media_screen::ScreenSession, media_signals::Signals, state};
use gstreamer as gst;
use gst::prelude::*;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::path::Path;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;
use tokio::io::unix::AsyncFd;
use tokio::io::Interest;
use tokio::time::Instant;

mod layers;

// Keep the conversion next to Iris so it can write into the encoder's pool.
const CONVERT: &str = "queue max-size-buffers=4 max-size-time=0 max-size-bytes=0 \
    leaky=downstream ! videorate ! videoconvert ! videoscale add-borders=true";
const SCREEN_CAPS: &str = "video/x-raw,format=NV12,width=1920,height=1080,framerate=30/1,colorimetry=bt709";
const CAMERA_CAPS: &str = "video/x-raw,format=NV12,width=1280,height=720,framerate=30/1,colorimetry=bt709,pixel-aspect-ratio=1/1";
const FILE_OUTPUT: &str = "mux.video_0 matroskamux name=mux ! fdsink name=record sync=false";
const STREAM_QUEUE: &str = "queue leaky=downstream max-size-buffers=6 max-size-bytes=4194304 max-size-time=250000000";
const RTP_OPTIONS: &str = "config-interval=-1 aggregate-mode=none pt=96 mtu=1200";
const TS_OUTPUT: &str = "mpegtsmux name=broadcast alignment=7";
const TS_QUEUE: &str = "queue leaky=downstream max-size-buffers=128 max-size-bytes=0 max-size-time=250000000";
const UDP: &str = "udpsink name=local_stream host=127.0.0.1 bind-address=127.0.0.1 sync=false async=false";
const AUDIO: &str = "pipewiresrc name=audio do-timestamp=false provide-clock=false on-disconnect=error \
    ! queue max-size-buffers=0 max-size-time=1000000000 max-size-bytes=0 \
    ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=[1,2] \
    ! opusenc name=audio_encoder";

const USAGE: &str =
    "Usage: ukectl video iris-record NEW_FILE.mkv [--codec h264|hevc] [--camera CAMERA_ID] [--audio-source PIPEWIRE_SERIAL] [--rtp-port PORT | --ts-port PORT] [--rotate 0|90|180|270] [--mirror horizontal|vertical|both] [--cyclic-refresh FRAMES] [--temporal-layers COUNT] [--layer-control-fd FD]";

// Linux videodev2.h and v4l2-controls.h, shared by the supported Linux architectures.
const VIDIOC_G_CTRL: libc::c_ulong = 0xc008_561b;
const V4L2_CID_BASE: u32 = 0x0098_0900;
const V4L2_CID_HFLIP: u32 = V4L2_CID_BASE + 20;
const V4L2_CID_VFLIP: u32 = V4L2_CID_BASE + 21;
const V4L2_CID_ROTATE: u32 = V4L2_CID_BASE + 34;
const V4L2_CID_CODEC_BASE: u32 = 0x0099_0900;
const V4L2_CID_INTRA_REFRESH_PERIOD: u32 = V4L2_CID_CODEC_BASE + 236;
const V4L2_CID_INTRA_REFRESH_PERIOD_TYPE: u32 = V4L2_CID_CODEC_BASE + 237;
const V4L2_INTRA_REFRESH_CYCLIC: i32 = 1;

#[repr(C)]
struct V4l2Control {
    id: u32,
    value: i32,
}

#[derive(Clone, Copy, Default)]
struct Orientation {
    rotation: Option<i32>,
    mirror: Option<(bool, bool)>,
}

#[derive(Default)]
struct Options<'a> {
    codec: Option<VideoCodec>,
    cyclic_refresh: Option<i32>,
    temporal_layers: Option<layers::Layers>,
    layer_control_fd: Option<RawFd>,
    orientation: Orientation,
    camera: Option<&'a str>,
    audio_source: Option<u64>,
    stream: Option<LocalStream>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum VideoCodec {
    #[default]
    H264,
    Hevc,
}

impl VideoCodec {
    fn encoder(self) -> &'static str {
        match self {
            Self::H264 => "v4l2h264enc",
            Self::Hevc => "v4l2h265enc",
        }
    }

    fn parser(self) -> &'static str {
        match self {
            Self::H264 => "h264parse",
            Self::Hevc => "h265parse",
        }
    }

    fn media_type(self) -> &'static str {
        match self {
            Self::H264 => "video/x-h264",
            Self::Hevc => "video/x-h265",
        }
    }

    fn payloader(self) -> &'static str {
        match self {
            Self::H264 => "rtph264pay",
            Self::Hevc => "rtph265pay",
        }
    }

    fn encode_description(self) -> String {
        let profile = match self {
            Self::H264 => "baseline,level=(string)4",
            Self::Hevc => "main",
        };
        format!("{} name=encoder output-io-mode=mmap capture-io-mode=mmap \
            ! {},profile={profile} ! {} name=video_parser", self.encoder(), self.media_type(), self.parser())
    }

    fn check_plugins(self) -> Result<(), String> {
        for factory in [self.encoder(), self.parser()] {
            if gst::ElementFactory::find(factory).is_none() {
                return Err(format!("The selected Iris codec requires the Fedora GStreamer {factory} element"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LocalStream {
    Rtp(u16),
    TransportStream(u16),
}

impl LocalStream {
    fn setup(self, sink: &gst::Element) {
        let (Self::Rtp(port) | Self::TransportStream(port)) = self;
        sink.set_property("port", i32::from(port));
    }

    fn check_plugins(self, codec: VideoCodec) -> Result<(), String> {
        if gst::ElementFactory::find("udpsink").is_none() {
            return Err("Install Fedora's gstreamer1-plugins-good package for Iris UDP output".into());
        }
        let (factory, reason) = match self {
            Self::Rtp(_) => (codec.payloader(), "Install Fedora's gstreamer1-plugins-good package for Iris RTP output"),
            Self::TransportStream(_) => ("mpegtsmux", "Install Fedora's GStreamer MPEG-TS muxer for Iris transport stream output"),
        };
        gst::ElementFactory::find(factory).map(|_| ()).ok_or_else(|| reason.into())
    }
}

impl<'a> Options<'a> {
    fn parse(args: &'a [OsString]) -> Result<Self, &'static str> {
        let mut options = Self::default();
        let pairs = args.chunks_exact(2);
        if !pairs.remainder().is_empty() {
            return Err(USAGE);
        }
        for pair in pairs {
            match (pair[0].to_str(), pair[1].to_str()) {
                (Some("--codec"), value) if options.codec.is_none() => {
                    options.codec = Some(match value {
                        Some("h264") => VideoCodec::H264,
                        Some("hevc") => VideoCodec::Hevc,
                        _ => return Err("Choose h264 or hevc for the Iris video codec"),
                    });
                }
                (Some("--cyclic-refresh"), Some(period)) if options.cyclic_refresh.is_none() => {
                    options.cyclic_refresh = Some(period.parse::<i32>().ok()
                        .filter(|&value| value > 0 && period.bytes().all(|byte| byte.is_ascii_digit()))
                        .ok_or("Choose a positive cyclic refresh period in frames")?);
                }
                (Some("--temporal-layers"), Some(count)) if options.temporal_layers.is_none() => {
                    options.temporal_layers = Some(layers::Layers::parse(count)?);
                }
                (Some("--layer-control-fd"), Some(fd)) if options.layer_control_fd.is_none() => {
                    options.layer_control_fd = Some(fd.parse::<RawFd>().ok()
                        .filter(|&value| value >= 3 && fd.bytes().all(|byte| byte.is_ascii_digit()))
                        .ok_or("Choose an inherited pipe descriptor numbered 3 or higher")?);
                }
                (Some("--camera"), Some(id))
                    if options.camera.is_none() && !id.trim().is_empty()
                        && !id.chars().any(char::is_control) =>
                {
                    options.camera = Some(id);
                }
                (Some("--audio-source"), Some(serial)) if options.audio_source.is_none() => {
                    let value = serial.parse::<u64>().ok()
                        .filter(|&value| value > 0 && serial.bytes().all(|byte| byte.is_ascii_digit()))
                        .ok_or("Choose the positive object.serial of a PipeWire audio source")?;
                    options.audio_source = Some(value);
                }
                (Some(format @ ("--rtp-port" | "--ts-port")), Some(port)) if options.stream.is_none() => {
                    let value = port.parse::<u16>().ok()
                        .filter(|&value| value > 0 && port.bytes().all(|byte| byte.is_ascii_digit()))
                        .ok_or("Choose a loopback UDP port from 1 to 65535")?;
                    options.stream = Some(match format {
                        "--rtp-port" => LocalStream::Rtp(value),
                        _ => LocalStream::TransportStream(value),
                    });
                }
                (Some("--rotate"), value) if options.orientation.rotation.is_none() => {
                    options.orientation.rotation = Some(match value {
                        Some("0") => 0,
                        Some("90") => 90,
                        Some("180") => 180,
                        Some("270") => 270,
                        _ => return Err("Iris rotation must be 0, 90, 180 or 270 degrees"),
                    });
                }
                (Some("--mirror"), value) if options.orientation.mirror.is_none() => {
                    options.orientation.mirror = Some(match value {
                        Some("horizontal") => (true, false),
                        Some("vertical") => (false, true),
                        Some("both") => (true, true),
                        _ => return Err("Iris mirror must be horizontal, vertical or both"),
                    });
                }
                _ => return Err(USAGE),
            }
        }
        if options.temporal_layers.is_some() && options.codec != Some(VideoCodec::Hevc) {
            return Err("Temporal layers require --codec hevc");
        }
        if options.layer_control_fd.is_some() && options.temporal_layers.is_none() {
            return Err("Live layer control requires --temporal-layers COUNT");
        }
        Ok(options)
    }
}

impl Orientation {
    fn controls(self) -> Option<gst::Structure> {
        if self.rotation.is_none() && self.mirror.is_none() {
            return None;
        }
        let mut controls = gst::Structure::new_empty("controls");
        if let Some(rotation) = self.rotation {
            controls.set("rotate", rotation);
        }
        if let Some((horizontal, vertical)) = self.mirror {
            controls.set("horizontal_flip", horizontal);
            controls.set("vertical_flip", vertical);
        }
        Some(controls)
    }

    fn verify(self, fd: RawFd) -> Result<(), String> {
        let (horizontal, vertical) = self.mirror.unzip();
        for (id, expected, name) in [
            (V4L2_CID_ROTATE, self.rotation, "rotation"),
            (V4L2_CID_HFLIP, horizontal.map(i32::from), "horizontal mirroring"),
            (V4L2_CID_VFLIP, vertical.map(i32::from), "vertical mirroring"),
        ] {
            if let Some(expected) = expected {
                verify_control(fd, id, expected, name)?;
            }
        }
        Ok(())
    }
}

fn verify_control(fd: RawFd, id: u32, expected: i32, name: &str) -> Result<(), String> {
    let mut control = V4l2Control { id, value: 0 };
    // GStreamer owns this open descriptor while the pipeline is in READY.
    let result = unsafe { libc::ioctl(fd, VIDIOC_G_CTRL, &mut control) };
    if result != 0 || control.value != expected {
        return Err(format!("The Iris encoder did not accept {name}"));
    }
    Ok(())
}

fn configure_encoder(encoder: &gst::Element, pipeline: &gst::Pipeline, options: &Options<'_>) -> Result<(), String> {
    let mut controls = options.orientation.controls();
    if let Some(layers) = options.temporal_layers {
        layers.apply_initial(controls.get_or_insert_with(|| gst::Structure::new_empty("controls")));
    }
    if let Some(period) = options.cyclic_refresh {
        let controls = controls.get_or_insert_with(|| gst::Structure::new_empty("controls"));
        controls.set("intra_refresh_period_type", V4L2_INTRA_REFRESH_CYCLIC);
        controls.set("intra_refresh_period", period);
    }
    let Some(controls) = controls else { return Ok(()); };
    if encoder.find_property("extra-controls").is_none() || encoder.find_property("device-fd").is_none() {
        return Err("The Iris encoder does not expose the requested controls".into());
    }
    encoder.set_property("extra-controls", controls);
    pipeline.set_state(gst::State::Ready).map_err(|_| "Cannot open the Iris encoder")?;
    let fd = encoder.property::<i32>("device-fd");
    options.orientation.verify(fd)?;
    if let Some(period) = options.cyclic_refresh {
        verify_control(fd, V4L2_CID_INTRA_REFRESH_PERIOD_TYPE, V4L2_INTRA_REFRESH_CYCLIC, "cyclic refresh type")?;
        verify_control(fd, V4L2_CID_INTRA_REFRESH_PERIOD, period, "cyclic refresh period")?;
    }
    if let Some(layers) = options.temporal_layers {
        layers.verify_initial(fd)?;
    }
    Ok(())
}

fn encoder_name(path: &Path) -> Option<&OsStr> {
    if path.parent()? != Path::new("/dev") { return None; }
    let name = path.file_name()?;
    let index = name.to_str()?.strip_prefix("video")?;
    (!index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())).then_some(name)
}

fn check_encoder(encoder: &gst::Element) -> Result<(), String> {
    let property = encoder.find_property("device").ok_or("Cannot identify the video encoder device")?;
    let value = encoder.property_value(property.name());
    let path = value.get::<Option<String>>().ok().flatten().ok_or("Cannot identify the video encoder device")?;
    let name = encoder_name(Path::new(&path)).ok_or("Cannot identify the video encoder device")?;
    let driver = Path::new("/sys/class/video4linux").join(name).join("name");
    let name = state::read_bounded(&driver, 64).map_err(|_| "Cannot identify the fitted video encoder")?;
    if name.strip_suffix(b"\n").unwrap_or(&name) != b"qcom-iris-encoder" {
        return Err("The GStreamer encoder is not the fitted Qualcomm Iris encoder".into());
    }
    Ok(())
}

struct Pipeline(gst::Pipeline);
impl Drop for Pipeline { fn drop(&mut self) { let _ = self.0.set_state(gst::State::Null); } }

enum Input<'a> {
    Screen(&'a ScreenSession),
    Camera(&'a str),
}

fn audio_properties() -> gst::Structure {
    let mut properties = gst::Structure::new_empty("properties");
    for key in ["node.dont-fallback", "node.dont-reconnect", "node.dont-move"] {
        properties.set(key, true);
    }
    properties
}

fn output_description(codec: VideoCodec, stream: Option<LocalStream>) -> String {
    let media = codec.media_type();
    let tee = format!("{media},alignment=au ! tee name=encoded encoded. ! queue !");
    match stream {
        None => FILE_OUTPUT.to_owned(),
        Some(LocalStream::Rtp(_)) => {
            let rtp = codec.payloader();
            format!("{tee} {FILE_OUTPUT} encoded. ! {STREAM_QUEUE} ! {rtp} {RTP_OPTIONS} ! {UDP}")
        }
        Some(LocalStream::TransportStream(_)) => {
            let parser = codec.parser();
            let ts_video = format!("{parser} config-interval=-1 ! {media},stream-format=byte-stream,alignment=au ! broadcast.");
            format!("{tee} {FILE_OUTPUT} encoded. ! {STREAM_QUEUE} ! {ts_video} {TS_OUTPUT} ! {TS_QUEUE} ! {UDP}")
        }
    }
}

fn audio_description(stream: Option<LocalStream>) -> String {
    if matches!(stream, Some(LocalStream::TransportStream(_))) {
        format!("{AUDIO} ! tee name=encoded_audio encoded_audio. ! queue ! mux.audio_0 \
            encoded_audio. ! {STREAM_QUEUE} ! broadcast.")
    } else {
        format!("{AUDIO} ! mux.audio_0")
    }
}

async fn capture(signals: &AsyncFd<BorrowedFd<'_>>, stopped: &Signals, input: Input<'_>, file: RawFd,
    layer_input: Option<File>, options: &Options<'_>) -> Result<(), String> {
    let (factory, caps) = match input {
        Input::Screen(_) => ("pipewiresrc name=capture", SCREEN_CAPS),
        Input::Camera(_) => ("libcamerasrc name=capture ! video/x-raw,width=1280,height=720", CAMERA_CAPS),
    };
    let audio = options.audio_source.map_or_else(String::new, |_| audio_description(options.stream));
    let codec = options.codec.unwrap_or_default();
    let encode = codec.encode_description();
    let output = output_description(codec, options.stream);
    let description = format!("{factory} ! {CONVERT} ! {caps} ! {encode} ! {output} {audio}");
    let element = gst::parse::launch(&description).map_err(|error| format!("GStreamer recording initialization failed: {error}"))?;
    let pipeline = Pipeline(element.downcast::<gst::Pipeline>().map_err(|_| "The recording did not create a GStreamer pipeline")?);
    let get = |name| pipeline.0.by_name(name).ok_or("The required GStreamer element is unavailable");
    let source = get("capture")?;
    let encoder = get("encoder")?;
    let sink = get("record")?;
    check_encoder(&encoder)?;
    match input {
        Input::Screen(screen) => screen.bind(&source),
        Input::Camera(id) => source.set_property("camera-name", id),
    }
    sink.set_property("fd", file);
    if let Some(stream) = options.stream {
        stream.setup(&get("local_stream")?);
    }
    let mut payload = None;
    if let Some(serial) = options.audio_source {
        let audio = get("audio")?;
        audio.set_property("target-object", serial.to_string());
        audio.set_property("stream-properties", audio_properties());
        let streams = Arc::new([AtomicBool::new(false), AtomicBool::new(false)]);
        for (index, name) in ["video_parser", "audio_encoder"].into_iter().enumerate() {
            let pad = get(name)?.static_pad("src").ok_or("Cannot verify the recorded stream")?;
            let streams = Arc::clone(&streams);
            pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if info.buffer().is_some_and(|buffer| buffer.size() > 0 && buffer.pts().is_some()) {
                    streams[index].store(true, Ordering::Relaxed);
                    gst::PadProbeReturn::Remove
                } else {
                    gst::PadProbeReturn::Ok
                }
            }).ok_or("Cannot verify the recorded stream")?;
        }
        payload = Some(streams);
    }
    let has_payload = || payload.as_ref().is_none_or(|streams| streams.iter().all(|seen| seen.load(Ordering::Relaxed)));
    configure_encoder(&encoder, &pipeline.0, options)?;
    let bus = pipeline.0.bus().ok_or("The capture pipeline has no status bus")?;
    let mut layer_input = layer_input
        .map(tokio::net::unix::pipe::Receiver::from_file)
        .transpose()
        .map_err(|_| "Cannot observe the HEVC temporal layer input")?;
    let mut layer_commands = options.temporal_layers.map(layers::Commands::new);
    let mut layer_bytes = [0; 64];
    let mut live_encoder_fd = None;
    if layer_input.is_some() {
        let ready_bus = bus.clone();
        get("video_parser")?.static_pad("src").ok_or("Cannot observe the first HEVC frame")?
            .add_probe(gst::PadProbeType::BUFFER, move |_, info| {
                if info.buffer().is_some_and(|buffer| buffer.size() > 0 && buffer.pts().is_some()) {
                    let _ = ready_bus.post(gst::message::Application::new(gst::Structure::new_empty(layers::READY)));
                    gst::PadProbeReturn::Remove
                } else {
                    gst::PadProbeReturn::Ok
                }
            }).ok_or("Cannot observe the first HEVC frame")?;
    }
    let poll = bus.pollfd();
    if poll < 0 { return Err("Cannot observe GStreamer recording".into()); }
    // The live GStreamer bus owns this stable descriptor until the watcher drops.
    let watcher = unsafe { AsyncFd::register_with_interest(BorrowedFd::borrow_raw(poll), Interest::READABLE) }
        .map_err(|_| "Cannot observe GStreamer recording")?;
    pipeline.0.set_state(gst::State::Playing).map_err(|_| "The recording failed to start")?;
    let mut drain = None;
    let mut waiting_for_payload = payload.is_some();
    let startup = Instant::now() + Duration::from_secs(12);
    loop {
        tokio::select! {
            readiness = watcher.readable() => {
                let mut readiness = readiness.map_err(|_| "Cannot observe GStreamer recording")?;
                while let Some(message) = bus.pop() {
                    match message.view() {
                        gst::MessageView::Eos(_) if has_payload() => return Ok(()),
                        gst::MessageView::Eos(_) => return Err("The recording did not contain both audio and video".into()),
                        gst::MessageView::Error(error) => return Err(format!("GStreamer capture failed: {}", error.error())),
                        gst::MessageView::Latency(_) if payload.is_some() => {
                            let _ = pipeline.0.recalculate_latency();
                        }
                        gst::MessageView::Application(event) if event.has_name(layers::READY) => {
                            live_encoder_fd = Some(encoder.property::<i32>("device-fd"));
                            if let Some(layers) = options.temporal_layers { layers.announce_ready(); }
                        }
                        _ => (),
                    }
                }
                readiness.clear_ready();
            }
            ready = signals.readable(), if drain.is_none() => {
                let mut ready = ready.map_err(|_| "Cannot observe recording interruption")?;
                if stopped.requested() {
                    if !pipeline.0.send_event(gst::event::Eos::new()) { return Err("The recording could not finish cleanly".into()); }
                    drain = Some(Instant::now() + Duration::from_secs(8));
                }
                ready.clear_ready();
            }
            received = layers::read_commands(layer_input.as_ref(), &mut layer_bytes),
                if layer_input.is_some() && live_encoder_fd.is_some() && drain.is_none() => {
                match received {
                    Ok(0) => layer_input = None,
                    Ok(size) => {
                        if let (Some(commands), Some(fd)) = (&mut layer_commands, live_encoder_fd) {
                            commands.apply(fd, &layer_bytes[..size]);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => (),
                    Err(error) => {
                        layers::log(format_args!("HEVC layer input closed after a read error ({error})"));
                        layer_input = None;
                    }
                }
            }
            _ = tokio::time::sleep_until(drain.unwrap_or_else(Instant::now)), if drain.is_some() => {
                return Err("The recorded stream did not finish cleanly".into());
            }
            _ = tokio::time::sleep_until(startup), if waiting_for_payload && drain.is_none() => {
                waiting_for_payload = false;
                if !has_payload() { return Err("The selected recording sources did not both start".into()); }
            }
        }
    }
}

async fn session(recording: &Recording, stopped: &Signals, options: Options<'_>, layer_input: Option<File>) -> Result<(), String> {
    // The signal guard retains its descriptor for the entire session.
    let signal = unsafe { AsyncFd::register_with_interest(stopped.fd.as_fd(), Interest::READABLE) }
        .map_err(|_| "Cannot observe recording interruption")?;
    if let Some(id) = options.camera {
        if gst::ElementFactory::find("libcamerasrc").is_none() {
            return Err("Install Fedora's libcamera-gstreamer package for camera recording".into());
        }
        return capture(&signal, stopped, Input::Camera(id), recording.file.as_raw_fd(), layer_input, &options).await;
    }
    let screen = ScreenSession::open(&signal, stopped).await?;
    let outcome = capture(&signal, stopped, Input::Screen(&screen), recording.file.as_raw_fd(), layer_input, &options).await;
    screen.close().await;
    outcome
}

pub fn command(args: &[OsString]) -> Result<u8, (String, u8)> {
    if matches!(args, [option] if option == "--help" || option == "-h") {
        println!("{USAGE}");
        println!("Use cam -l to list camera IDs. Screen and window capture opens the desktop portal.");
        println!("Use wpctl status and wpctl inspect SOURCE_ID to find the selected audio source's object.serial.");
        println!("The default is H.264. Use --codec hevc for 8-bit HEVC Main SDR recording.");
        println!("Use --cyclic-refresh FRAMES to refresh the picture gradually over the requested number of frames.");
        println!("Use --temporal-layers COUNT to start hierarchical-P HEVC with 2 to 6 temporal layers.");
        println!("With --layer-control-fd FD, pass an inherited pipe and write one layer count per line. Live requests range from 1 to the initial count.");
        println!("Use --rtp-port to receive the selected video codec on 127.0.0.1 with RTP payload type 96 and a 90000 Hz clock.");
        println!("Use --ts-port to receive the selected video codec and any selected Opus audio in one MPEG transport stream on udp://127.0.0.1:PORT.");
        return Ok(0);
    }
    let Some((destination, options)) = args.split_first() else { return Err((USAGE.into(), 64)); };
    let options = Options::parse(options).map_err(|error| (error.into(), 64))?;
    if unsafe { libc::getuid() } == 0 { return Err(("Run Iris recording as the active desktop user".into(), 64)); }
    let layer_input = options.layer_control_fd.map(layers::open_commands).transpose().map_err(|error| (error, 64))?;
    let record = || -> Result<(), String> {
        let signals = Signals::new()?;
        gst::init().map_err(|error| format!("GStreamer is unavailable: {error}"))?;
        if options.audio_source.is_some() && ["pipewiresrc", "opusenc"].into_iter().any(|factory| gst::ElementFactory::find(factory).is_none()) {
            return Err("Install Fedora's pipewire-gstreamer and gstreamer1-plugins-base packages for Iris audio recording".into());
        }
        let codec = options.codec.unwrap_or_default();
        codec.check_plugins()?;
        if let Some(stream) = options.stream {
            stream.check_plugins(codec)?;
        }
        let recording = Recording::open(Path::new(destination), ".uke-iris.XXXXXX")?;
        let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build()
            .map_err(|error| format!("Cannot launch the recording session: {error}"))?;
        runtime.block_on(session(&recording, &signals, options, layer_input))?;
        recording.publish(1024)
    };
    record().map(|()| 0).map_err(|error| (error, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporal_layers_and_live_commands_require_explicit_hevc() {
        let parse = |args: &[&str]| {
            let args: Vec<_> = args.iter().copied().map(OsString::from).collect();
            Options::parse(&args).is_ok()
        };
        assert!(parse(&["--layer-control-fd", "3", "--temporal-layers", "3", "--codec", "hevc"]));
        assert!(parse(&["--codec", "hevc", "--temporal-layers", "6"]));
        assert!(!parse(&["--temporal-layers", "3"]));
        assert!(!parse(&["--codec", "hevc", "--layer-control-fd", "3"]));
        assert!(!parse(&["--codec", "hevc", "--temporal-layers", "3", "--layer-control-fd", "0"]));
    }

    #[test]
    fn accepts_only_numbered_kernel_video_devices() {
        assert_eq!(encoder_name(Path::new("/dev/video32")), Some(OsStr::new("video32")));
        for path in ["/dev/video", "/dev/video-1", "/tmp/video32", "/dev/v4l/video32", "/dev/video32/run"] {
            assert_eq!(encoder_name(Path::new(path)), None);
        }
        assert!(VideoCodec::H264.encode_description().contains("v4l2h264enc name=encoder"));
        assert!(SCREEN_CAPS.contains("width=1920,height=1080,framerate=30/1,colorimetry=bt709"));
        assert!(CAMERA_CAPS.contains("width=1280,height=720,framerate=30/1"));
        assert!(VideoCodec::H264.encode_description().contains("profile=baseline,level=(string)4"));
    }

    #[test]
    fn sends_requested_orientation_to_v4l2() {
        gst::init().unwrap();
        assert!(Options::parse(&[]).unwrap().orientation.controls().is_none());
        let options = ["--mirror", "horizontal", "--rotate", "270"].map(OsString::from);
        let controls = Options::parse(&options).unwrap().orientation.controls().unwrap();
        assert_eq!(controls.get::<i32>("rotate").unwrap(), 270);
        assert!(controls.get::<bool>("horizontal_flip").unwrap());
        assert!(!controls.get::<bool>("vertical_flip").unwrap());

        for args in [
            &["--rotate", "45"][..],
            &["--mirror", "off"],
            &["--rotate", "90", "--rotate", "270"],
            &["--mirror", "both", "--mirror", "vertical"],
            &["--mirror"],
            &["--unknown", "90"],
        ] {
            let options: Vec<_> = args.iter().copied().map(OsString::from).collect();
            assert!(Options::parse(&options).is_err());
        }
    }

    #[test]
    fn accepts_only_an_explicit_camera_id() {
        assert!(Options::parse(&[]).unwrap().camera.is_none());
        let arguments = ["--rotate", "90", "--camera", "Camera 1"].map(OsString::from);
        let options = Options::parse(&arguments).unwrap();
        assert_eq!(options.camera, Some("Camera 1"));
        assert_eq!(options.orientation.rotation, Some(90));

        for args in [
            &["--camera", ""][..],
            &["--camera", " \t"],
            &["--camera", "Front\nCamera"],
            &["--camera", "Front", "--camera", "Back"],
        ] {
            let arguments: Vec<_> = args.iter().copied().map(OsString::from).collect();
            assert!(Options::parse(&arguments).is_err());
        }
    }

    #[test]
    fn explicit_audio_uses_a_pinned_source_and_its_timestamps() {
        gst::init().unwrap();
        assert!(Options::parse(&[]).unwrap().audio_source.is_none());
        let args = ["--camera", "Camera 1", "--audio-source", "123"].map(OsString::from);
        assert_eq!(Options::parse(&args).unwrap().audio_source, Some(123));
        for invalid in ["", "0", "+42", " 42", "default", "18446744073709551616"] {
            let args = ["--audio-source", invalid].map(OsString::from);
            assert!(Options::parse(&args).is_err());
        }
        let duplicate = ["--audio-source", "123", "--audio-source", "456"].map(OsString::from);
        assert!(Options::parse(&duplicate).is_err());
        for key in ["node.dont-fallback", "node.dont-reconnect", "node.dont-move"] {
            assert!(audio_properties().get::<bool>(key).unwrap());
        }
        assert!(AUDIO.contains("do-timestamp=false provide-clock=false"));
        assert!(audio_description(None).ends_with("mux.audio_0"));
        assert!(FILE_OUTPUT.contains("mux.video_0"));
    }

    #[test]
    fn optionally_branches_encoded_video_to_loopback() {
        let defaults = Options::parse(&[]).unwrap();
        assert!(defaults.stream.is_none());
        assert_eq!(output_description(defaults.codec.unwrap_or_default(), defaults.stream), FILE_OUTPUT);
        let args = ["--rtp-port", "65535", "--audio-source", "123"].map(OsString::from);
        let options = Options::parse(&args).unwrap();
        assert_eq!(options.stream, Some(LocalStream::Rtp(65535)));
        assert_eq!(options.audio_source, Some(123));
        let output = output_description(options.codec.unwrap_or_default(), options.stream);
        assert!(output.contains("video/x-h264,alignment=au ! tee"));
        assert!(output.contains(FILE_OUTPUT));
        assert!(output.contains("leaky=downstream max-size-buffers=6"));
        assert!(output.contains("rtph264pay config-interval=-1 aggregate-mode=none pt=96 mtu=1200"));
        assert!(output.contains("host=127.0.0.1 bind-address=127.0.0.1"));
        for invalid in ["0", "-1", "+42", "65536", "127.0.0.1:5004"] {
            let args = ["--rtp-port", invalid].map(OsString::from);
            assert!(Options::parse(&args).is_err());
        }
        let args = ["--rtp-port", "5004", "--rtp-port", "5005"].map(OsString::from);
        assert!(Options::parse(&args).is_err());
    }

    #[test]
    fn transports_the_same_encoded_video_and_optional_audio_over_loopback() {
        let args = ["--ts-port", "5004", "--audio-source", "123"].map(OsString::from);
        let options = Options::parse(&args).unwrap();
        assert_eq!(options.stream, Some(LocalStream::TransportStream(5004)));
        assert_eq!(options.audio_source, Some(123));
        let video = output_description(options.codec.unwrap_or_default(), options.stream);
        let audio = audio_description(options.stream);
        assert!(video.contains(FILE_OUTPUT));
        assert!(video.contains("h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! broadcast."));
        assert!(video.contains("mpegtsmux name=broadcast alignment=7"));
        assert!(video.contains(UDP));
        assert!(audio.contains("encoded_audio. ! queue ! mux.audio_0"));
        assert!(audio.ends_with("! broadcast."));
        for invalid in [
            &["--ts-port", "0"][..], &["--ts-port", "192.0.2.1:5004"],
            &["--ts-port", "5004", "--ts-port", "5005"],
            &["--rtp-port", "5004", "--ts-port", "5005"],
            &["--ts-port", "5005", "--rtp-port", "5004"],
        ] {
            let args: Vec<_> = invalid.iter().copied().map(OsString::from).collect();
            assert!(Options::parse(&args).is_err());
        }
    }

    #[test]
    fn accepts_an_explicit_cyclic_refresh_period() {
        assert_eq!(Options::parse(&[]).unwrap().cyclic_refresh, None);
        let args = ["--cyclic-refresh", "30", "--codec", "hevc", "--ts-port", "5004"].map(OsString::from);
        let options = Options::parse(&args).unwrap();
        assert_eq!(options.cyclic_refresh, Some(30));
        assert_eq!(options.codec, Some(VideoCodec::Hevc));
        assert_eq!(options.stream, Some(LocalStream::TransportStream(5004)));
        for value in ["0", "-12", " 12", "+12", "2147483648", "none"] {
            assert!(Options::parse(&["--cyclic-refresh", value].map(OsString::from)).is_err());
        }
        let duplicate = ["--cyclic-refresh", "30", "--cyclic-refresh", "60"].map(OsString::from);
        assert!(Options::parse(&duplicate).is_err());
    }

    #[test]
    fn selects_hevc_for_the_archive_and_both_streams() {
        let args = ["--codec", "hevc", "--ts-port", "5004", "--audio-source", "123"].map(OsString::from);
        let options = Options::parse(&args).unwrap();
        assert_eq!(options.codec, Some(VideoCodec::Hevc));
        assert_eq!(options.audio_source, Some(123));
        let encode = VideoCodec::Hevc.encode_description();
        assert!(encode.contains("v4l2h265enc name=encoder"));
        assert!(encode.contains("video/x-h265,profile=main ! h265parse name=video_parser"));
        let ts = output_description(VideoCodec::Hevc, options.stream);
        assert!(ts.contains("video/x-h265,alignment=au ! tee"));
        assert!(ts.contains("h265parse config-interval=-1 ! video/x-h265,stream-format=byte-stream,alignment=au ! broadcast."));
        assert!(ts.contains(FILE_OUTPUT));
        let rtp = output_description(VideoCodec::Hevc, Some(LocalStream::Rtp(5004)));
        assert!(rtp.contains("rtph265pay config-interval=-1"));
        assert!(rtp.contains(UDP));
        assert_eq!(Options::parse(&["--codec", "h264"].map(OsString::from)).unwrap().codec, Some(VideoCodec::H264));
        for args in [&["--codec", "vp9"][..], &["--codec"], &["--codec", "hevc", "--codec", "h264"]] {
            let args: Vec<_> = args.iter().copied().map(OsString::from).collect();
            assert!(Options::parse(&args).is_err());
        }
    }
}
