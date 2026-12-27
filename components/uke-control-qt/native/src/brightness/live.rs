// SPDX-License-Identifier: MIT
use super::{bus_call, discover, owner, profile, Connection, DBusProxy, OwnedVariant, DISPLAY, PATH, PROPERTIES};
use crate::setting_actions::{Launch, Outcome};
use crate::task_io::{capture, OutputLimit};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::Duration;
use tokio::process::Command;
use tokio::time::{sleep, timeout};

async fn ambient_lux() -> Option<f64> {
    // KWin already claims the fused light sensor. Do not start another stream.
    let bus = Connection::system().await.ok()?;
    let sensor = "net.hadess.SensorProxy";
    let message = bus.call_method(Some(sensor), "/net/hadess/SensorProxy", Some(PROPERTIES),
                                  "GetAll", &(sensor,)).await.ok()?;
    let values = message.body().deserialize::<HashMap<String, OwnedVariant>>().ok()?;
    if !bool::try_from(values.get("HasAmbientLight")?).ok()?
        || <&str>::try_from(values.get("LightLevelUnit")?).ok()? != "lux" {
        return None;
    }
    f64::try_from(values.get("LightLevel")?).ok()
}

async fn status(args: &[&str]) -> Option<Value> {
    let mut command = Command::new("/usr/bin/ukectl");
    command.args(args);
    let reply = capture(command, OutputLimit::Reject(65536)).await.ok()?;
    if reply.code != 0 || !reply.normal_exit { return None; }
    serde_json::from_slice(&reply.data).ok()
}

// Use the same lock as ukectl so a CLI import or restore cannot race a
// slider change. Only retire a validated legacy slider request on success.
fn lock_queue() -> Option<(fs::File, PathBuf)> {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    let dir = config.join("uke-control");
    let uid = unsafe { libc::geteuid() };
    if !dir.is_absolute() || uid == 0 { return None; }
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let info = dir.symlink_metadata().ok()?;
    if !info.is_dir() || info.uid() != uid || info.mode() & 0o022 != 0 { return None; }
    let file = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dir.join("brightness-curve.lock")).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.uid() != uid || info.nlink() != 1 || info.mode() & 0o777 != 0o600 {
        return None;
    }
    file.try_lock().ok()?;
    Some((file, dir.join("brightness-curve-request.json")))
}

fn slider_pending(state: &Value) -> Option<bool> {
    if state["schema"] != "org.uke.control.brightness-curve.v1" { return None; }
    match (state["pending"].as_bool()?, state["pending_mode"].as_str()) {
        (false, _) => Some(false),
        (true, Some("dim" | "normal" | "bright")) => Some(true),
        _ => None,
    }
}

fn native_panel() -> Option<()> {
    let board = fs::read("/proc/device-tree/compatible").ok()?;
    if !board.split(|&b| b == 0).any(|name| name == b"xiaomi,uke") { return None; }
    let mut matching = 0;
    for entry in fs::read_dir("/sys/class/backlight").ok()? {
        if fs::read_to_string(entry.ok()?.path().join("max_brightness")).ok()?.trim() == "2047" {
            matching += 1;
        }
    }
    (matching == 1).then_some(())
}

async fn apply(mode: u32) -> Option<()> {
    native_panel()?;
    let (_lock, pending) = lock_queue()?;
    let retire = slider_pending(&status(&["desktop", "brightness-curve", "status"]).await?)?;
    let desktop = status(&["--json", "desktop", "plasma"]).await?;
    if desktop["schema"] != "org.uke.control.plasma.v1" || desktop["output"] != "DSI-1"
        || desktop["automatic_brightness"] != true { return None; }
    let bus = Connection::session().await.ok()?;
    let proxy = DBusProxy::new(&bus).await.ok()?;
    let provider = owner(&proxy).await?;
    let panel = discover(&bus, &provider).await?;
    let value = profile::target(mode, ambient_lux().await?, panel.maximum)?;
    if owner(&proxy).await? != provider { return None; }
    // PowerDevil forwards this user adjustment to KWin. Keep auto enabled
    // and let the compositor learn and persist it in its own active curve.
    if panel.value != value {
        let path = format!("{PATH}/{}", panel.name);
        bus_call(&bus, &provider, &path, DISPLAY, "SetBrightness", &(value, 0u32)).await?;
    }
    for delay in [0, 60, 150, 300] {
        if delay != 0 { sleep(Duration::from_millis(delay)).await; }
        let current = discover(&bus, &provider).await?;
        if current.name != panel.name || current.maximum != panel.maximum { return None; }
        if current.value.abs_diff(value) <= 1 && owner(&proxy).await? == provider {
            if retire { fs::remove_file(pending).ok()?; }
            return Some(());
        }
    }
    None
}

#[no_mangle]
pub extern "C" fn uke_qt_brightness_profile_start(mode: u32) -> Launch {
    if mode > 2 { return Launch::refused(); }
    Launch::start("uke-live-profile", async move {
        match timeout(Duration::from_secs(6), apply(mode)).await {
            Ok(Some(())) => Outcome::Confirmed,
            _ => Outcome::Failed,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_validated_slider_requests_may_be_retired() {
        let mut state = json!({"schema":"org.uke.control.brightness-curve.v1","pending":true,"pending_mode":null});
        assert_eq!(slider_pending(&state), None);
        state["pending_mode"] = json!("restore");
        assert_eq!(slider_pending(&state), None);
        state["pending_mode"] = json!("bright");
        assert_eq!(slider_pending(&state), Some(true));
        state["pending"] = json!(false);
        assert_eq!(slider_pending(&state), Some(false));
        assert_eq!(slider_pending(&Value::Null), None);
    }
}
