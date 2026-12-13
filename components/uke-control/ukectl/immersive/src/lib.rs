// SPDX-License-Identifier: MIT
//! On-demand playback of local, unencrypted files. No global display or mixer changes.
mod atmos;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

type Result<T> = std::result::Result<T, String>;
const HELP: &str =
    "ukectl media inspect FILE\nukectl media play FILE auto|sdr|off stereo|headphones|off";
const INPUT: &[&str] = &[
    "-v",
    "error",
    "-protocol_whitelist",
    "file",
    "-format_whitelist",
    "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,obu,eac3",
    "-probesize",
    "4194304",
    "-analyzeduration",
    "3000000",
];
const LIMIT: u64 = 524288;

fn tool(name: &str) -> PathBuf {
    #[cfg(test)]
    {
        PathBuf::from(name)
    }
    #[cfg(not(test))]
    {
        Path::new("/usr/bin").join(name)
    }
}

struct Job(Child);
impl Drop for Job {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
impl Job {
    fn launch(cmd: &mut Command) -> Result<Self> {
        cmd.spawn()
            .map(Self)
            .map_err(|e| format!("Could not start {:?} ({e})", cmd.get_program()))
    }
    fn finish(&mut self) -> Result<()> {
        let status = self.0.wait().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Media process failed ({status})"))
        }
    }
}

fn probe(name: &str) -> Command {
    let mut c = Command::new("/usr/bin/timeout");
    c.args(["--foreground", "-k", "1", "9"]).arg(tool(name));
    c
}
fn capture(c: &mut Command) -> Result<Vec<u8>> {
    let mut job = Job::launch(
        c.stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped()),
    )?;
    let mut bytes = Vec::new();
    job.0
        .stdout
        .take()
        .unwrap()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Media metadata exceeds limit".into());
    }
    job.finish()?;
    Ok(bytes)
}
fn metadata(path: &Path, opts: &[&str]) -> Result<Value> {
    let bytes = capture(
        probe("ffprobe")
            .args(INPUT)
            .args(opts)
            .args(["-of", "json"])
            .arg(path),
    )?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
fn has_vision(data: &Value) -> bool {
    data["frames"].as_array().is_some_and(|frames| {
        frames.iter().any(|frame| {
            frame["side_data_list"].as_array().is_some_and(|items| {
                items
                    .iter()
                    .any(|v| v["side_data_type"] == "Dolby Vision Metadata")
            })
        })
    })
}

fn extract(path: &Path, stream: u64, short: bool) -> Command {
    let mut c = if short {
        probe("ffmpeg")
    } else {
        Command::new(tool("ffmpeg"))
    };
    c.arg("-nostdin")
        .args(INPUT)
        .arg("-i")
        .arg(path)
        .arg("-map")
        .arg(format!("0:{stream}"))
        .args(["-c:a", "copy"]);
    if short {
        c.args(["-frames:a", "8"]);
    }
    c.args(["-f", "data", "pipe:1"]);
    c
}

struct Info {
    path: PathBuf,
    video: Option<String>,
    vision: bool,
    objects: u16,
    stream: Option<u64>,
    offset: f64,
    external_id: usize,
}
impl Info {
    fn inspect(file: &Path) -> Result<Self> {
        let path = fs::canonicalize(file).map_err(|e| e.to_string())?;
        if !path.is_file() {
            return Err("Select a local file".into());
        }
        let data=metadata(&path,&["-show_entries","format=format_name:stream=index,codec_type,codec_name,start_time:stream_disposition=attached_pic"])?;
        let streams = data["streams"].as_array().ok_or("No media streams")?;
        let v = streams
            .iter()
            .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
        let video = v.map(|s| s["codec_name"].as_str().unwrap_or("unknown").to_owned());
        let vision = matches!(video.as_deref(), Some("hevc" | "av1"))
            && metadata(
                &path,
                &[
                    "-select_streams",
                    "V:0",
                    "-read_intervals",
                    "%+#12",
                    "-show_entries",
                    "frame=stream_index:frame_side_data=side_data_type",
                ],
            )
            .is_ok_and(|f| has_vision(&f));
        let mut info = Self {
            path,
            video,
            vision,
            stream: None,
            objects: 0,
            offset: 0.0,
            external_id: 1 + streams
                .iter()
                .filter(|s| s["codec_type"] == "audio")
                .count(),
        };
        let start = |s: &Value| {
            s["start_time"]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        for audio in streams.iter().filter(|s| s["codec_name"] == "eac3").take(4) {
            let Some(idx) = audio["index"].as_u64() else {
                continue;
            };
            let raw = data["format"]["format_name"] == "eac3";
            let object_count = if raw {
                atmos::inspect(BufReader::new(
                    File::open(&info.path).map_err(|e| e.to_string())?,
                ))
            } else {
                capture(&mut extract(&info.path, idx, true))
                    .and_then(|b| atmos::inspect(b.as_slice()))
            };
            if let Ok(objects) = object_count {
                info.stream = (!raw).then_some(idx);
                info.objects = objects;
                info.offset = v
                    .map(|video| start(audio) - start(video))
                    .unwrap_or_default();
                break;
            }
        }
        Ok(info)
    }

    fn summary(&self) -> Value {
        json!({"video":self.video,"vision":self.vision,"atmos":self.objects>0,
            "objects":self.objects,"audio_stream":self.stream,"renderer":"gpu-next","audio_rate":48000})
    }

    fn play(&self, vision: &str, atmos: &str) -> Result<()> {
        if !matches!(vision, "auto" | "sdr" | "off")
            || !matches!(atmos, "stereo" | "headphones" | "off")
            || (vision == "off" && atmos == "off")
        {
            return Err(HELP.into());
        }
        if vision != "off" && !self.vision {
            return Err("No decoded Dolby Vision metadata in the video sample".into());
        }
        if atmos != "off" && self.objects == 0 {
            return Err("No supported E-AC-3 JOC stream".into());
        }
        let mut player = Command::new(tool("mpv"));
        player.args([
            "--no-config",
            "--load-scripts=no",
            "--no-ytdl",
            "--no-autoload-files",
            "--no-resume-playback",
            "--no-input-terminal",
            "--no-audio-display",
            "--volume-max=100",
            "--replaygain=no",
            "--no-ordered-chapters",
            "--msg-level=all=error",
        ]);
        if self.video.is_some() {
            player.args(["--vo=gpu-next", "--hwdec=no"]);
            if vision == "off" {
                player.arg("--vf=format=dolbyvision=no");
            }
            if vision == "sdr" {
                player.args([
                    "--target-colorspace-hint=no",
                    "--target-trc=bt.1886",
                    "--target-prim=bt.709",
                    "--tone-mapping=bt.2390",
                ]);
            } else {
                player.arg("--target-colorspace-hint=auto");
            }
        } else {
            player.args(["--force-window=yes", "--title=Uke Control"]);
        }
        #[cfg(test)]
        player.args([
            "--ao=null",
            "--vo=null",
            "--force-window=no",
            "--msg-level=all=info",
        ]);
        if atmos == "off" {
            return Job::launch(player.arg("--").arg(&self.path).stdin(Stdio::null()))?.finish();
        }
        // Explicitly select the new stream. mpv can prefer embedded E-AC-3 even when no decoder is available.
        player.args([
            "--demuxer-rawaudio-format=floatle",
            "--demuxer-rawaudio-channels=stereo",
            "--demuxer-rawaudio-rate=48000",
        ]);
        if self.video.is_some() {
            if !self.offset.is_finite() || self.offset.abs() > 60.0 {
                return Err("Unsupported audio timestamp".into());
            }
            player
                .arg("--audio-file=fd://0")
                .arg("--audio-demuxer=rawaudio")
                .arg(format!("--aid={}", self.external_id))
                .arg(format!("--audio-delay={:.6}", self.offset))
                .arg("--")
                .arg(&self.path);
        } else {
            player.args(["--demuxer=rawaudio", "-"]);
        }
        let mut demux = None;
        let input: Box<dyn Read> = if let Some(idx) = self.stream {
            let mut job = Job::launch(
                extract(&self.path, idx, false)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped()),
            )?;
            let stream = job.0.stdout.take().unwrap();
            demux = Some(job);
            Box::new(stream)
        } else {
            Box::new(File::open(&self.path).map_err(|e| e.to_string())?)
        };
        let mut mpv = Job::launch(player.stdin(Stdio::piped()))?;
        let out = mpv.0.stdin.take().unwrap();
        atmos::render(BufReader::new(input), out, atmos == "headphones")?;
        if let Some(mut job) = demux {
            job.finish()?;
        }
        mpv.finish()
    }
}
pub fn command(words: &[OsString]) -> Result<u8> {
    match words {
        [cmd] if cmd == "help" || cmd == "--help" || cmd == "-h" => println!("{HELP}"),
        [cmd, file] if cmd == "inspect" => {
            println!("{}", Info::inspect(Path::new(file))?.summary())
        }
        [cmd, file, v, a] if cmd == "play" => Info::inspect(Path::new(file))?
            .play(v.to_str().ok_or(HELP)?, a.to_str().ok_or(HELP)?)?,
        _ => return Err(HELP.into()),
    }
    Ok(0)
}
#[cfg(test)]
mod tests;
