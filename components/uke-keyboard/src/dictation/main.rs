mod decode;
mod mel;

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant};

use libpulse::def::BufferAttr;
use libpulse::sample::{Format, Spec};
use libpulse::stream::Direction;
use libpulse_simple::Simple;
use rustix::process::{Signal, getppid, set_parent_process_death_signal};

use crate::decode::{Error, MAX_SAMPLES, SAMPLE_RATE};

const SYSTEM_MODEL: &str = match option_env!("UKE_DICTATION_MODEL_DIR") {
    Some(directory) => directory,
    None => "/usr/share/uke-plasma-keyboard-rs/dictation",
};
const FRAME: usize = SAMPLE_RATE / 50;
const RECORD_TIMEOUT: Duration = Duration::from_secs(23);
const STOP_TIMEOUT: Duration = Duration::from_millis(800);

enum Event {
    Ready,
    Stop,
    Abort,
    Done(Result<Vec<i16>, Error>),
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
    let _ = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build_global();
    let result = match arguments.as_slice() {
        [mode, directory, language] if mode == "--decode-pcm" => {
            decode_pcm(Path::new(directory), language.to_str().unwrap_or_default())
        }
        [mode, parent, language] if mode == "--session" => {
            let result = attach_parent(parent.to_str().unwrap_or_default())
                .and_then(|()| session(language.to_str().unwrap_or_default()));
            if result.is_err() {
                let _ = emit("E");
            }
            result
        }
        _ => Err("expected --session PARENT LOCALE or --decode-pcm MODEL_DIRECTORY LOCALE".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Uke Keyboard Dictation: {error}");
            ExitCode::FAILURE
        }
    }
}

fn attach_parent(parent: &str) -> Result<(), Error> {
    let pid = parent.parse::<i32>()?;
    let matches_parent = || getppid().is_some_and(|parent| parent.as_raw_nonzero().get() == pid);
    if pid <= 1 || !matches_parent() {
        return Err("invalid dictation parent process".into());
    }
    set_parent_process_death_signal(Some(Signal::TERM))?;
    if !matches_parent() {
        return Err("dictation parent process exited".into());
    }
    Ok(())
}

fn decode_pcm(directory: &Path, language: &str) -> Result<(), Error> {
    let mut bytes = Vec::new();
    io::stdin()
        .take((MAX_SAMPLES * 2 + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SAMPLES * 2 || bytes.len() % 2 != 0 {
        return Err("expected bounded 16 kHz signed 16-bit mono PCM".into());
    }
    let samples: Vec<_> = pcm_samples(&bytes).collect();
    if let Some(text) = decode::transcribe(directory, language, &samples)? {
        emit(&text)?;
    }
    Ok(())
}

fn session(language: &str) -> Result<(), Error> {
    let (events, receiver) = mpsc::channel();
    let recording = Arc::new(AtomicBool::new(true));
    let microphone = Arc::clone(&recording);
    let microphone_events = events.clone();
    std::thread::Builder::new()
        .name("microphone".into())
        .spawn(move || {
            let samples = record(&microphone, &microphone_events);
            let _ = microphone_events.send(Event::Done(samples));
        })?;
    std::thread::Builder::new()
        .name("dictation-control".into())
        .spawn(move || {
            let mut command = [0];
            let event = if io::stdin().read_exact(&mut command).is_ok() && command == [b'S'] {
                Event::Stop
            } else {
                Event::Abort
            };
            let _ = events.send(event);
        })?;
    let mut deadline = Instant::now() + RECORD_TIMEOUT;
    let samples = loop {
        let event = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
        match event {
            Event::Ready => emit("R")?,
            Event::Stop => {
                recording.store(false, Ordering::Release);
                deadline = Instant::now() + STOP_TIMEOUT;
            }
            Event::Abort => {
                recording.store(false, Ordering::Release);
                return Ok(());
            }
            Event::Done(result) => break result?,
        }
    };
    emit("D")?;
    let text = decode::transcribe(Path::new(SYSTEM_MODEL), language, &samples)?;
    emit(&format!("T{}", text.as_deref().unwrap_or_default()))?;
    Ok(())
}

fn record(recording: &AtomicBool, events: &Sender<Event>) -> Result<Vec<i16>, Error> {
    let spec = Spec {
        format: Format::S16le,
        channels: 1,
        rate: SAMPLE_RATE as u32,
    };
    let attributes = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: (FRAME * 2) as u32,
    };
    let source = Simple::new(
        None,
        "Uke Keyboard Dictation",
        Direction::Record,
        None,
        "Dictation microphone",
        &spec,
        None,
        Some(&attributes),
    )?;
    events.send(Event::Ready)?;
    let mut samples = Vec::with_capacity(SAMPLE_RATE * 4);
    let mut frame = [0; FRAME * 2];
    while recording.load(Ordering::Acquire) && samples.len() < MAX_SAMPLES {
        source.read(&mut frame)?;
        samples.extend(pcm_samples(&frame));
    }
    Ok(samples)
}

fn pcm_samples(input: &[u8]) -> impl Iterator<Item = i16> + '_ {
    input
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
}

fn emit(line: &str) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{line}")?;
    output.flush()
}
