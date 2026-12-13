use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

use crate::gamepad::ActiveSession;
use crate::wayland::TextEditor;

const HELPER: &str = "/usr/libexec/uke-keyboard-dictation";
const MODEL: &str = "/usr/share/uke-plasma-keyboard-rs/dictation";
const MAX_LINE: usize = 4097;
const START_TIMEOUT: Duration = Duration::from_secs(5);
const RECORD_TIMEOUT: Duration = Duration::from_secs(25);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
const DECODE_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    Idle,
    Starting,
    Listening,
    Decoding,
    NoSpeech,
    Unavailable,
}

pub(crate) enum Event {
    Ready,
    Decoding,
    Text(String),
    Failed,
}

pub(crate) struct Process {
    pub(crate) editor: TextEditor,
    pub(crate) session: ActiveSession,
    child: Child,
    pipe: ChildStdout,
    pending: Vec<u8>,
    pub(crate) deadline: Instant,
}

pub(crate) fn installed() -> bool {
    let directory = Path::new(MODEL);
    Path::new(HELPER).is_file()
        && [
            "config.json",
            "tokenizer.json",
            "model.gguf",
            "model-tr.gguf",
            "melfilters.bytes",
        ]
        .iter()
        .all(|name| directory.join(name).is_file())
}

impl Process {
    pub(crate) fn start(editor: TextEditor, locale: &str, seat: &str) -> io::Result<Self> {
        if !installed() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let session = ActiveSession::connect(seat)
            .filter(ActiveSession::active)
            .ok_or(io::ErrorKind::PermissionDenied)?;
        let mut child = Command::new(HELPER)
            .arg("--session")
            .arg(std::process::id().to_string())
            .arg(locale)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipe = child.stdout.take().expect("pipe requested");
        let process = Self {
            editor,
            session,
            child,
            pipe,
            pending: Vec::new(),
            deadline: Instant::now() + START_TIMEOUT,
        };
        let flags = fcntl_getfl(&process.pipe)?;
        fcntl_setfl(&process.pipe, flags | OFlags::NONBLOCK)?;
        Ok(process)
    }

    pub(crate) fn stop(&mut self) -> io::Result<()> {
        if let Some(mut control) = self.child.stdin.take() {
            control.write_all(b"S")?;
            self.deadline = Instant::now() + STOP_TIMEOUT;
        }
        Ok(())
    }

    pub(crate) fn events(&mut self) -> io::Result<Vec<Event>> {
        let mut bytes = [0; 512];
        let mut events = Vec::new();
        loop {
            match self.pipe.read(&mut bytes) {
                Ok(0) => {
                    if !events
                        .iter()
                        .any(|event| matches!(event, Event::Text(_) | Event::Failed))
                    {
                        events.push(Event::Failed);
                    }
                    break;
                }
                Ok(size) => {
                    self.pending.extend_from_slice(&bytes[..size]);
                    self.parse_lines(&mut events)?;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error),
            }
        }
        Ok(events)
    }

    fn parse_lines(&mut self, events: &mut Vec<Event>) -> io::Result<()> {
        while let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
            if end > MAX_LINE || events.len() >= 3 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let line = std::str::from_utf8(&self.pending[..end])
                .map_err(|_| io::ErrorKind::InvalidData)?;
            let event = match line {
                "R" => {
                    if self.child.stdin.is_some() {
                        self.deadline = Instant::now() + RECORD_TIMEOUT;
                    }
                    Event::Ready
                }
                "D" => {
                    self.deadline = Instant::now() + DECODE_TIMEOUT;
                    Event::Decoding
                }
                "E" => Event::Failed,
                text if text.starts_with('T') && !text.chars().any(char::is_control) => {
                    Event::Text(text[1..].to_owned())
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            };
            self.pending.drain(..=end);
            events.push(event);
        }
        if self.pending.len() > MAX_LINE {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

impl AsFd for Process {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.pipe.as_fd()
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
