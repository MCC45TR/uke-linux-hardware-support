// SPDX-License-Identifier: MIT

use crate::{login, process};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub(super) const SOURCE: &str = "org.kde.KWin.supportInformation";
const REPLY_LIMIT: usize = 64 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(3);

pub(super) fn snapshot(remaining: Duration) -> Value {
    let Some((session, uid)) = login::active_wayland_seat_user() else {
        return unavailable("no_active_local_wayland_user");
    };
    let result = query(Path::new("/run/user").join(uid.to_string()).as_path(), uid, remaining);
    if login::active_wayland_seat_user() != Some((session, uid)) {
        return unavailable("graphical_session_changed");
    }
    result
}

fn unavailable(reason: &str) -> Value {
    json!({"source": SOURCE, "available": false, "reason": reason})
}

fn query(runtime: &Path, uid: libc::uid_t, remaining: Duration) -> Value {
    let caller = unsafe { libc::geteuid() };
    if uid == 0 || (caller != 0 && caller != uid) {
        return unavailable("graphical_user_mismatch");
    }
    if remaining.is_zero() {
        return unavailable("report_time_budget");
    }
    let Ok(directory) = fs::symlink_metadata(runtime) else {
        return unavailable("user_bus_unavailable");
    };
    let socket = runtime.join("bus");
    if !directory.is_dir() || directory.uid() != uid || directory.mode() & 0o077 != 0
        || !fs::symlink_metadata(&socket).is_ok_and(|info| info.file_type().is_socket() && info.uid() == uid)
    {
        return unavailable("user_bus_unavailable");
    }

    let mut bus = Command::new("/usr/bin/busctl");
    bus.env_clear().current_dir("/").arg(format!("--address=unix:path={}", socket.display())).args([
        "--json=short", "--no-pager", "--auto-start=no", "--allow-interactive-authorization=no",
        "--timeout=2s", "call", "org.kde.KWin", "/KWin", "org.kde.KWin", "supportInformation",
    ]);
    if caller == 0 {
        if directory.gid() == 0 { return unavailable("graphical_user_mismatch"); }
        // On Linux Command drops supplementary groups when it sets a child UID.
        bus.uid(uid).gid(directory.gid());
    }
    let Ok((status, body)) = process::capture_stdout_quiet(&mut bus, remaining.min(TIME_LIMIT), REPLY_LIMIT) else {
        return unavailable("kwin_query_failed_or_bounded");
    };
    if !status.success() { return unavailable("kwin_unavailable"); }
    normalize_reply(&body).unwrap_or_else(|| unavailable("unexpected_kwin_reply"))
}

fn section<'a>(body: &'a str, heading: &str) -> Option<&'a str> {
    let title = format!("\n{heading}\n{}\n", "=".repeat(heading.len()));
    let (_, rest) = body.split_once(&title)?;
    Some(rest.split("\n\n").next()?)
}

fn field<'a>(section: &'a str, prefix: &str) -> Option<&'a str> {
    let mut fields = section.lines().filter_map(|line| line.strip_prefix(prefix));
    let value = fields.next()?;
    fields.next().is_none().then_some(value)
}

pub(super) fn version(value: &str) -> Option<&str> {
    let parts: Vec<_> = value.split('.').take(4).collect();
    ((2..=3).contains(&parts.len()) && parts.iter().all(|part| {
        !part.is_empty() && part.len() <= 3 && part.bytes().all(|byte| byte.is_ascii_digit())
    })).then_some(value)
}

pub(super) const DRIVERS: &[(&str, &str, Option<bool>)] = &[
    ("Software rasterizer", "swrast", Some(true)),
    ("softpipe", "softpipe", Some(true)),
    ("LLVMpipe", "llvmpipe", Some(true)),
    ("Qualcomm", "qualcomm", Some(false)),
    ("Intel", "intel", Some(false)),
    ("RadeonSI", "radeonsi", Some(false)),
    ("NVIDIA", "nvidia", Some(false)),
    ("Nouveau", "nouveau", Some(false)),
    ("Panfrost", "panfrost", Some(false)),
    ("Mali (Lima)", "lima", Some(false)),
    ("Virgl (virtio-gpu, Qemu/KVM guest)", "virgl", None),
    ("VMware (SVGA3D)", "vmware", None),
];

fn driver(value: &str) -> Option<(&'static str, Option<bool>)> {
    DRIVERS.iter().find(|(name, _, _)| *name == value).map(|&(_, id, software)| (id, software))
}

fn normalize_reply(body: &[u8]) -> Option<Value> {
    let reply: Value = serde_json::from_slice(body).ok()?;
    if reply["type"] != "s" { return None; }
    let [text] = reply["data"].as_array()?.as_slice() else { return None };
    let text = text.as_str()?;
    let version_section = section(text, "Version")?;
    let compositor = section(text, "Compositing")?;
    let kwin_version = version(field(version_section, "KWin version: ")?)?;
    let active = match compositor.lines().next()? {
        "Compositing is active" => true,
        "Compositing is not active" => false,
        _ => return None,
    };
    let compositing_type = field(compositor, "Compositing Type: ").and_then(|value| match value {
        "OpenGL ES" | "OpenGL ES 2.0" => Some("opengles"),
        "OpenGL" => Some("opengl"),
        "QPainter" => Some("qpainter"),
        _ => None,
    });
    let egl = (field(compositor, "OpenGL platform interface: ") == Some("EGL")).then_some("egl");
    let opengl_version = field(compositor, "OpenGL version: ").and_then(version);
    let mesa_version = field(compositor, "Mesa version: ").and_then(version);
    let (driver, software) = field(compositor, "Driver: ").and_then(driver).map_or((None, None), |(id, sw)| (Some(id), sw));
    Some(json!({"source": SOURCE, "available": true, "kwin_version": kwin_version,
        "compositing_active": active, "compositing_type": compositing_type, "platform_interface": egl,
        "opengl_version": opengl_version, "mesa_version": mesa_version, "driver": driver,
        "software_rendering": software}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &str = "\nVersion\n=======\nKWin version: 6.8.3\n\n";

    #[test]
    fn normalizes_running_stack_and_omits_private_support_text() {
        let raw = format!("{VERSION}Outputs\n=======\nDriver: Intel\nDisplay: private serial\n\n\
            Compositing\n===========\nCompositing is active\nCompositing Type: OpenGL ES\n\
            OpenGL renderer string: LLVMpipe /home/private\nDriver: LLVMpipe\nOpenGL platform interface: EGL\n\
            OpenGL version string: OpenGL ES 3.2 Mesa 26.3.1 /home/private\n\
            OpenGL version: 3.2\nMesa version: 26.3.1\n\nLoaded Effects:\nprivate effect\n");
        let body = serde_json::to_vec(&json!({"type": "s", "data": [raw]})).unwrap();
        assert_eq!(normalize_reply(&body).unwrap(), json!({"source": SOURCE, "available": true,
            "kwin_version": "6.8.3", "compositing_active": true, "compositing_type": "opengles",
            "platform_interface": "egl", "opengl_version": "3.2", "mesa_version": "26.3.1",
            "driver": "llvmpipe", "software_rendering": true}));
    }

    #[test]
    fn reports_unknown_missing_or_inactive_fields_without_guessing() {
        let body = |text: String| serde_json::to_vec(&json!({"type": "s", "data": [text]})).unwrap();
        let inactive = normalize_reply(&body(format!("{VERSION}Compositing\n===========\nCompositing is not active\n"))).unwrap();
        assert_eq!(inactive["compositing_active"], false);
        assert!(inactive["mesa_version"].is_null() && inactive["software_rendering"].is_null());
        let unknown = normalize_reply(&body(format!("{VERSION}Compositing\n===========\nCompositing is active\n\
            Driver: /dev/dri/private\nMesa version: 26.3.1 /home/private\nOpenGL version: 3.2\nOpenGL version: 2.5\n"))).unwrap();
        assert!(unknown["driver"].is_null() && unknown["mesa_version"].is_null() && unknown["opengl_version"].is_null());
        assert!(normalize_reply(br#"{"type":"ss","data":["private","private"]}"#).is_none());
        assert!(normalize_reply(&body(format!("{VERSION}Compositing\n===========\nUnrecognized payload\n"))).is_none());
    }
}
