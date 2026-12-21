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
const USAGE: &str = "Usage: uke-htp --check | cli [OPTIONS] | server [OPTIONS] | -- PROGRAM [ARGS]";
fn llama(mode: &str, runtime: PathBuf, model: PathBuf) -> Result<Command> {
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
    if !model.is_file() || fs::File::open(&model)?.metadata()?.len() == 0 {
        return Err("Set UKE_MODEL to a readable GGUF model".into());
    }
    let mut cmd = Command::new(exe);
    cmd.arg("-m")
        .arg(model)
        .args([
            "--device", "HTP0", "-ngl", "99", "-t", "8", "-b", "256", "-ub", "64", "-fa", "on",
        ])
        .env("LD_LIBRARY_PATH", runtime.join("lib"))
        .env("ADSP_LIBRARY_PATH", format!("{DIR};{DIR}/cdsp;{rt}/lib"))
        .env("GGML_HEXAGON_FA_SELECT", "1")
        .env("GGML_HEXAGON_MM_SELECT", "3");
    Ok(cmd)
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
        Some(mode @ ("cli" | "server")) => {
            let home = PathBuf::from(env::var_os("HOME").ok_or("missing home directory")?);
            let rt = env::var_os("UKE_LLAMA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("npu-runtime/llama-b13548"));
            let model = env::var_os("UKE_MODEL")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join("Models/Qwen3-1.7B-Q4_0.gguf"));
            Some(llama(mode, rt, model)?)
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
