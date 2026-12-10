// SPDX-License-Identifier: MIT

use super::{verify_control, V4l2Control, V4L2_CID_CODEC_BASE};
use gstreamer as gst;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::RawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use tokio::io::unix::AsyncFd;

const VIDIOC_S_CTRL: libc::c_ulong = 0xc008_561c;
const V4L2_CID_GOP_SIZE: u32 = V4L2_CID_CODEC_BASE + 203;
const V4L2_CID_BITRATE_MODE: u32 = V4L2_CID_CODEC_BASE + 206;
const V4L2_CID_HEVC_HIER_CODING_TYPE: u32 = V4L2_CID_CODEC_BASE + 606;
const V4L2_CID_HEVC_HIER_CODING_LAYER: u32 = V4L2_CID_CODEC_BASE + 607;
const V4L2_BITRATE_VBR: i32 = 0;
const V4L2_HEVC_HIERARCHICAL_P: i32 = 1;
pub(super) const READY: &str = "uke-hevc-layer-control-ready";

#[derive(Clone, Copy)]
pub(super) struct Layers(u8);

impl Layers {
    pub(super) fn parse(value: &str) -> Result<Self, &'static str> {
        match value.as_bytes() {
            [count @ b'2'..=b'6'] => Ok(Self(*count - b'0')),
            _ => Err("Choose an initial HEVC temporal layer count from 2 to 6"),
        }
    }

    fn settings(self) -> [(u32, &'static str, i32); 4] {
        let enhancement = i32::from(self.0) - 1;
        let sub_gop = 1_u32 << enhancement;
        let gop = (60_u32.div_ceil(sub_gop) * sub_gop) as i32;
        [
            (
                V4L2_CID_BITRATE_MODE,
                "video_bitrate_mode",
                V4L2_BITRATE_VBR,
            ),
            (
                V4L2_CID_HEVC_HIER_CODING_TYPE,
                "hevc_hierarchical_coding_type",
                V4L2_HEVC_HIERARCHICAL_P,
            ),
            (
                V4L2_CID_HEVC_HIER_CODING_LAYER,
                "hevc_hierarchical_coding_layer",
                enhancement,
            ),
            (V4L2_CID_GOP_SIZE, "video_gop_size", gop),
        ]
    }

    pub(super) fn apply_initial(self, controls: &mut gst::Structure) {
        for (_, name, value) in self.settings() {
            controls.set(name, value);
        }
    }

    pub(super) fn verify_initial(self, fd: RawFd) -> Result<(), String> {
        for (id, name, value) in self.settings() {
            verify_control(fd, id, value, name)?;
        }
        Ok(())
    }

    pub(super) fn announce_ready(self) {
        log(format_args!(
            "Iris HEVC layer control ready (1–{} layers)",
            self.0
        ));
    }
}

fn live_kernel(release: &str) -> bool {
    let Some((base, revision)) = release
        .trim()
        .strip_suffix("-unstable")
        .and_then(|s| s.split_once('-'))
    else {
        return false;
    };
    let mut versions = base.split('.').map(str::parse::<u32>);
    let (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) = (
        versions.next(),
        versions.next(),
        versions.next(),
        versions.next(),
    ) else {
        return false;
    };
    revision
        .parse::<u32>()
        .is_ok_and(|revision| (major, minor, patch, revision) >= (7, 3, 8, 16))
}

pub(super) fn open_commands(fd: RawFd) -> Result<File, String> {
    let supported = fs::read_to_string("/proc/sys/kernel/osrelease")
        .is_ok_and(|release| live_kernel(&release))
        && fs::read("/proc/device-tree/compatible").is_ok_and(|value| {
            value
                .split(|&byte| byte == 0)
                .any(|part| part == b"xiaomi,uke")
        });
    if !supported {
        return Err(
            "Live HEVC layer control requires the Uke 7.3.8-16 or newer unstable kernel".into(),
        );
    }
    open_pipe(fd)
}

fn open_pipe(fd: RawFd) -> Result<File, String> {
    let error = "Pass the inherited read end of a pipe as the HEVC layer control descriptor";
    let path = format!("/proc/self/fd/{fd}");
    // Reopen the validated pipe so nonblocking mode applies only to this recording.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0
        || flags & (libc::O_PATH | libc::O_ACCMODE) != libc::O_RDONLY
        || !fs::metadata(&path).is_ok_and(|entry| entry.file_type().is_fifo())
    {
        return Err(error.into());
    }
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| error.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    #[test]
    fn configures_whole_sub_gops_for_every_initial_layer_count() {
        for count in 2..=6 {
            let layers = Layers::parse(&count.to_string()).unwrap();
            let settings = layers.settings();
            assert_eq!(settings[2].2, count - 1);
            assert_eq!(settings[3].2 % (1 << (count - 1)), 0);
        }
        for invalid in ["0", "1", "7", "06", "+3", "3 "] {
            assert!(Layers::parse(invalid).is_err());
        }
    }

    #[test]
    fn frames_commands_without_turning_invalid_lines_into_valid_requests() {
        let mut input = Commands::new(Layers::parse("3").unwrap());
        assert_eq!(input.parse_byte(b'1'), None);
        assert_eq!(input.parse_byte(b'\n'), Some(Ok(1)));
        let commands = b"33\n\n4\n3\n"
            .iter()
            .filter_map(|&byte| input.parse_byte(byte))
            .collect::<Vec<_>>();
        assert_eq!(commands, [Err(()), Err(()), Ok(3)]);
    }

    #[test]
    fn rejects_kernel_releases_without_the_fitted_live_control() {
        assert!(live_kernel("7.3.8-16-unstable\n"));
        assert!(live_kernel("7.3.8-100-unstable"));
        assert!(live_kernel("7.3.9-1-unstable"));
        for release in [
            "7.3.8-15-unstable",
            "7.3.7-50-unstable",
            "7.3.8-16",
            "7.3.8.0-16-unstable",
            "7.3.8-x-unstable",
        ] {
            assert!(!live_kernel(release));
        }
    }

    #[test]
    fn reopens_only_the_read_end_without_changing_the_inherited_pipe_flags() {
        let mut descriptors = [-1; 2];
        assert_eq!(
            unsafe { libc::pipe2(descriptors.as_mut_ptr(), libc::O_CLOEXEC) },
            0
        );
        let [read, write] = descriptors.map(|fd| unsafe { OwnedFd::from_raw_fd(fd) });
        let mut input = open_pipe(read.as_raw_fd()).unwrap();
        assert!(open_pipe(write.as_raw_fd()).is_err());
        assert!(open_pipe(-1).is_err());
        assert_eq!(
            unsafe { libc::fcntl(read.as_raw_fd(), libc::F_GETFL) } & libc::O_NONBLOCK,
            0
        );
        assert_eq!(
            input.read(&mut [0; 1]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        File::from(write).write_all(b"1\n").unwrap();
        let mut contents = Vec::new();
        input.read_to_end(&mut contents).unwrap();
        assert_eq!(contents, b"1\n");
    }
}

pub(super) async fn read_commands(
    input: Option<&AsyncFd<File>>,
    bytes: &mut [u8],
) -> io::Result<usize> {
    match input {
        Some(input) => {
            input
                .async_io(tokio::io::Interest::READABLE, |mut file| file.read(bytes))
                .await
        }
        None => Ok(0),
    }
}

pub(super) fn log(message: std::fmt::Arguments<'_>) {
    let _ = writeln!(io::stderr().lock(), "{message}");
}

#[derive(Default)]
enum Line {
    #[default]
    Empty,
    Digit(u8),
    Invalid,
}

pub(super) struct Commands {
    maximum: u8,
    current: u8,
    line: Line,
}

impl Commands {
    pub(super) fn new(layers: Layers) -> Self {
        Self {
            maximum: layers.0,
            current: layers.0,
            line: Line::Empty,
        }
    }

    fn parse_byte(&mut self, byte: u8) -> Option<Result<u8, ()>> {
        if byte == b'\n' {
            return match std::mem::take(&mut self.line) {
                Line::Empty => None,
                Line::Digit(count) if count <= self.maximum => Some(Ok(count)),
                _ => Some(Err(())),
            };
        }
        self.line = match (&self.line, byte) {
            (Line::Empty, b'1'..=b'6') => Line::Digit(byte - b'0'),
            _ => Line::Invalid,
        };
        None
    }

    pub(super) fn apply(&mut self, fd: RawFd, bytes: &[u8]) {
        let mut invalid = false;
        for &byte in bytes {
            match self.parse_byte(byte) {
                Some(Ok(count)) if count != self.current => {
                    let id = V4L2_CID_HEVC_HIER_CODING_LAYER;
                    let value = i32::from(count) - 1;
                    let mut control = V4l2Control { id, value };
                    // The running recording owns the same encoder descriptor used during setup.
                    let result = unsafe { libc::ioctl(fd, VIDIOC_S_CTRL, &mut control) };
                    if result == 0
                        && verify_control(fd, id, value, "HEVC temporal layer count").is_ok()
                    {
                        self.current = count;
                        log(format_args!("Iris HEVC requested {count} temporal layers"));
                    } else {
                        log(format_args!("The Iris encoder rejected the request for {count} HEVC temporal layers"));
                    }
                }
                Some(Err(())) => invalid = true,
                _ => (),
            }
        }
        if invalid {
            log(format_args!(
                "Send one HEVC temporal layer count from 1 to {} per line",
                self.maximum
            ));
        }
    }
}
