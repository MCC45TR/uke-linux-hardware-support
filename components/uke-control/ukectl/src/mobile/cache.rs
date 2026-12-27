// SPDX-License-Identifier: MIT
use super::{psi, read};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};

fn query(cmd: &mut Command) -> Option<String> {
    let (status, data) =
        crate::process::capture_stdout_quiet(cmd, Duration::from_secs(2), 65536).ok()?;
    if !status.success() {
        return None;
    }
    String::from_utf8(data).ok()
}

pub(super) fn inhibitors() -> Option<Vec<Value>> {
    let text = query(Command::new("/usr/bin/systemd-inhibit").args(["--list", "--json=short"]))?;
    let rows: Vec<Value> = serde_json::from_str(&text).ok()?;
    Some(
        rows.iter()
            .filter(|r| {
                r["what"].as_str().is_some_and(|what| {
                    what.split(':')
                        .any(|v| matches!(v, "sleep" | "idle" | "handle-lid-switch"))
                })
            })
            .map(|r| json!({"who":r["who"],"what":r["what"],"mode":r["mode"]}))
            .collect(),
    )
}

fn group_path(raw: &str, id: u32) -> Option<PathBuf> {
    let path = Path::new(raw.trim().strip_prefix('/')?);
    if !path.components().all(|c| matches!(c, Component::Normal(_)))
        || path.file_name()?.to_str()? != format!("uke-mobile-cached-{id}.scope")
    {
        return None;
    }
    Some(Path::new("/sys/fs/cgroup").join(path))
}

fn stat(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(' ')?;
        if name != key {
            return None;
        }
        value.trim().parse().ok()
    })
}

fn budget(statistics: &str, request: u64) -> Option<u64> {
    let refault = stat(statistics, "workingset_refault_anon")?
        .checked_add(stat(statistics, "workingset_refault_file")?)?;
    let evicted = stat(statistics, "pgsteal")?;
    // Protect the working set when at least one page in eight comes back.
    if refault > 0 && refault.saturating_mul(8) >= evicted {
        return None;
    }
    let cold = stat(statistics, "inactive_file")?;
    Some(request.min(cold / 4)).filter(|n| *n >= 4096)
}

pub(super) fn trim(id: u32, mib: u32) -> Result<Value, String> {
    let unit = format!("uke-mobile-cached-{id}.scope");
    let path = query(Command::new("/usr/bin/systemctl").args([
        "--user",
        "show",
        "-P",
        "ControlGroup",
        &unit,
    ]))
    .and_then(|s| group_path(&s, id))
    .ok_or("No matching cached scope")?;
    let mut handle = fs::OpenOptions::new()
        .write(true)
        .open(path.join("memory.reclaim"))
        .map_err(|e| e.to_string())?;
    let before = read(path.join("memory.stat")).ok_or("No cgroup memory statistics")?;
    if !psi("io").is_some_and(|n| n < 2.0) {
        return Err("Storage is busy or IO pressure is unavailable".into());
    }
    let target = budget(&before, u64::from(mib) << 20)
        .ok_or("Insufficient inactive file cache or elevated refaults")?;
    let request = format!("{target} swappiness=0");
    // A partial reclaim returns EAGAIN. Never spin or increase the target.
    let partial = match handle.write(request.as_bytes()) {
        Ok(n) if n == request.len() => false,
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => true,
        Ok(_) => return Err("Short reclaim write".into()),
        Err(e) => return Err(e.to_string()),
    };
    let after = read(path.join("memory.stat")).unwrap_or_default();
    Ok(
        json!({"target_bytes":target,"partial":partial,"inactive_file_before":stat(&before,"inactive_file"),"inactive_file_after":stat(&after,"inactive_file")}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_must_match_exactly() {
        assert!(group_path("/user.slice/app.slice/uke-mobile-cached-31.scope\n", 31).is_some());
        for s in [
            "/../uke-mobile-cached-31.scope",
            "/user.slice",
            "/uke-mobile-cached-32.scope",
            "//uke-mobile-cached-31.scope",
        ] {
            assert!(group_path(s, 31).is_none());
        }
    }
    #[test]
    fn reduce_or_refuse_cache_pressure() {
        let s =
            "inactive_file 65536\npgsteal 32\nworkingset_refault_anon 0\nworkingset_refault_file 3";
        assert_eq!(budget(s, u64::MAX), Some(16384));
        assert_eq!(budget(s, 8192), Some(8192));
        assert_eq!(budget(&s.replace("file 3", "file 4"), 8192), None);
        assert_eq!(budget("", 8192), None);
    }
}
