// SPDX-License-Identifier: MIT
//! One request. Model input is passed on stdin and never appears in argv.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

const LAUNCHER: &str = "/usr/bin/uke-local-ai";
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

struct Task(Child);
impl Drop for Task {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        let group = -(self.0.id() as i32);
        unsafe {
            libc::kill(group, libc::SIGTERM);
        }
        for _ in 0..40 {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            sleep(Duration::from_millis(50));
        }
        unsafe {
            libc::kill(group, libc::SIGKILL);
        }
        let _ = self.0.wait();
    }
}

fn valid(args: &[String]) -> bool {
    let [device, model, context, cache, layers] = args else {
        return false;
    };
    matches!(device.as_str(), "--cpu" | "--vulkan")
        && Path::new(model).is_absolute()
        && model.to_ascii_lowercase().ends_with(".gguf")
        && matches!(context.as_str(), "512" | "1024" | "2048" | "4096" | "8192")
        && matches!(cache.as_str(), "f16" | "q8_0")
        && (layers == "auto"
            || (device == "--vulkan" && (layers == "all" || layers.parse::<u8>().is_ok())))
}

fn socket_name(runtime: &Path, line: &str) -> bool {
    let Some(relative) = line
        .strip_suffix('\n')
        .and_then(|s| Path::new(s).strip_prefix(runtime).ok())
    else {
        return false;
    };
    relative
        .to_str()
        .and_then(|path| path.strip_prefix("uke-ai."))
        .and_then(|s| s.strip_suffix("/api.sock"))
        .is_some_and(|name| name.len() == 8 && name.bytes().all(|b| b.is_ascii_alphanumeric()))
}

fn health(path: &Path) -> io::Result<bool> {
    let metadata = path.symlink_metadata()?;
    if !metadata.file_type().is_socket() || metadata.uid() != unsafe { libc::getuid() } {
        return Ok(false);
    }
    let mut stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut header = [0; 13];
    stream.read_exact(&mut header)?;
    Ok(&header == b"HTTP/1.1 200 " || &header == b"HTTP/1.0 200 ")
}

fn check(start: Instant, seconds: u64) -> io::Result<()> {
    if STOP.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(seconds) {
        return Err(io::Error::other("Local inference stopped or timed out"));
    }
    sleep(Duration::from_millis(100));
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if unsafe { libc::geteuid() } == 0 || !valid(&args) || !Path::new(&args[1]).is_file() {
        return Err(io::Error::other(
            "Select a GGUF file, a valid context and matching GPU settings",
        ));
    }
    let runtime =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?);
    if !runtime.is_absolute() || runtime.metadata()?.uid() != unsafe { libc::getuid() } {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut prompt = String::new();
    io::stdin().take(8193).read_to_string(&mut prompt)?;
    if prompt.len() > 8192 || prompt.trim().is_empty() || prompt.contains('\0') {
        return Err(io::Error::other("Enter a prompt of up to 8 KiB"));
    }
    unsafe {
        libc::signal(libc::SIGTERM, stop as *const () as usize);
        libc::signal(libc::SIGINT, stop as *const () as usize);
    }
    let mut cmd = Command::new(LAUNCHER);
    cmd.args([
        &args[0],
        &args[1],
        "--ctx-size",
        &args[2],
        "--kv-cache",
        &args[3],
    ]);
    if args[0] == "--vulkan" {
        cmd.args(["--gpu-layers", &args[4]]);
    }
    let start = Instant::now();
    let mut server = Task(
        cmd.process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    let pipe = server.0.stdout.take().unwrap();
    let line = spawn(move || {
        let mut location = String::new();
        BufReader::new(pipe.take(513)).read_line(&mut location)?;
        Ok::<_, io::Error>(location)
    });
    while !line.is_finished() {
        check(start, 60)?;
    }
    let line = line.join().map_err(|_| io::ErrorKind::UnexpectedEof)??;
    if line.len() > 512 || !socket_name(&runtime, &line) {
        return Err(io::Error::other(
            "Check the local model and llama-server installation",
        ));
    }
    let path = Path::new(line.trim_end());
    while !health(path).unwrap_or(false) {
        if server.0.try_wait()?.is_some() {
            return Err(io::Error::other("Model failed to load"));
        }
        check(start, 60)?;
    }
    let loaded = start.elapsed();
    let generation = Instant::now();
    let mut chat = Task(
        Command::new(LAUNCHER)
            .arg("chat")
            .arg(path)
            .arg("--stream")
            .process_group(0)
            .stdin(Stdio::piped())
            .spawn()?,
    );
    chat.0.stdin.take().unwrap().write_all(prompt.as_bytes())?;
    loop {
        if let Some(result) = chat.0.try_wait()? {
            if !result.success() {
                return Err(io::Error::other(
                    "The local model did not complete the request",
                ));
            }
            println!(
                "\nLoad {} ms · response {} ms",
                loaded.as_millis(),
                generation.elapsed().as_millis()
            );
            return Ok(());
        }
        check(generation, 125)?;
    }
}
#[test]
fn private_model_request() {
    let mut args = ["--cpu", "/home/example/test.gguf", "1024", "f16", "auto"].map(String::from);
    assert!(valid(&args));
    args[4] = "all".into();
    assert!(!valid(&args));
    args[0] = "--vulkan".into();
    assert!(valid(&args));
    let runtime = Path::new("/run/user/1000");
    assert!(socket_name(
        runtime,
        "/run/user/1000/uke-ai.ab34CD56/api.sock\n"
    ));
    assert!(!socket_name(
        runtime,
        "/run/user/1001/uke-ai.ab34CD56/api.sock\n"
    ));
    assert!(!socket_name(
        runtime,
        "/run/user/1000/uke-ai.ab34CD56/../api.sock\n"
    ));
}
