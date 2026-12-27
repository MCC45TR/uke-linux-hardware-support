// SPDX-License-Identifier: MIT
use super::{check_encoder, gst, Pipeline, Recording, Signals, VideoCodec, FILE_OUTPUT};
use gst::prelude::*;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::os::{fd::AsRawFd, unix::fs::OpenOptionsExt};
use std::path::Path;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

const HELP: &str = "Usage: ukectl video iris-240 INPUT.nv12 NEW.mkv [h264|hevc]\nInput must contain complete, tightly packed 1920x1080 NV12 frames at 240 fps.";
const BYTES: u64 = 1920 * 1080 * 3 / 2;
const INPUT: &str = "fdsrc name=source blocksize=3110400 ! rawvideoparse format=nv12 width=1920 height=1080 framerate=240/1 ! queue max-size-buffers=3 max-size-bytes=0 max-size-time=0";

fn frames(bytes: u64) -> Result<u64, String> {
    if bytes == 0 || bytes % BYTES != 0 {
        return Err("Input must contain whole NV12 frames".into());
    }
    Ok(bytes / BYTES)
}

fn description(codec: VideoCodec) -> String {
    let profile = match codec {
        VideoCodec::H264 => "baseline,level=(string)5.2",
        VideoCodec::Hevc => "main,level=(string)5.1",
    };
    format!("{INPUT} ! {} name=encoder output-io-mode=mmap capture-io-mode=mmap \
        extra-controls=\"controls,video_bitrate=(int)18000000,video_peak_bitrate=(int)28000000,video_b_frames=(int)0\" \
        ! {},profile={profile} ! {} name=parser ! {},alignment=au ! {FILE_OUTPUT}",
        codec.encoder(), codec.media_type(), codec.parser(), codec.media_type())
}

fn encode(input: &Path, destination: &Path, codec: VideoCodec) -> Result<(), String> {
    if unsafe { libc::geteuid() } == 0 {
        return Err("Use your regular desktop account".into());
    }
    crate::boot::require_board()?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(input)
        .map_err(|_| "Cannot open local NV12 input")?;
    let metadata = file.metadata().map_err(|_| "Cannot inspect input")?;
    if !metadata.is_file() {
        return Err("Select a regular NV12 file".into());
    }
    let expected = frames(metadata.len())?;
    let signals = Signals::with_hangup(true)?;
    gst::init().map_err(|e| e.to_string())?;
    codec.check_plugins()?;
    let out = Recording::open(destination, ".uke-iris240.XXXXXX")?;
    let pipeline = Pipeline(
        gst::parse::launch(&description(codec))
            .map_err(|e| e.to_string())?
            .downcast::<gst::Pipeline>()
            .map_err(|_| "No Iris pipeline")?,
    );
    let get = |name| pipeline.0.by_name(name).ok_or("Missing GStreamer element");
    check_encoder(&get("encoder")?)?;
    get("source")?.set_property("fd", file.as_raw_fd());
    get("record")?.set_property("fd", out.file.as_raw_fd());
    let pad = get("parser")?
        .static_pad("src")
        .ok_or("No video parser output")?;
    let count = Arc::new(AtomicU64::new(0));
    let total = count.clone();
    pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
        if info
            .buffer()
            .is_some_and(|b| b.size() > 0 && b.pts().is_some())
        {
            total.fetch_add(1, Ordering::Relaxed);
        }
        gst::PadProbeReturn::Ok
    })
    .ok_or("Cannot verify encoded frames")?;
    let bus = pipeline.0.bus().ok_or("No encoder status bus")?;
    let start = Instant::now();
    pipeline
        .0
        .set_state(gst::State::Playing)
        .map_err(|_| "Cannot start the Iris encoder")?;
    let mut progress = (0, start);
    loop {
        if signals.requested() {
            return Err("Encoding interrupted".into());
        }
        let current = count.load(Ordering::Relaxed);
        if progress.0 != current {
            progress = (current, Instant::now());
        }
        if progress.1.elapsed() > Duration::from_secs(15) {
            return Err("Iris stopped producing frames".into());
        }
        if let Some(msg) = bus.timed_pop(gst::ClockTime::from_mseconds(250)) {
            match msg.view() {
                gst::MessageView::Eos(_) => break,
                gst::MessageView::Error(e) => {
                    return Err(format!("Iris encoding failed: {}", e.error()))
                }
                _ => (),
            }
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let caps = pad.current_caps().ok_or("No output format")?;
    let info = caps.structure(0).ok_or("Missing output format")?;
    let actual = count.load(Ordering::Relaxed);
    if actual != expected
        || info.get::<i32>("width").ok() != Some(1920)
        || info.get::<i32>("height").ok() != Some(1080)
        || info.get::<gst::Fraction>("framerate").ok() != Some(gst::Fraction::new(240, 1))
    {
        return Err(format!(
            "Iris output failed 1080p240 verification ({actual}/{expected} frames)"
        ));
    }
    drop(pipeline);
    out.publish(1024)?;
    println!(
        "1920x1080 at 240 fps, {actual} frames, {:.2} frames/s processed",
        actual as f64 / elapsed
    );
    Ok(())
}

pub fn command(args: &[OsString]) -> Result<u8, String> {
    if matches!(args,[a] if a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(0);
    }
    let [src, dst, rest @ ..] = args else {
        return Err(HELP.into());
    };
    let codec = match rest {
        [] => VideoCodec::H264,
        [name] if name == "h264" => VideoCodec::H264,
        [name] if name == "hevc" => VideoCodec::Hevc,
        _ => return Err(HELP.into()),
    };
    encode(Path::new(src), Path::new(dst), codec).map(|_| 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn high_rate_input_is_never_interpolated() {
        assert_eq!(frames(746496000).unwrap(), 240);
        assert!(frames(0).is_err() && frames(BYTES + 1).is_err());
        for (codec, level) in [(VideoCodec::H264, "5.2"), (VideoCodec::Hevc, "5.1")] {
            let graph = description(codec);
            assert!(graph.contains(codec.encoder()) && graph.contains("framerate=240/1"));
            assert!(graph.contains(&format!("level=(string){level}")));
            assert!(!graph.contains("videorate") && !graph.contains("leaky"));
        }
    }
}
