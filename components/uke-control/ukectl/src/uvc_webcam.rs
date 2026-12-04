// SPDX-License-Identifier: MIT

use crate::{media_screen::ScreenSession, media_signals::Signals, state};
use gstreamer as gst;
use gst::prelude::*;
use std::ffi::OsString;
use std::fs;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use tokio::io::{unix::AsyncFd, Interest};

const USAGE: &str = "Usage: ukectl video usb-webcam GADGET /dev/videoN (--test-pattern | --camera CAMERA_ID | --screen)";
pub(crate) const FUNCTION: &str = "uvc.usb0";
const YUY2_GUID: &[u8] = b"YUY2\x00\x00\x10\x00\x80\x00\x00\xaa\x00\x38\x9b\x71";
const CAPS: &str = "video/x-raw,format=YUY2,width=320,height=240,framerate=5/1";
pub(crate) const FRAME: &str = "streaming/uncompressed/yuyv/qvga";
pub(crate) const FRAME_FIELDS: &[(&str, &str)] = &[
    ("wWidth", "320"), ("wHeight", "240"),
    ("dwMaxVideoFrameBufferSize", "153600"), ("dwDefaultFrameInterval", "2000000"),
    ("dwFrameInterval", "2000000"),
];

enum Source<'a> {
    Pattern,
    Camera(&'a str),
    Screen,
}

fn name(value: &str) -> bool {
    !value.is_empty() && value.len() <= 63 && !matches!(value, "." | "..")
        && value.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

fn device_name(device: &str) -> Option<&str> {
    let name = device.strip_prefix("/dev/")?;
    let index = name.strip_prefix("video")?;
    (!index.is_empty() && index.bytes().all(|c| c.is_ascii_digit())).then_some(name)
}

fn parse(args: &[OsString]) -> Option<(&str, &str, Source<'_>)> {
    let [gadget, device, source, options @ ..] = args else { return None };
    let gadget = gadget.to_str().filter(|gadget| name(gadget))?;
    let device = device.to_str()?;
    device_name(device)?;
    let input = match (source.to_str()?, options) {
        ("--test-pattern", []) => Source::Pattern,
        ("--camera", [id]) => Source::Camera(id.to_str().filter(|id|
            !id.trim().is_empty() && !id.chars().any(char::is_control))?),
        ("--screen", []) => Source::Screen,
        _ => return None,
    };
    Some((gadget, device, input))
}

fn attribute(path: &Path) -> Result<String, String> {
    let value = state::read_bounded(path, 512).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    String::from_utf8(value).map(|value| value.trim().to_owned())
        .map_err(|_| format!("Invalid text in {}", path.display()))
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize().map_err(|error| format!("Cannot verify {}: {error}", path.display()))
}

fn only_link(directory: &Path, expected: &Path) -> Result<(), String> {
    let mut links = fs::read_dir(directory).map_err(|error| format!("Cannot inspect {}: {error}", directory.display()))?
        .filter_map(|entry| match entry {
            Ok(entry) => match entry.file_type() {
                Ok(kind) if kind.is_symlink() => Some(Ok(entry.path())),
                Ok(_) => None,
                Err(error) => Some(Err(error)),
            },
            Err(error) => Some(Err(error)),
        });
    let link = links.next().transpose().map_err(|error| error.to_string())?;
    if links.next().is_none() && link.as_deref().map(canonical).transpose()?.as_deref() == Some(expected) {
        return Ok(());
    }
    Err(format!("Unexpected UVC descriptor links in {}", directory.display()))
}

fn checked_video(root: &Path, gadget: &str, node: &str) -> Result<String, String> {
    let gadgets = root.join("sys/kernel/config/usb_gadget");
    let gadget = gadgets.join(gadget);
    let function = canonical(&gadget.join("functions").join(FUNCTION))?;
    // Stock uvcsink resolves function_name without a gadget qualifier.
    for entry in fs::read_dir(&gadgets).map_err(|error| error.to_string())? {
        let other = entry.map_err(|error| error.to_string())?.path();
        if other != gadget && other.join("functions").join(FUNCTION).try_exists().map_err(|error| error.to_string())? {
            return Err("Another gadget uses the same UVC function name".into());
        }
    }
    if canonical(&gadget.join("configs/c.1").join(FUNCTION))? != function {
        return Err("The UVC function is outside the selected gadget configuration".into());
    }
    let udc = attribute(&gadget.join("UDC"))?;
    if !name(&udc) { return Err("The USB webcam gadget must already be bound to a device controller".into()); }
    let expected_video = canonical(&root.join("sys/class/udc").join(udc).join("gadget/video4linux").join(node))?;
    let video = canonical(&root.join("sys/class/video4linux").join(node))?;
    if video != expected_video || attribute(&video.join("function_name"))? != FUNCTION {
        return Err("The supplied V4L2 device does not belong to the selected UVC function".into());
    }

    let streaming = function.join("streaming");
    let format = canonical(&streaming.join("uncompressed/yuyv"))?;
    let frame = function.join(FRAME);
    let guid = state::read_bounded(&format.join("guidFormat"), 32).map_err(|error| error.to_string())?;
    if guid != YUY2_GUID {
        return Err("The USB webcam requires the configured YUY2 format".into());
    }
    for entry in fs::read_dir(&format).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_type().map_err(|error| error.to_string())?.is_dir() && entry.path() != frame {
            return Err("The USB webcam requires one configured frame size".into());
        }
    }
    for &(field, expected) in FRAME_FIELDS {
        if attribute(&frame.join(field))? != expected {
            return Err("The USB webcam requires the configured 320×240 YUY2 5 fps profile".into());
        }
    }
    let header = canonical(&streaming.join("header/h"))?;
    only_link(&header, &format)?;
    for speed in ["fs", "hs", "ss"] {
        only_link(&streaming.join("class").join(speed), &header)?;
    }
    attribute(&video.join("dev"))
}

fn admitted_device(gadget: &str, device: &str) -> Result<(), String> {
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // statfs writes only the supplied structure and checks the kernel configfs mount.
    if unsafe { libc::statfs(c"/sys/kernel/config".as_ptr(), stat.as_mut_ptr()) } != 0
        || unsafe { stat.assume_init() }.f_type != 0x6265_6570 {
        return Err("USB webcam requires the kernel configfs gadget tree".into());
    }
    let node = device_name(device).ok_or(USAGE)?;
    let info = fs::symlink_metadata(device).map_err(|error| format!("Cannot inspect webcam device: {error}"))?;
    let number = format!("{}:{}", libc::major(info.rdev()), libc::minor(info.rdev()));
    if !info.file_type().is_char_device() || checked_video(Path::new("/"), gadget, node)? != number {
        return Err("The webcam device number does not match the configured UVC output".into());
    }
    Ok(())
}

#[cfg(feature = "backend")]
pub(crate) fn managed_device(gadget: &str, udc: &str) -> Result<String, String> {
    let directory = Path::new("/sys/class/udc").join(udc).join("gadget/video4linux");
    let mut stream = None;
    for entry in fs::read_dir(directory).map_err(|_| "Cannot locate the registered USB webcam output")? {
        let entry = entry.map_err(|error| error.to_string())?;
        let device = format!("/dev/{}", entry.file_name().to_string_lossy());
        if device_name(&device).is_some() && attribute(&entry.path().join("function_name"))? == FUNCTION {
            if stream.replace(device).is_some() {
                return Err("More than one output belongs to the USB webcam function".into());
            }
        }
    }
    let device = stream.ok_or("Cannot locate the registered USB webcam output")?;
    admitted_device(gadget, &device)?;
    Ok(device)
}

struct Pipeline(gst::Pipeline);
impl Drop for Pipeline { fn drop(&mut self) { let _ = self.0.set_state(gst::State::Null); } }

fn capture_description(source: &Source<'_>) -> String {
    let convert = "videoconvert ! videoscale ! videorate";
    let (input, output, aspect) = match source {
        Source::Pattern => ("videotestsrc is-live=true pattern=smpte", convert, ""),
        Source::Camera(_) => ("libcamerasrc name=camera ! video/x-raw,width=640,height=480", convert, ""),
        // A compositor raster has square pixels. Fixate its PAR before letterboxing.
        Source::Screen => ("pipewiresrc name=screen on-disconnect=error provide-clock=false \
            ! video/x-raw,pixel-aspect-ratio=1/1",
            "videorate ! video/x-raw,framerate=5/1 ! videoconvertscale add-borders=true", ",pixel-aspect-ratio=1/1"),
    };
    format!("{input} ! queue max-size-buffers=3 max-size-bytes=0 max-size-time=0 leaky=downstream \
        ! {output} ! {CAPS}{aspect}")
}

fn description(device: &str, source: &Source<'_>) -> String {
    format!("{} ! uvcsink v4l2sink::device={device}", capture_description(source))
}

fn bind_screen(pipeline: &gst::Pipeline, screen: &ScreenSession) -> Result<(), String> {
    let capture = pipeline.by_name("screen").ok_or("Cannot select the screen stream")?;
    screen.bind(&capture);
    let properties = gst::Structure::builder("properties")
        .field("node.dont-fallback", true)
        .field("node.dont-reconnect", true)
        .field("node.dont-move", true)
        .build();
    capture.set_property("stream-properties", properties);
    Ok(())
}

async fn stream(gadget: &str, device: &str, source: &Source<'_>, screen: Option<&ScreenSession>,
    signal: &AsyncFd<BorrowedFd<'_>>, signals: &Signals) -> Result<(), String> {
    admitted_device(gadget, device)?;
    let element = gst::parse::launch(&description(device, source)).map_err(|error| error.to_string())?;
    let pipeline = Pipeline(element.downcast::<gst::Pipeline>().map_err(|_| "Cannot create the USB webcam pipeline")?);
    match source {
        Source::Pattern => (),
        Source::Camera(id) => pipeline.0.by_name("camera").ok_or("Cannot select the camera")?.set_property("camera-name", *id),
        Source::Screen => bind_screen(&pipeline.0, screen.ok_or("Screen capture requires portal consent")?)?,
    }
    let bus = pipeline.0.bus().ok_or("Cannot observe the USB webcam pipeline")?;
    let fd = bus.pollfd();
    if fd < 0 { return Err("Cannot observe the USB webcam pipeline".into()); }
    // The bus retains the descriptor for the lifetime of the watcher.
    let watcher = unsafe { AsyncFd::register_with_interest(BorrowedFd::borrow_raw(fd), Interest::READABLE) }
        .map_err(|_| "Cannot observe the USB webcam pipeline")?;
    pipeline.0.set_state(gst::State::Ready).map_err(|_| "Cannot open the USB webcam pipeline")?;
    admitted_device(gadget, device)?;
    if signals.requested() { return Ok(()); }
    pipeline.0.set_state(gst::State::Playing).map_err(|_| "Cannot start USB webcam streaming")?;
    eprintln!("USB webcam session started on {device}. Press Ctrl-C to stop.");
    loop {
        tokio::select! {
            biased;
            ready = signal.readable() => {
                let mut ready = ready.map_err(|_| "Cannot observe USB webcam interruption")?;
                if signals.requested() { return Ok(()); }
                ready.clear_ready();
            }
            ready = watcher.readable() => {
                let mut ready = ready.map_err(|_| "Cannot observe USB webcam events")?;
                while let Some(message) = bus.pop() {
                    match message.view() {
                        gst::MessageView::Error(error) => return Err(format!("USB webcam failed: {}", error.error())),
                        gst::MessageView::Eos(_) => return Ok(()),
                        gst::MessageView::Latency(_) => { let _ = pipeline.0.recalculate_latency(); }
                        _ => (),
                    }
                }
                ready.clear_ready();
            }
        }
    }
}

async fn serve(gadget: &str, device: &str, source: Source<'_>, signals: &Signals) -> Result<(), String> {
    // Signals owns this descriptor until the current runtime stops.
    let signal = unsafe { AsyncFd::register_with_interest(signals.fd.as_fd(), Interest::READABLE) }
        .map_err(|_| "Cannot observe USB webcam interruption")?;
    if !matches!(source, Source::Screen) {
        return stream(gadget, device, &source, None, &signal, signals).await;
    }
    let screen = ScreenSession::open(&signal, signals).await?;
    let outcome = async {
        let closed = screen.watch_closed(&signal, signals).await?;
        tokio::select! {
            biased;
            _ = closed => Ok(()),
            result = stream(gadget, device, &source, Some(&screen), &signal, signals) => result,
        }
    }.await;
    screen.close().await;
    outcome
}

pub fn command(args: &[OsString]) -> Result<u8, (String, u8)> {
    if matches!(args, [help] if help == "--help" || help == "-h") {
        println!("{USAGE}");
        println!("Choose a bound UVC gadget configured for 320×240 YUY2 at 5 fps. Use cam -l to list camera IDs.");
        println!("Run --screen as the desktop user to select one monitor or window in the sharing dialog.");
        return Ok(0);
    }
    let (gadget, device, input) = parse(args).ok_or((USAGE.into(), 64))?;
    if matches!(input, Source::Screen) && unsafe { libc::geteuid() } == 0 {
        return Err(("Run USB webcam screen sharing as the active desktop user".into(), 64));
    }
    let run = || -> Result<(), String> {
        admitted_device(gadget, device)?;
        let signals = Signals::new()?;
        gst::init().map_err(|error| format!("GStreamer is unavailable: {error}"))?;
        if gst::ElementFactory::find("uvcsink").is_none() {
            return Err("Install Fedora's gstreamer1-plugins-bad-free package for USB webcam output".into());
        }
        match &input {
            Source::Camera(_) if gst::ElementFactory::find("libcamerasrc").is_none() =>
                return Err("Install Fedora's libcamera-gstreamer package for webcam camera input".into()),
            Source::Screen if gst::ElementFactory::find("pipewiresrc").is_none() =>
                return Err("Install Fedora's pipewire-gstreamer package for webcam screen sharing".into()),
            _ => (),
        }
        let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build()
            .map_err(|error| format!("Cannot launch the USB webcam session: {error}"))?;
        runtime.block_on(serve(gadget, device, input, &signals))
    };
    run().map(|()| 0).map_err(|error| (error, 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn requires_one_explicit_source_and_numbered_output() {
        let pattern = ["uke_uvc", "/dev/video16", "--test-pattern"].map(OsString::from);
        let (gadget, device, source) = parse(&pattern).unwrap();
        assert_eq!((gadget, device), ("uke_uvc", "/dev/video16"));
        assert!(matches!(source, Source::Pattern));
        let camera = ["uke_uvc", "/dev/video9", "--camera", "Front sensor"].map(OsString::from);
        let (_, device, source) = parse(&camera).unwrap();
        assert!(matches!(source, Source::Camera("Front sensor")));
        let graph = description(device, &source);
        assert!(graph.contains("libcamerasrc name=camera"));
        assert!(graph.contains(CAPS));
        assert!(graph.ends_with("uvcsink v4l2sink::device=/dev/video9"));
        assert!(!graph.contains("Front sensor"));

        let screen = ["uke_uvc", "/dev/video9", "--screen"].map(OsString::from);
        let (_, device, source) = parse(&screen).unwrap();
        assert!(matches!(source, Source::Screen));
        let graph = description(device, &source);
        assert!(graph.starts_with("pipewiresrc name=screen on-disconnect=error"));
        assert!(graph.contains("video/x-raw,pixel-aspect-ratio=1/1 ! queue"));
        assert!(graph.contains("videorate ! video/x-raw,framerate=5/1 ! videoconvertscale add-borders=true"));
        assert!(graph.contains(CAPS));
        assert!(graph.ends_with("uvcsink v4l2sink::device=/dev/video9"));

        for invalid in [
            &["../foreign", "/dev/video16", "--test-pattern"][..],
            &["uke_uvc", "/dev/v4l/by-id/output", "--test-pattern"],
            &["uke_uvc", "/dev/video16"],
            &["uke_uvc", "/dev/video16", "--camera", "\n"],
            &["uke_uvc", "/dev/video16", "--test-pattern", "--camera", "Front sensor"],
            &["uke_uvc", "/dev/video16", "--screen", "102"],
            &["uke_uvc", "/dev/video16", "--screen", "--test-pattern"],
        ] {
            let args: Vec<_> = invalid.iter().copied().map(OsString::from).collect();
            assert!(parse(&args).is_none());
        }
    }

    #[test]
    fn admits_the_exact_udc_output_and_refuses_ambiguous_or_altered_descriptors() {
        struct Scratch(PathBuf);
        impl Drop for Scratch { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let path = std::env::temp_dir().join(format!("uke-uvc-fixture-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let root = &scratch.0;
        let directory = |path: &Path| fs::create_dir_all(path).unwrap();
        let link = |source: &Path, target: &Path| { directory(target.parent().unwrap()); symlink(source, target).unwrap(); };
        let video = root.join("sys/devices/platform/test-controller/gadget.2/video4linux/video27");
        directory(&video);
        link(&video, &root.join("sys/class/video4linux/video27"));
        link(video.parent().unwrap().parent().unwrap(), &root.join("sys/class/udc/test/gadget"));
        fs::write(video.join("function_name"), "uvc.usb0\n").unwrap();
        fs::write(video.join("dev"), "81:27\n").unwrap();
        let gadgets = root.join("sys/kernel/config/usb_gadget");
        let gadget = gadgets.join("test_webcam");
        let function = gadget.join("functions/uvc.usb0");
        let streaming = function.join("streaming");
        let format = streaming.join("uncompressed/yuyv");
        let frame = format.join("qvga");
        let header = streaming.join("header/h");
        directory(&frame);
        link(&function, &gadget.join("configs/c.1/uvc.usb0"));
        fs::write(gadget.join("UDC"), "test\n").unwrap();
        fs::write(format.join("guidFormat"), YUY2_GUID).unwrap();
        for (field, value) in [("wWidth", "320\n"), ("wHeight", "240\n"),
            ("dwMaxVideoFrameBufferSize", "153600\n"), ("dwDefaultFrameInterval", "2000000\n"),
            ("dwFrameInterval", "2000000\n")]
        {
            fs::write(frame.join(field), value).unwrap();
        }
        link(&format, &header.join("yuyv"));
        for speed in ["fs", "hs", "ss"] {
            link(&header, &streaming.join("class").join(speed).join("h"));
        }
        assert_eq!(checked_video(root, "test_webcam", "video27").unwrap(), "81:27");
        assert!(checked_video(root, "test_webcam", "video28").is_err());
        fs::write(frame.join("dwFrameInterval"), "2000000\n1000000\n").unwrap();
        assert!(checked_video(root, "test_webcam", "video27").is_err());
        fs::write(frame.join("dwFrameInterval"), "2000000\n").unwrap();
        directory(&gadgets.join("foreign/functions/uvc.usb0"));
        assert!(checked_video(root, "test_webcam", "video27").unwrap_err().contains("same UVC function name"));
    }
}
