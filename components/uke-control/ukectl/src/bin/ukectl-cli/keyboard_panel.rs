// SPDX-License-Identifier: MIT
use serde_json::json;
use std::{env, ffi::OsString, fs, io, path::PathBuf};

pub(super) fn command(args: &[OsString]) -> io::Result<u8> {
    let json = args.iter().any(|s| s == "--json");
    let words: Vec<_> = args
        .iter()
        .filter(|s| *s != "--json")
        .map(|s| s.to_str().unwrap_or(""))
        .collect();
    let usage = "ukectl display keyboard-panel [status|auto|off] [--json]";
    if matches!(words.as_slice(), ["--help" | "-h"]) {
        println!("{usage}");
        return Ok(0);
    }
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::other("No user configuration path"))?;
    let flag = config.join("uke-keyboard-panel");
    match words.as_slice() {
        [] | ["status"] => (),
        ["auto" | "off"] => {
            if unsafe { libc::geteuid() } == 0 {
                return Err(io::Error::other("Run as the Plasma session user"));
            }
            fs::create_dir_all(config)?;
            let tmp = flag.with_extension(format!("{}.tmp", std::process::id()));
            use io::Write;
            fs::File::create_new(&tmp)?.write_all(words[0].as_bytes())?;
            fs::rename(tmp, &flag)?;
        }
        _ => return Err(io::Error::other(usage)),
    }
    let policy = if fs::read(&flag).is_ok_and(|s| s == b"auto") {
        "auto"
    } else {
        "off"
    };
    let role = fs::read_to_string("/sys/class/misc/uke-keyboard-panel/role")
        .unwrap_or_else(|_| "unavailable".into());
    let role = role.trim();
    if json {
        println!("{}", json!({"policy":policy,"kernel_role":role}));
    } else {
        println!("Keyboard panel policy {policy}, kernel role {role}");
    }
    Ok(0)
}
