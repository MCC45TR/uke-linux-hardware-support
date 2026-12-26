// SPDX-License-Identifier: MIT
// All application paths, libraries and arguments stay in the caller's process.
use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DIR: &str = "/run/uke-htp";
const USAGE: &str =
    "Usage: uke-htp --check | cli [OPTIONS] | server [OPTIONS] | label IMAGE | -- PROGRAM [ARGS]";
#[path = "../sha256.rs"]
mod sha256;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;

fn absolute_file(path: &Path) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    if !path.is_file() {
        return Err("Expected a regular file".into());
    }
    Ok(path)
}

fn matrix(mode: Option<&str>) -> Result<&'static str> {
    match mode {
        None | Some("auto") => Ok("3"),
        Some("hvx") => Ok("1"),
        _ => Err("Use UKE_HTP_MATH=auto or hvx".into()),
    }
}

fn runtime_command(runtime: &Path, mode: &str, mm: &str) -> Result<Command> {
    let rt = runtime.to_str().ok_or("invalid runtime path")?;
    let exe = runtime.join(format!("bin/llama-{mode}"));
    if !runtime.is_absolute()
        || rt.contains([':', ';'])
        || !exe.is_file()
        || exe.metadata()?.mode() & 0o111 == 0
        || !runtime.join("lib/libggml-htp-v73.so").is_file()
    {
        return Err("Set UKE_LLAMA_DIR to a llama.cpp runtime with the Hexagon v73 backend".into());
    }
    // FastRPC 1.0.10 uses a separate, compiled search list for the shell.
    // Only change the managed llama child. Other clients own their cwd.
    let mut cmd = if mode == "mtmd-cli" {
        let mut timeout = Command::new("/usr/bin/timeout");
        timeout.args(["-k", "5", "90"]).arg(exe);
        timeout
    } else {
        Command::new(exe)
    };
    cmd.current_dir(format!("{DIR}/cdsp"))
        .env_remove("DSP_LIBRARY_PATH")
        .env("LD_LIBRARY_PATH", runtime.join("lib"))
        .env("ADSP_LIBRARY_PATH", format!("{DIR};{DIR}/cdsp;{rt}/lib"))
        .env("GGML_HEXAGON_FA_SELECT", "1")
        .env("GGML_HEXAGON_MM_SELECT", mm);
    Ok(cmd)
}

fn llama(mode: &str, runtime: PathBuf, model: PathBuf) -> Result<Command> {
    let model = absolute_file(&model)?;
    if fs::File::open(&model)?.metadata()?.len() == 0 {
        return Err("Set UKE_MODEL to a readable GGUF model".into());
    }
    let selection = env::var("UKE_HTP_MATH").ok();
    let mut cmd = runtime_command(&runtime, mode, matrix(selection.as_deref())?)?;
    cmd.arg("-m").arg(model).args([
        "--device", "HTP0", "-ngl", "99", "-t", "8", "-b", "256", "-ub", "64", "-fa", "on",
    ]);
    Ok(cmd)
}

fn verify_weights(path: &Path, bytes: u64, digest: &str) -> Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() != bytes {
        return Err("Wrong Granite Docling Q8_0 file size".into());
    }
    let mut buf = [0; 65536];
    let mut hash = sha256::Hash::new()?;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n])?;
    }
    if hash.finish()? != digest {
        return Err("Wrong Granite Docling Q8_0 file digest".into());
    }
    Ok(())
}

fn label_command(runtime: &Path, dir: &Path, image: &Path) -> Result<Command> {
    let image = absolute_file(image)?;
    if fs::File::open(&image)?.metadata()?.len() == 0 {
        return Err("Expected a nonempty local image".into());
    }
    let dir = dir.canonicalize()?;
    let model = dir.join("granite-docling-258M-Q8_0.gguf");
    let proj = dir.join("mmproj-granite-docling-258M-Q8_0.gguf");
    let mut cmd = runtime_command(runtime, "mtmd-cli", "1")?;
    verify_weights(
        &model,
        177918144,
        "b687245c212b59da938e411e2d4485596cbaeed1ae52706582ac38ed6a970f76",
    )?;
    verify_weights(
        &proj,
        103769792,
        "3d440e65a91e640dc0a53897ad7897700c39324802aaff2072232b6f21d0cadb",
    )?;
    for (key, _) in env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"LLAMA_ARG_") {
            cmd.env_remove(key);
        }
    }
    cmd.env("LC_ALL", "C")
        .args(["--device", "HTP0", "-ngl", "99", "--no-mmproj-offload"])
        .arg("-m")
        .arg(model)
        .arg("--mmproj")
        .arg(proj)
        .arg("--image")
        .arg(image)
        .args([
            "-p",
            "Convert this page to docling.",
            "--fit",
            "off",
            "--temp",
            "0",
            "-n",
            "48",
            "--image-max-tokens",
            "128",
            "--no-warmup",
            "-c",
            "1024",
            "-t",
            "6",
            "-b",
            "256",
            "-ub",
            "64",
            "-fa",
            "on",
            "-lv",
            "4",
        ])
        .stdin(Stdio::null());
    Ok(cmd)
}

// The single-label model may repeat a heading. Accept one complete element.
fn first_label(output: &str) -> Option<&str> {
    let body = output.trim_start().strip_prefix("<doctag>")?.trim_start();
    let (tag, mut rest) = body.strip_prefix('<')?.split_once('>')?;
    if tag != "text"
        && !matches!(
            tag.strip_prefix("section_header_level_"),
            Some("1" | "2" | "3" | "4" | "5" | "6")
        )
    {
        return None;
    }
    for _ in 0..4 {
        let (loc, next) = rest.strip_prefix("<loc_")?.split_once('>')?;
        if loc.is_empty() || !loc.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        rest = next;
    }
    let (value, end) = rest.split_once('<')?;
    if !end.starts_with(&format!("/{tag}>"))
        || value.trim().is_empty()
        || value.contains('>')
        || value.chars().any(char::is_control)
    {
        return None;
    }
    Some(value.trim())
}

fn label_backend(log: &str) -> bool {
    let mut sessions = log
        .lines()
        .filter(|l| l.contains(" new session : session-id "));
    let mut layers = log
        .lines()
        .filter(|l| l.contains("offloaded ") && l.contains(" layers to GPU"));
    sessions.next().is_some_and(|l| {
        l.contains("HTP0 new session : ")
            && (l.contains(" domain-id 100000 ") || l.contains(" domain-id 3 "))
    }) && sessions.next().is_none()
        && layers
            .next()
            .is_some_and(|l| l.trim_end().ends_with("offloaded 31/31 layers to GPU"))
        && layers.next().is_none()
        && log.contains("mtmd_backends: using CPU backend")
        && !log.contains("failed to query HTP version")
        && !log.contains("FastRPC capability query failed")
}

fn read_label(cmd: &mut Command) -> Result<()> {
    let result = cmd.output()?;
    if !result.status.success() || !label_backend(&String::from_utf8_lossy(&result.stderr)) {
        return Err("Cannot confirm HTP0 label inference with CPU vision".into());
    }
    let text = std::str::from_utf8(&result.stdout)?;
    println!("{}", first_label(text).ok_or("No complete label returned")?);
    Ok(())
}

fn endpoint(device: &str, sysfs: &str) -> bool {
    let Ok(fd) = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(device)
    else {
        return false;
    };
    let Ok(info) = fd.metadata() else {
        return false;
    };
    let number = info.rdev();
    info.file_type().is_char_device()
        && fs::read_to_string(sysfs)
            .is_ok_and(|s| s.trim() == format!("{}:{}", libc::major(number), libc::minor(number)))
}

fn ready() -> bool {
    let Ok(meta) = fs::symlink_metadata(format!("{DIR}/cdsp/fastrpc_shell_unsigned_3")) else {
        return false;
    };
    meta.is_file()
        && meta.uid() == 0
        && meta.mode() & 0o022 == 0
        && meta.len() == 1_306_416
        && endpoint("/dev/dma_heap/system", "/sys/class/dma_heap/system/dev")
        && endpoint("/dev/fastrpc-cdsp", "/sys/class/misc/fastrpc-cdsp/dev")
}

fn main() -> Result<()> {
    // These getters have no pointer arguments.
    if unsafe { libc::getuid() == 0 || libc::getuid() != libc::geteuid() } {
        return Err("Run as the regular desktop user".into());
    }
    let mut args = env::args_os().skip(1);
    let mode = args.next().ok_or(USAGE)?;
    let command = match mode.to_str() {
        Some("--help" | "-h") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("--check") if args.len() == 0 => None,
        Some(mode @ ("cli" | "server" | "label")) => {
            let home = PathBuf::from(env::var_os("HOME").ok_or("missing home directory")?);
            let rt = env::var_os("UKE_LLAMA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("npu-runtime/llama-b13548"));
            if mode == "label" {
                let image = PathBuf::from(args.next().ok_or(USAGE)?);
                if args.len() != 0 {
                    return Err(USAGE.into());
                }
                let dir = env::var_os("UKE_OCR_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join("Models"));
                Some(label_command(&rt, &dir, &image)?)
            } else {
                let model = env::var_os("UKE_MODEL")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join("Models/Qwen3-1.7B-Q4_0.gguf"));
                Some(llama(mode, rt, model)?)
            }
        }
        Some("--") => {
            let prog = args.next().ok_or(USAGE)?;
            if !PathBuf::from(&prog).is_absolute() || !PathBuf::from(&prog).is_file() {
                return Err("Use an absolute application path".into());
            }
            let mut cmd = Command::new(prog);
            let mut paths = OsString::from(format!("{DIR};{DIR}/cdsp"));
            if let Some(extra) = env::var_os("ADSP_LIBRARY_PATH") {
                paths.push(";");
                paths.push(extra);
            }
            cmd.env("ADSP_LIBRARY_PATH", paths);
            Some(cmd)
        }
        _ => return Err(USAGE.into()),
    };
    if !Command::new("/usr/bin/systemctl")
        .args(["--no-ask-password", "start", "uke-htp-prepare.service"])
        .status()?
        .success()
    {
        return Err(
            "CDSP preparation failed. Check the local session and uke-htp-prepare.service".into(),
        );
    }
    for _ in 0..20 {
        if ready() {
            if let Some(mut cmd) = command {
                if mode == "label" {
                    return read_label(&mut cmd);
                }
                return Err(cmd.args(args).exec().into());
            }
            println!("FastRPC and DMA heap are accessible. Inference has not been tested.");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("The non-secure CDSP or system DMA heap is unavailable to this session".into())
}

#[cfg(test)]
#[path = "../../packaging/htp/launcher.rs"]
mod tests;
