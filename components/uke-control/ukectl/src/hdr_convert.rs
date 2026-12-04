// SPDX-License-Identifier: MIT

use crate::{media_output::Recording, media_signals::{self, Signals}, process};
use serde_json::Value;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Seek};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const USAGE: &str = "ukectl video hdr-to-sdr INPUT NEW_OUTPUT.mkv|NEW_OUTPUT.webm";
const HARDWARE_USAGE: &str = "ukectl video hdr-to-sdr INPUT NEW_OUTPUT.mkv --iris-h264 BITRATE_KBPS";
const MASTERING: &str = "Mastering display metadata";
const LIGHT_LEVEL: &str = "Content light level metadata";
const COLOR_FIELDS: &str = "stream=codec_name,pix_fmt,width,height,start_time,color_range,color_space,color_transfer,color_primaries,chroma_location:stream_side_data=side_data_type,max_content,max_luminance";
const OUTPUT_HDR_TYPES: [&str; 5] = [MASTERING, LIGHT_LEVEL, "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)", "DOVI configuration record", "Dolby Vision RPU Data"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Vp9,
    IrisH264 { bitrate: u32 },
}

impl Encoding {
    fn arguments(args: &[OsString]) -> Option<(&Path, &Path, Self)> {
        match args {
            [input, output] => Some((Path::new(input), Path::new(output), Self::Vp9)),
            [input, output, flag, rate] if flag == "--iris-h264" => {
                let output = Path::new(output);
                if output.extension() != Some(OsStr::new("mkv")) { return None; }
                let bitrate = rate.to_str()?.parse::<u32>().ok()?.checked_mul(1_000)?;
                if bitrate == 0 || bitrate > i32::MAX as u32 { return None; }
                Some((Path::new(input), output, Self::IrisH264 { bitrate }))
            }
            _ => None,
        }
    }

    fn codec(self) -> &'static str {
        match self {
            Self::Vp9 => "vp9",
            Self::IrisH264 { .. } => "h264",
        }
    }
}

enum Failure {
    Cancelled,
    Operation(String),
}

impl From<String> for Failure {
    fn from(error: String) -> Self { Self::Operation(error) }
}

fn input_fd(file: &File) -> io::Result<OwnedFd> {
    // The FFmpeg stages receive a descriptor for the selected input. The original file stays CLOEXEC.
    let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 10) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn add_input(command: &mut Command, fd: &OwnedFd) {
    command.args(["-protocol_whitelist", "fd", "-format_whitelist", "matroska,mov", "-fd"])
        .arg(fd.as_raw_fd().to_string()).args(["-i", "fd:"]);
}

fn probe(tool: &Path, file: &mut File, require_packet: bool) -> Result<Value, String> {
    file.rewind().map_err(|error| format!("Cannot seek the video: {error}"))?;
    let fd = input_fd(file).map_err(|error| format!("Cannot pass the video to ffprobe: {error}"))?;
    let mut command = Command::new(tool);
    let fields = if require_packet { format!("{COLOR_FIELDS}:packet=stream_index") } else { COLOR_FIELDS.to_owned() };
    command.args(["-v", "error", "-select_streams", "V:0", "-show_entries", &fields, "-of", "json"]);
    if require_packet { command.args(["-read_intervals", "%+#1", "-show_packets"]); }
    add_input(&mut command, &fd);
    let (status, json) = process::capture_stdout(&mut command, Duration::from_secs(10), 32 * 1024)
        .map_err(|error| format!("Cannot read video metadata with Fedora's ffmpeg-free package: {error}"))?;
    if !status.success() { return Err("Cannot read a video stream from the selected local file".into()); }
    let value: Value = serde_json::from_slice(&json).map_err(|_| "Invalid video metadata from ffprobe")?;
    if require_packet && !value["packets"].as_array().is_some_and(|packets| !packets.is_empty()) {
        return Err("The encoded file contains no video packet".into());
    }
    let stream = value.get("streams").and_then(Value::as_array).and_then(|streams| streams.first())
        .ok_or("The selected file contains no video stream")?;
    Ok(stream.clone())
}

fn side_data<'a>(stream: &'a Value, name: &str) -> Option<&'a Value> {
    stream["side_data_list"].as_array()?.iter().find(|item| item["side_data_type"] == name)
}

fn positive_nits(value: f64) -> Option<f64> {
    (value.is_finite() && (1.0..=10_000.0).contains(&value)).then_some(value)
}

fn mastering_nits(metadata: &Value) -> Option<f64> {
    let (numerator, denominator) = metadata["max_luminance"].as_str()?.split_once('/')?;
    positive_nits(numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?)
}

enum Transfer {
    Pq { peak: f64 },
    Hlg,
}

fn source_transfer(stream: &Value) -> Result<Transfer, String> {
    if !matches!(stream["pix_fmt"].as_str(), Some("yuv420p10le" | "p010le"))
        || !matches!(stream["color_range"].as_str(), Some("tv" | "pc"))
        || stream["color_space"] != "bt2020nc"
        || stream["color_primaries"] != "bt2020"
        || !matches!(stream["color_transfer"].as_str(), Some("smpte2084" | "arib-std-b67"))
    {
        return Err("Choose a 10-bit 4:2:0 video tagged BT.2020 non-constant luminance and PQ or HLG".into());
    }
    if ["width", "height"].into_iter().any(|key| stream[key].as_u64().is_none_or(|size| size == 0 || size % 2 != 0)) {
        return Err("Choose a video with even width and height".into());
    }
    if OUTPUT_HDR_TYPES[2..].iter().any(|name| side_data(stream, name).is_some()) {
        return Err("Choose HDR video without Dolby Vision or HDR10+ dynamic metadata".into());
    }
    if stream["color_transfer"] == "arib-std-b67" {
        return Ok(Transfer::Hlg);
    }
    let max_cll = side_data(stream, LIGHT_LEVEL).and_then(|data| positive_nits(data["max_content"].as_f64()?));
    let mastering_max = side_data(stream, MASTERING).and_then(mastering_nits);
    // Normalized linear white is 100 nits. Use 1,000 nits when static peak metadata is absent.
    let peak = max_cll.or(mastering_max).unwrap_or(1_000.0).max(100.0) / 100.0;
    Ok(Transfer::Pq { peak })
}

fn filter(transfer: Transfer) -> String {
    let (linear, peak) = match transfer {
        Transfer::Pq { peak } => ("zscale=transfer=linear:npl=100", peak),
        // BT.2100 HLG reference display: 1,000 nits, system gamma 1.2.
        // Disable the per-channel approximation so zimg applies the luminance-based OOTF.
        Transfer::Hlg => ("zscale=transfer=linear:npl=100:agamma=0", 10.0),
    };
    format!("{linear},format=gbrpf32le,\
        tonemap=mobius:param=0.3:desat=0:peak={peak},\
        zscale=primaries=bt709:transfer=bt709:matrix=bt709:range=limited:chromal=left:dither=error_diffusion,\
        format=yuv420p,sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA,\
        sidedata=mode=delete:type=CONTENT_LIGHT_LEVEL,sidedata=mode=delete:type=DYNAMIC_HDR_PLUS")
}

fn video_start(stream: &Value) -> Result<&str, String> {
    stream["start_time"].as_str().filter(|value|
        value.parse::<f64>().is_ok_and(f64::is_finite)
    ).ok_or_else(|| "Cannot confirm the selected video stream start time for hardware encoding".into())
}

fn run_stages<const N: usize>(stages: [(&str, Command); N], signals: &Signals) -> Result<(), Failure> {
    if signals.requested() { return Err(Failure::Cancelled); }
    let mut children = Vec::with_capacity(N);
    let result = (|| {
        for (label, mut command) in stages {
            command.process_group(0);
            // Each stage can exit on normal stop signals. Dropping its Command closes the parent's pipe ends.
            unsafe { command.pre_exec(media_signals::unblock); }
            let child = command.spawn().map_err(|error| format!("Cannot start {label} ({error})"))?;
            children.push((label, child));
        }
        let pids = children.iter().map(|(label, child)|
            process::open_pidfd(child.id() as libc::pid_t).ok_or_else(|| format!("Cannot observe {label} exit"))
        ).collect::<Result<Vec<_>, _>>()?;
        let mut events = std::iter::once(&signals.fd).chain(&pids).map(|fd|
            libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 }
        ).collect::<Vec<_>>();
        let mut remaining = children.len();
        while remaining != 0 {
            // Both descriptors remain owned while poll initializes the returned event flags.
            if unsafe { libc::poll(events.as_mut_ptr(), events.len() as libc::nfds_t, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { continue; }
                return Err(Failure::Operation(format!("Cannot observe the video conversion ({error})")));
            }
            if events[0].revents & libc::POLLIN != 0 && signals.requested() { return Err(Failure::Cancelled); }
            for (event, (label, child)) in events[1..].iter_mut().zip(&mut children) {
                if event.revents & libc::POLLIN != 0 {
                    let status = child.wait().map_err(|error| format!("Cannot read {label} exit status ({error})"))?;
                    if !status.success() { return Err(Failure::Operation(format!("{label} failed ({status})"))); }
                    event.fd = -1;
                    remaining -= 1;
                } else if event.revents != 0 {
                    return Err(Failure::Operation(format!("Lost the {label} event descriptor")));
                }
            }
        }
        Ok(())
    })();
    if result.is_err() {
        for (_, child) in &mut children { let _ = child.kill(); }
        for (_, child) in &mut children { let _ = child.wait(); }
    }
    result
}

fn video_pipe() -> Result<(Stdio, Stdio), String> {
    let mut fds = [-1; 2];
    // Both descriptors are uniquely owned on success and closed on exec except at the chosen standard stream.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(format!("Cannot open a media stage pipe ({})", io::Error::last_os_error()));
    }
    Ok(unsafe { (Stdio::from(File::from_raw_fd(fds[0])), Stdio::from(File::from_raw_fd(fds[1]))) })
}

fn iris_encoder(bitrate: u32) -> Command {
    let mut command = Command::new("/usr/bin/gst-launch-1.0");
    // The raw Matroska demuxer may default to BT.601. Tag the already mapped pixels before planar repacking.
    command.args(["-q", "fdsrc", "fd=0", "!", "matroskademux", "!", "capssetter",
        "caps=video/x-raw,colorimetry=bt709,chroma-site=mpeg2", "replace=false", "!", "videoconvert",
        "!", "video/x-raw,format=NV12,colorimetry=bt709", "!", "v4l2h264enc"])
        .arg(format!("extra-controls=controls,video_bitrate=(int){bitrate}"))
        .args(["!", "h264parse", "!", "matroskamux", "streamable=true", "offset-to-zero=false",
            "!", "fdsink", "fd=1", "sync=false"]);
    command
}

fn transcode_iris(
    mut tone_map: Command, ffmpeg: &Path, input: &File, output: File, bitrate: u32, start: &str,
    signals: &Signals,
) -> Result<(), Failure> {
    // The audio reader needs an independent offset on the exact admitted inode.
    let audio_source = File::open(format!("/proc/self/fd/{}", input.as_raw_fd()))
        .map_err(|error| format!("Cannot reopen the selected audio source ({error})"))?;
    let audio_fd = input_fd(&audio_source).map_err(|error| format!("Cannot pass the selected audio source ({error})"))?;
    let (iris_input, mapped_video) = video_pipe()?;
    let (mux_input, encoded_video) = video_pipe()?;
    tone_map.args(["-fps_mode:v", "passthrough", "-enc_time_base:v", "demux", "-c:v", "rawvideo",
        "-threads:v", "1", "-tag:v", "I420", "-allow_raw_vfw", "1", "-f", "matroska", "pipe:1"])
        .stdout(mapped_video);
    let mut iris = iris_encoder(bitrate);
    iris.stdin(iris_input).stdout(encoded_video);
    let mut mux = Command::new(ffmpeg);
    mux.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-xerror", "-y", "-copyts", "-itsoffset", start,
        "-protocol_whitelist", "pipe", "-f", "matroska", "-i", "pipe:0"]);
    add_input(&mut mux, &audio_fd);
    mux.args(["-map", "0:V:0", "-map", "1:a?", "-c", "copy", "-bsf:v",
        "h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0:chroma_sample_loc_type=0", "-map_metadata", "-1",
        "-map_chapters", "-1", "-f", "matroska", "fd:"])
        .stdin(mux_input).stdout(Stdio::from(output));
    run_stages([("FFmpeg tone mapping", tone_map), ("GStreamer Iris encoding", iris), ("FFmpeg audio and video muxing", mux)], signals)
}

fn convert(input: &Path, output: &Path, encoding: Encoding, ffmpeg: &Path, ffprobe: &Path) -> Result<(), Failure> {
    let (extension, muxer, audio_encoder) = match output.extension().and_then(OsStr::to_str) {
        Some("mkv") => ("mkv", "matroska", "copy"),
        Some("webm") => ("webm", "webm", "libopus"),
        _ => return Err(Failure::Operation("Choose a new .mkv or .webm output file".into())),
    };
    if !fs::metadata(input).is_ok_and(|metadata| metadata.is_file()) {
        return Err(Failure::Operation("Choose a readable local MKV or MP4 video file".into()));
    }
    let mut input = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(input)
        .map_err(|error| format!("Cannot open the input video: {error}"))?;
    if !input.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(Failure::Operation("Choose a regular local video file".into()));
    }
    let signals = Signals::new()?;
    let source = probe(ffprobe, &mut input, false)?;
    let transfer = source_transfer(&source)?;
    let mut output = Recording::open_with_extension(output, ".uke-hdr.XXXXXX", extension)?;
    input.rewind().map_err(|error| format!("Cannot seek the input video: {error}"))?;
    let fd = input_fd(&input).map_err(|error| format!("Cannot pass the input video to FFmpeg: {error}"))?;
    let encoded = output.file.try_clone().map_err(|error| format!("Cannot pass the output file to FFmpeg: {error}"))?;
    let mut encode = Command::new(ffmpeg);
    encode.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-xerror", "-y", "-filter_threads", "2"]);
    let mut mapped_filter = filter(transfer);
    if matches!(encoding, Encoding::IrisH264 { .. }) {
        // The video-only intermediate starts at zero. Restore the source video offset when adding audio.
        encode.arg("-copyts");
        mapped_filter.push_str(",setpts=PTS-STARTPTS");
    }
    add_input(&mut encode, &fd);
    encode.args(["-map", "0:V:0", "-map_metadata", "-1", "-map_chapters", "-1", "-vf"])
        .arg(mapped_filter).stdin(Stdio::null());
    match encoding {
        Encoding::Vp9 => {
            encode.args(["-map", "0:a?", "-c:v", "libvpx-vp9", "-crf", "18", "-b:v", "0", "-deadline", "good",
                "-cpu-used", "4", "-threads:v", "4", "-row-mt", "1", "-c:a", audio_encoder,
                "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_trc", "bt709",
                "-color_primaries", "bt709", "-chroma_sample_location", "left", "-f", muxer, "fd:"])
                .stdout(Stdio::from(encoded));
            run_stages([("Fedora FFmpeg conversion", encode)], &signals)?;
        }
        Encoding::IrisH264 { bitrate } =>
            transcode_iris(encode, ffmpeg, &input, encoded, bitrate, video_start(&source)?, &signals)?,
    }
    let converted = probe(ffprobe, &mut output.file, true)?;
    if converted["codec_name"] != encoding.codec() || converted["pix_fmt"] != "yuv420p"
        || converted["color_range"] != "tv" || converted["color_space"] != "bt709"
        || converted["color_transfer"] != "bt709" || converted["color_primaries"] != "bt709"
        || converted["chroma_location"] != "left" || converted["width"] != source["width"] || converted["height"] != source["height"]
        || OUTPUT_HDR_TYPES.iter().any(|name| side_data(&converted, name).is_some())
    {
        return Err(Failure::Operation("The encoded file did not verify as limited-range BT.709 SDR".into()));
    }
    if signals.requested() { return Err(Failure::Cancelled); }
    output.publish(1)?;
    Ok(())
}

pub fn command(args: &[OsString]) -> Result<u8, (String, u8)> {
    if matches!(args, [help] if help == "--help" || help == "-h") {
        println!("{USAGE}\n{HARDWARE_USAGE}\nUses Fedora ffmpeg-free to convert local BT.2020 PQ or HLG video to BT.709 SDR. MKV copies the audio tracks. WebM encodes them as Opus. The Iris option encodes H.264 on the hardware and takes the target rate in decimal kbit/s.");
        return Ok(0);
    }
    let Some((input, output, encoding)) = Encoding::arguments(args)
        else { return Err((format!("{USAGE}\n{HARDWARE_USAGE}"), 64)); };
    convert(input, output, encoding, Path::new("/usr/bin/ffmpeg"), Path::new("/usr/bin/ffprobe"))
        .map(|()| 0)
        .map_err(|error| match error {
            Failure::Cancelled => ("HDR conversion stopped".into(), 130),
            Failure::Operation(message) => (message, 1),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pq() -> Value {
        json!({"pix_fmt":"yuv420p10le","color_space":"bt2020nc","color_primaries":"bt2020",
            "color_transfer":"smpte2084","color_range":"tv","width":1920,"height":1080})
    }

    #[test]
    fn hardware_h264_is_explicit_and_uses_only_the_v4l2_encoder() {
        let legacy = ["input.mkv", "new.webm"].map(OsString::from);
        assert_eq!(Encoding::arguments(&legacy).unwrap().2, Encoding::Vp9);
        let hardware = ["input.mkv", "new.mkv", "--iris-h264", "4500"].map(OsString::from);
        let mode = Encoding::arguments(&hardware).unwrap().2;
        assert_eq!(mode, Encoding::IrisH264 { bitrate: 4_500_000 });
        let command = iris_encoder(4_500_000);
        let argv = command.get_args().map(|word| word.to_str().unwrap()).collect::<Vec<_>>();
        assert!(argv.contains(&"v4l2h264enc"));
        assert!(argv.contains(&"extra-controls=controls,video_bitrate=(int)4500000"));
        assert!(argv.contains(&"caps=video/x-raw,colorimetry=bt709,chroma-site=mpeg2"));
        for invalid in [
            ["input.mkv", "new.webm", "--iris-h264", "4500"],
            ["input.mkv", "new.mkv", "--iris-h264", "0"],
            ["input.mkv", "new.mkv", "--iris-h264", "3000000"],
        ] {
            assert!(Encoding::arguments(&invalid.map(OsString::from)).is_none());
        }
    }

    #[test]
    fn hardware_stages_close_their_pipe_and_keep_explicit_video_offsets() {
        assert_eq!(video_start(&json!({"start_time":"0.083000"})).unwrap(), "0.083000");
        assert!(video_start(&json!({"start_time":"N/A"})).is_err());
        let (reader, writer) = video_pipe().unwrap();
        let mut producer = Command::new("/usr/bin/sh");
        producer.args(["-c", "printf '%s\\n' mapped-frame"]).stdout(writer);
        let mut receiver = Command::new("/usr/bin/sh");
        receiver.args(["-c", "read -r value && test \"$value\" = mapped-frame && ! read -r extra"]).stdin(reader);
        let signals = Signals::new().unwrap();
        assert!(run_stages([("test producer", producer), ("test receiver", receiver)], &signals).is_ok());
    }

    #[test]
    fn prioritizes_pq_content_light_then_mastering_peak() {
        let mut stream = pq();
        let peak = |stream: &Value| match source_transfer(stream).unwrap() {
            Transfer::Pq { peak } => peak,
            Transfer::Hlg => panic!("expected PQ"),
        };
        assert_eq!(peak(&stream), 10.0);
        stream["side_data_list"] = json!([
            {"side_data_type":MASTERING,"max_luminance":"1200/1"},
            {"side_data_type":LIGHT_LEVEL,"max_content":600}
        ]);
        assert_eq!(peak(&stream), 6.0);
        stream["side_data_list"][1]["max_content"] = json!(0);
        assert_eq!(peak(&stream), 12.0);
        stream["side_data_list"][0]["max_luminance"] = json!("1/0");
        assert_eq!(peak(&stream), 10.0);
    }

    #[test]
    fn hlg_uses_the_reference_display_and_luminance_based_ootf() {
        let mut stream = pq();
        stream["color_transfer"] = json!("arib-std-b67");
        stream["side_data_list"] = json!([{ "side_data_type": LIGHT_LEVEL, "max_content": 600 }]);
        let hlg = filter(source_transfer(&stream).unwrap());
        assert!(hlg.starts_with("zscale=transfer=linear:npl=100:agamma=0,format=gbrpf32le,"));
        assert!(hlg.contains("tonemap=mobius:param=0.3:desat=0:peak=10,"));
        let pq = filter(Transfer::Pq { peak: 6.0 });
        assert!(pq.starts_with("zscale=transfer=linear:npl=100,format=gbrpf32le,"));
        assert!(pq.contains("tonemap=mobius:param=0.3:desat=0:peak=6,"));
    }

    #[test]
    fn rejects_incomplete_or_incompatible_color_signalling() {
        for (field, bad) in [
            ("pix_fmt",json!("yuv420p")), ("color_transfer",json!("bt709")),
            ("color_primaries",json!("bt709")), ("color_range",Value::Null),
            ("width",json!(1919)), ("side_data_list",json!([{"side_data_type":"DOVI configuration record"}]))
        ] {
            let mut stream = pq();
            stream[field] = bad;
            assert!(source_transfer(&stream).is_err(), "{field}");
        }
    }
}
