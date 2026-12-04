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
const MASTERING: &str = "Mastering display metadata";
const LIGHT_LEVEL: &str = "Content light level metadata";
const COLOR_FIELDS: &str = "stream=codec_name,pix_fmt,width,height,color_range,color_space,color_transfer,color_primaries,chroma_location:stream_side_data=side_data_type,max_content,max_luminance";
const OUTPUT_HDR_TYPES: [&str; 5] = [MASTERING, LIGHT_LEVEL, "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)", "DOVI configuration record", "Dolby Vision RPU Data"];

enum Failure {
    Cancelled,
    Operation(String),
}

impl From<String> for Failure {
    fn from(error: String) -> Self { Self::Operation(error) }
}

fn input_fd(file: &File) -> io::Result<OwnedFd> {
    // Only the selected FFmpeg child uses this inherited descriptor. The original file stays CLOEXEC.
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

fn run_encoder(command: &mut Command, signals: &Signals) -> Result<(), Failure> {
    if signals.requested() { return Err(Failure::Cancelled); }
    command.process_group(0);
    // The child owns no other operations. Its inherited stop signals are unblocked before exec.
    unsafe { command.pre_exec(media_signals::unblock); }
    let mut child = command.spawn().map_err(|error| format!("Cannot start Fedora's ffmpeg-free package: {error}"))?;
    let result = (|| {
        let child_fd = process::open_pidfd(child.id() as libc::pid_t).ok_or("Cannot observe FFmpeg exit".to_owned())?;
        let mut events = [
            libc::pollfd { fd: signals.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: child_fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        loop {
            // Both descriptors remain owned while poll initializes the returned event flags.
            if unsafe { libc::poll(events.as_mut_ptr(), events.len() as libc::nfds_t, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { continue; }
                return Err(Failure::Operation(format!("Cannot observe FFmpeg conversion: {error}")));
            }
            if events[0].revents & libc::POLLIN != 0 && signals.requested() { return Err(Failure::Cancelled); }
            if events[1].revents & libc::POLLIN != 0 { break; }
            if events.iter().any(|event| event.revents != 0) {
                return Err(Failure::Operation("An FFmpeg conversion event descriptor was lost".into()));
            }
        }
        let status = child.wait().map_err(|error| format!("Cannot read FFmpeg exit status: {error}"))?;
        if !status.success() { return Err(Failure::Operation(format!("FFmpeg conversion failed ({status})"))); }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn convert(input: &Path, output: &Path, ffmpeg: &Path, ffprobe: &Path) -> Result<(), Failure> {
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
    add_input(&mut encode, &fd);
    encode.args(["-map", "0:V:0", "-map", "0:a?", "-map_metadata", "-1", "-map_chapters", "-1", "-vf"])
        .arg(filter(transfer)).args(["-c:v", "libvpx-vp9", "-crf", "18", "-b:v", "0", "-deadline", "good", "-cpu-used", "4",
            "-threads:v", "4", "-row-mt", "1", "-c:a", audio_encoder, "-pix_fmt", "yuv420p", "-color_range", "tv",
            "-colorspace", "bt709", "-color_trc", "bt709", "-color_primaries", "bt709", "-chroma_sample_location", "left",
            "-f", muxer, "fd:"])
        .stdin(Stdio::null()).stdout(Stdio::from(encoded));
    run_encoder(&mut encode, &signals)?;
    let converted = probe(ffprobe, &mut output.file, true)?;
    if converted["codec_name"] != "vp9" || converted["pix_fmt"] != "yuv420p"
        || converted["color_range"] != "tv" || converted["color_space"] != "bt709"
        || converted["color_transfer"] != "bt709" || converted["color_primaries"] != "bt709"
        || converted["chroma_location"] != "left"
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
        println!("{USAGE}\nUses Fedora ffmpeg-free to convert local BT.2020 PQ or HLG video to BT.709 SDR. MKV copies the audio tracks. WebM encodes them as Opus.");
        return Ok(0);
    }
    let [input, output] = args else { return Err((USAGE.into(), 64)); };
    convert(Path::new(input), Path::new(output), Path::new("/usr/bin/ffmpeg"), Path::new("/usr/bin/ffprobe"))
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
