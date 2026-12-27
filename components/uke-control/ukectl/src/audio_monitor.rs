// SPDX-License-Identifier: MIT

pub mod share;

use crate::media_signals::Signals;
use gstreamer as gst;
use gst::prelude::*;
use std::env;
use std::ffi::OsString;
use std::io;
use std::os::fd::AsRawFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

pub const USAGE: &str = "ukectl audio monitor SOURCE_SERIAL SINK_SERIAL [--latency-ms 5..100] [--gain-percent 0..100]";
const HELP: &str = "Use wpctl status and wpctl inspect ID to find each node's object.serial. Defaults request 20 ms graph latency at 25% of the input sample amplitude. Ctrl-C stops monitoring.";
const GRAPH: &str = "pipewiresrc name=input on-disconnect=error do-timestamp=false ! \
    audio/x-raw,layout=interleaved ! \
    queue name=monitor_queue max-size-buffers=16 max-size-bytes=262144 leaky=downstream ! \
    audioconvert ! audioresample ! volume name=monitor_gain ! pipewiresink name=output";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq)]
struct Options {
    source: u64,
    sink: u64,
    latency_ms: u32,
    gain_percent: u32,
}

fn decimal<T: std::str::FromStr>(value: &OsString) -> Option<T> {
    let value = value.to_str()?;
    if !value.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn parse(args: &[OsString]) -> Option<Options> {
    let [source, sink, rest @ ..] = args else { return None };
    let source = decimal(source)?;
    let sink = decimal(sink)?;
    if source == 0 || sink == 0 || source == sink {
        return None;
    }
    let mut latency = None;
    let mut gain = None;
    for pair in rest.chunks(2) {
        let [option, value] = pair else { return None };
        let value = decimal(value)?;
        match option.to_str()? {
            "--latency-ms" if latency.is_none() && (5..=100).contains(&value) => latency = Some(value),
            "--gain-percent" if gain.is_none() && value <= 100 => gain = Some(value),
            _ => return None,
        }
    }
    Some(Options {
        source,
        sink,
        latency_ms: latency.unwrap_or(20),
        gain_percent: gain.unwrap_or(25),
    })
}

fn stream_properties(name: &str, latency_ms: u32) -> gst::Structure {
    let mut properties = gst::Structure::builder("properties")
        .field("node.name", name)
        .field("node.latency", format!("{}/48000", latency_ms * 48))
        .build();
    for key in ["node.dont-fallback", "node.dont-reconnect", "node.dont-move"] {
        properties.set(key, "true");
    }
    properties
}

struct Pipeline(gst::Pipeline);

impl Drop for Pipeline {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}

fn connect_audio_server() -> io::Result<UnixStream> {
    let remote = env::var_os("PIPEWIRE_REMOTE")
        .filter(|remote| !remote.is_empty())
        .unwrap_or_else(|| "pipewire-0".into());
    let connection = if let Some(name) = remote.as_encoded_bytes().strip_prefix(b"@") {
        UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)
    } else if Path::new(&remote).is_absolute() {
        UnixStream::connect(&remote)
    } else {
        let runtime_dir = env::var_os("PIPEWIRE_RUNTIME_DIR")
            .or_else(|| env::var_os("XDG_RUNTIME_DIR"))
            .or_else(|| env::var_os("USERPROFILE"));
        let system_dir = Path::new("/run/pipewire");
        UnixStream::connect(runtime_dir.as_deref().map_or(system_dir, Path::new).join(&remote))
    }?;
    connection.set_nonblocking(true)?;
    Ok(connection)
}

fn configure(options: &Options, capture_server: &UnixStream, playback_server: &UnixStream) -> Result<Pipeline, String> {
    if ["pipewiresrc", "pipewiresink"].into_iter().any(|name| gst::ElementFactory::find(name).is_none()) {
        return Err("Install Fedora's pipewire-gstreamer package for audio monitoring".into());
    }
    let element = gst::parse::launch(GRAPH).map_err(|error| format!("Cannot create the audio monitoring pipeline: {error}"))?;
    let pipeline = Pipeline(element.downcast::<gst::Pipeline>().map_err(|_| "Expected an audio monitoring pipeline")?);
    let get = |name| pipeline.0.by_name(name).ok_or("An audio monitoring element is missing");
    for (element, name, serial, server) in [
        ("input", "uke_audio_monitor_capture", options.source, capture_server),
        ("output", "uke_audio_monitor_playback", options.sink, playback_server),
    ] {
        let endpoint = get(element)?;
        endpoint.set_property("fd", server.as_raw_fd());
        endpoint.set_property("target-object", serial.to_string());
        endpoint.set_property("stream-properties", stream_properties(name, options.latency_ms));
    }
    get("monitor_queue")?.set_property("max-size-time", u64::from(options.latency_ms) * 2_000_000);
    get("monitor_gain")?.set_property("volume", f64::from(options.gain_percent) / 100.0);
    Ok(pipeline)
}

fn monitor(options: &Options) -> Result<(), String> {
    let signals = Signals::new()?;
    gst::init().map_err(|error| format!("GStreamer is unavailable: {error}"))?;
    let capture_server = connect_audio_server().map_err(|error| format!("Cannot connect to the PipeWire audio server: {error}"))?;
    let playback_server = connect_audio_server().map_err(|error| format!("Cannot connect the playback stream to PipeWire: {error}"))?;
    let pipeline = configure(options, &capture_server, &playback_server)?;
    let bus = pipeline.0.bus().ok_or("Cannot observe the audio monitoring pipeline")?;
    let mut events = [
        libc::pollfd { fd: signals.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: bus.pollfd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: capture_server.as_raw_fd(), events: libc::POLLRDHUP, revents: 0 },
        libc::pollfd { fd: playback_server.as_raw_fd(), events: libc::POLLRDHUP, revents: 0 },
    ];
    if events[1].fd < 0 {
        return Err("Cannot observe the audio monitoring pipeline".into());
    }
    let mut deadline = Some(Instant::now() + STARTUP_TIMEOUT);
    eprintln!("Connecting PipeWire source {} to sink {} at {}% input amplitude. Press Ctrl-C to stop.",
        options.source, options.sink, options.gain_percent);
    pipeline.0.set_state(gst::State::Playing).map_err(|_| "Cannot start audio monitoring")?;
    loop {
        let timeout = deadline.map_or(-1, |deadline| {
            deadline.saturating_duration_since(Instant::now()).as_millis() as i32
        });
        // The guards keep both descriptors open while poll writes their revents fields.
        let ready = unsafe { libc::poll(events.as_mut_ptr(), events.len() as libc::nfds_t, timeout) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted { continue; }
            return Err(format!("Cannot observe audio monitoring: {error}"));
        }
        if ready == 0 {
            return Err("Timed out connecting the selected PipeWire audio endpoints".into());
        }
        if events[2..].iter().any(|event| event.revents & (libc::POLLRDHUP | libc::POLLHUP | libc::POLLERR) != 0) {
            return Err("The PipeWire audio server disconnected".into());
        }
        if events.iter().any(|event| event.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0) {
            return Err("An audio monitoring event descriptor was lost".into());
        }
        if events[0].revents & libc::POLLIN != 0 && signals.requested() {
            return Ok(());
        }
        while let Some(message) = bus.pop() {
            match message.view() {
                gst::MessageView::Error(error) => return Err(format!("Audio monitoring failed: {}", error.error())),
                gst::MessageView::Eos(_) => return Err("The audio monitoring stream ended".into()),
                gst::MessageView::AsyncDone(_) => deadline = None,
                gst::MessageView::Latency(_) => { let _ = pipeline.0.recalculate_latency(); }
                _ => (),
            }
        }
    }
}

pub fn command(args: &[OsString]) -> Result<u8, (String, u8)> {
    if matches!(args, [help] if help == "--help" || help == "-h") {
        println!("{USAGE}\n{HELP}");
        return Ok(0);
    }
    let options = parse(args).ok_or((USAGE.into(), 64))?;
    monitor(&options).map(|()| 0).map_err(|error| (error, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_attenuate_and_flags_remain_bounded() {
        assert_eq!(parse(&["50", "62"].map(OsString::from)), Some(Options {
            source: 50, sink: 62, latency_ms: 20, gain_percent: 25,
        }));
        let explicit = parse(&["50", "62", "--gain-percent", "0", "--latency-ms", "100"].map(OsString::from)).unwrap();
        assert_eq!((explicit.gain_percent, explicit.latency_ms), (0, 100));
    }

    #[test]
    fn rejects_default_same_endpoint_duplicate_and_invalid_options() {
        for invalid in [
            &[][..], &["0", "2"], &["2", "02"], &["+2", "3"],
            &["2", "3", "--gain-percent", "101"], &["2", "3", "--gain-percent"],
            &["2", "3", "--latency-ms", "4"], &["2", "3", "--latency-ms", "101"],
            &["2", "3", "--latency-ms", "20", "--latency-ms", "20"],
        ] {
            let args = invalid.iter().map(OsString::from).collect::<Vec<_>>();
            assert!(parse(&args).is_none(), "{invalid:?}");
        }
    }
}
