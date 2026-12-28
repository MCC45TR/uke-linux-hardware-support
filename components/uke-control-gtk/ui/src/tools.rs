// SPDX-License-Identifier: MIT
mod history;
mod options;
use super::*;
use adw::gio;
use forms::Field;
use std::{
    ffi::CString,
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};
const PK: &str = "/usr/bin/pkexec";
const DIR: &str = "/usr/libexec/uke-control-gtk/";
type Request = (Vec<String>, Option<String>);
pub fn executable(p: &str) -> bool {
    CString::new(p).is_ok_and(|s| unsafe { libc::access(s.as_ptr(), libc::X_OK) == 0 })
}
fn first(p: &str) -> String {
    fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .into()
}
fn transmitter() -> Result<String, String> {
    let mut devices = vec![];
    for d in fs::read_dir("/sys/class/lirc")
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = d.file_name().to_string_lossy().to_string();
        if !name
            .strip_prefix("lirc")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        if !d
            .path()
            .join("device/device/driver")
            .canonicalize()
            .is_ok_and(|p| p == Path::new("/sys/bus/spi/drivers/ir-spi"))
        {
            continue;
        }
        let path = format!("/dev/{name}");
        if fs::symlink_metadata(&path)
            .is_ok_and(|m| m.file_type().is_char_device() && m.uid() == 0 && m.mode() & 2 == 0)
        {
            devices.push(path)
        }
    }
    if devices.len() != 1 {
        return Err("Expected one compatible infrared transmitter.".into());
    }
    Ok(devices.remove(0))
}
fn dynamic(arg: &str) -> Result<String, String> {
    match arg {
        "@ir" => transmitter(),
        "@generation" => {
            let s = fs::read_to_string("/run/uke-boot-selector/status").unwrap_or_default();
            let lines: Vec<_> = s.lines().take(10).collect();
            if lines.len() != 9
                || lines[0] != "uke-boot-selector-v1"
                || lines[2].is_empty()
                || lines[2] != first("/proc/sys/kernel/random/boot_id")
                || lines[8].is_empty()
                || !lines[8].bytes().all(|b| b.is_ascii_digit())
            {
                return Err("No boot selection record for the current boot.".into());
            }
            Ok(lines[8].into())
        }
        "@usb" => {
            if executable("/usr/libexec/uke-control-qt/usb-protection") {
                return Err("Use the existing Plasma USB policy owner on this system.".into());
            }
            let p = "/var/lib/uke-usb-policy/options";
            let s = if Path::new(p).exists() {
                first(p)
            } else {
                "00".into()
            };
            if !matches!(s.as_str(), "00" | "01" | "10" | "11") {
                return Err("Could not verify the saved USB policy.".into());
            }
            Ok(s)
        }
        _ => Ok(arg.into()),
    }
}
fn validate(kind: &str, v: String) -> Result<String, String> {
    if kind == "audio-delay" {
        return if !v.is_empty()
            && v.len() <= 4096
            && v.bytes().all(|b| b.is_ascii_digit())
            && v.parse::<u32>().is_ok_and(|n| n <= 5000)
        {
            Ok(v)
        } else {
            Err(tr(
                "Enter a delay from 0 to 5000 ms.",
                "0 ile 5000 ms arasında bir gecikme girin.",
            )
            .into())
        };
    }
    if matches!(kind, "devices" | "capture-devices") {
        return if v.len() <= 32 * 256 + 31
            && audio::devices(&audio::names(&v), kind == "capture-devices").is_some()
        {
            Ok(v)
        } else {
            Err(tr(
                "Check the device names. Use each name once, separated by commas.",
                "Aygıt adlarını denetleyin. Her adı bir kez yazın ve adları virgülle ayırın.",
            )
            .into())
        };
    }
    if v.is_empty() || v.len() > 4096 || v.contains(['\r', '\n', '\0']) {
        return Err("Enter a value in every field.".into());
    }
    let valid = match kind {
        "prompt" => !v.trim().is_empty(),
        "number" | "range" | "timeout" | "percent" => {
            v.bytes().all(|b| b.is_ascii_digit())
                && v.parse::<u32>().is_ok_and(|n| match kind {
                    "number" => n > 0,
                    "percent" => n <= 100,
                    "timeout" => n <= 60,
                    _ => true,
                })
        }
        "hex" if v.len() == 4 && v.bytes().all(|b| b.is_ascii_hexdigit()) => {
            return Ok(format!("nec:0x{v}"))
        }
        "id" => {
            !v.starts_with('-')
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
        }
        "save" | "folder" | "file" | "program" => {
            let p = Path::new(&v);
            p.is_absolute()
                && match kind {
                    "save" => fs::symlink_metadata(p)
                        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                    "folder" => p.is_dir(),
                    _ => p.is_file() && (kind != "program" || executable(&v)),
                }
        }
        _ => false,
    };
    if valid {
        Ok(v)
    } else {
        Err(format!("Check the value for {kind}."))
    }
}
fn resolve(tool: &Tool, inputs: &[Field]) -> Result<Request, String> {
    let mut args = vec![];
    let mut fields = inputs.iter();
    if tool
        .command
        .get(1)
        .is_some_and(|s| s == "/usr/libexec/uke-control/hardware-policy")
    {
        let board =
            fs::read_to_string("/sys/firmware/devicetree/base/compatible").unwrap_or_default();
        let supported = if tool.command[2] == "dsc" {
            matches!(
                first("/sys/module/msm/parameters/uke_dsi_dsc_sharing").as_str(),
                "Y" | "N"
            )
        } else {
            first("/sys/devices/system/cpu/cpu0/online") == "1"
                && ["cpu_capacity", "online"]
                    .iter()
                    .all(|s| Path::new("/sys/devices/system/cpu/cpu3").join(s).exists())
        };
        if !supported
            || !["xiaomi,uke", "qcom,sm7675"]
                .iter()
                .all(|id| board.split('\0').any(|s| s == *id))
        {
            return Err("No matching Uke hardware policy.".into());
        }
    }
    for s in &tool.command {
        if !s.starts_with('?') {
            args.push(dynamic(s)?);
            continue;
        }
        let v = fields.next().ok_or("Missing input")?.value();
        if let Some((_, choices)) = s.split_once('|') {
            if !choices.split('|').any(|c| c == v) {
                return Err("Select a listed option.".into());
            }
            args.push(v)
        } else {
            args.push(validate(s.split_once('#').ok_or("Unknown input")?.1, v)?)
        }
    }
    let mut prompt = None;
    if args.len() == 6 && args[1] == format!("{DIR}display-white-balance") {
        args = vec![PK.into(), args[1].clone(), args[2..].join(",")];
    }
    if args[0] == format!("{DIR}local-inference") {
        if args[1] == "--cpu" && args[5] != "auto" {
            return Err("Choose auto for CPU.".into());
        }
        prompt = args.pop();
    }
    Ok((args, prompt))
}
fn input(group: &adw::PreferencesGroup, s: &str, initial: Option<&str>) -> Field {
    if let Some((name, values)) = s.split_once('|') {
        let items: Vec<_> = values.split('|').collect();
        let yes_no = [tr("No", "Hayır"), tr("Yes", "Evet")];
        let names: &[&str] = if initial.is_some() && values == "false|true" {
            &yes_no
        } else {
            &items
        };
        forms::choice(
            group,
            name,
            names,
            items.iter().map(|s| s.to_string()).collect(),
            initial.unwrap_or(items[0]),
            vec![],
        )
    } else {
        let (name, kind) = s.split_once('#').expect("tool input type");
        forms::entry(
            group,
            name,
            if kind == "audio-delay" { "range" } else { kind },
            initial.unwrap_or(""),
        )
    }
}
pub fn open(parent: &gtk::Widget, tool: &Tool, restricted: bool) {
    open_with_values(parent, tool, restricted, &[])
}
fn open_with_values(parent: &gtk::Widget, tool: &Tool, restricted: bool, initial: &[String]) {
    if restricted && tool.review {
        return;
    }
    let dialog = adw::Dialog::builder()
        .title(&tool.title)
        .content_width(610)
        .content_height(520)
        .build();
    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    let body = page();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&body)
        .build();
    view.set_content(Some(&scroll));
    dialog.set_child(Some(&view));
    dialog.present(Some(parent));
    if !tool.detail.is_empty() {
        body.append(&label(&tool.detail))
    }
    let cmd = &tool.command;
    match cmd[0].as_str() {
        "@news" => return news(&body),
        "@history" => return history::append(&body),
        _ => (),
    }
    let exe = &cmd[usize::from(cmd[0] == PK)];
    if !executable(exe) {
        body.append(&label(&format!(
            "This provider is unavailable on this installation.\n{exe}"
        )));
        return;
    }
    let group = adw::PreferencesGroup::new();
    let inputs: Vec<_> = cmd
        .iter()
        .filter_map(|s| s.strip_prefix('?'))
        .enumerate()
        .map(|(i, s)| input(&group, s, initial.get(i).map(String::as_str)))
        .collect();
    let immediate = !tool.review && inputs.is_empty() && cmd[0] != PK;
    if !inputs.is_empty() {
        body.append(&group)
    }
    let run = gtk::Button::with_label(if tool.review {
        tr("Review request", "İsteği incele")
    } else {
        tr("Open", "Aç")
    });
    run.add_css_class("suggested-action");
    run.set_halign(gtk::Align::Start);
    body.append(&run);
    let status = label("");
    body.append(&status);
    let output = gtk::Box::new(gtk::Orientation::Vertical, 10);
    body.append(&output);
    let task = tool.clone();
    run.connect_clicked(move |button| {
        let request = match resolve(&task, &inputs) {
            Ok(v) => v,
            Err(e) => return status.set_text(&e),
        };
        if !task.review {
            return execute(&output, &status, button, request, restricted);
        }
        if restricted {
            return;
        }
        let review = confirmation(
            tr("Apply this request?", "Bu istek uygulansın mı?"),
            &ukectl::tui::text::command_arguments(&request.0),
            tr("Continue", "Devam et"),
        );
        let trigger = button.downgrade();
        let output = output.clone();
        let status = status.clone();
        review.connect_response(Some("apply"), move |_, _| {
            if let Some(b) = trigger
                .upgrade()
                .filter(|b| b.root().is_some() && b.is_sensitive())
            {
                execute(&output, &status, &b, request.clone(), restricted)
            }
        });
        review.present(Some(button));
    });
    if immediate {
        run.emit_clicked()
    }
}
fn execute(
    output: &gtk::Box,
    status: &gtk::Label,
    button: &gtk::Button,
    (args, prompt): Request,
    restricted: bool,
) {
    while let Some(child) = output.first_child() {
        output.remove(&child)
    }
    let mut flags = gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_MERGE;
    if prompt.is_some() {
        flags |= gio::SubprocessFlags::STDIN_PIPE
    }
    let argv: Vec<_> = args.iter().map(std::ffi::OsStr::new).collect();
    let Ok(child) = gio::Subprocess::newv(&argv, flags) else {
        return status.set_text("Cannot start the selected provider.");
    };
    status.set_text(tr("Running…", "Çalışıyor…"));
    button.set_sensitive(false);
    let stop = gtk::Button::with_label(tr("Stop task", "Görevi durdur"));
    if args[0] == "/usr/bin/ukectl"
        && args
            .get(1)
            .is_some_and(|s| matches!(s.as_str(), "media" | "audio" | "io-budget" | "video"))
        || matches!(
            args[0].as_str(),
            "/usr/libexec/uke-control-gtk/read-ndef"
                | "/usr/libexec/uke-control-gtk/local-inference"
                | "/usr/bin/uke-psi-background"
        )
    {
        let proc = child.clone();
        stop.connect_clicked(move |b| {
            b.set_sensitive(false);
            proc.send_signal(libc::SIGTERM)
        });
        output.append(&stop)
    }
    let output = output.downgrade();
    let button = button.downgrade();
    let status = status.downgrade();
    glib::spawn_future_local(async move {
        if let Some(prompt) = prompt {
            let stdin = child.stdin_pipe().unwrap();
            let _ = stdin
                .write_all_future(prompt.into_bytes(), glib::Priority::DEFAULT)
                .await;
            let _ = stdin.close_future(glib::Priority::DEFAULT).await;
        }
        let stream = child.stdout_pipe().unwrap();
        let mut bytes = Vec::new();
        let mut truncated = false;
        while let Ok(b) = stream
            .read_bytes_future(8192, glib::Priority::DEFAULT)
            .await
        {
            if b.is_empty() {
                break;
            }
            let n = (256 * 1024 - bytes.len()).min(b.len());
            truncated |= n < b.len();
            bytes.extend_from_slice(&b[..n]);
        }
        let ok = child.wait_check_future().await.is_ok();
        let (Some(output), Some(status), Some(button)) =
            (output.upgrade(), status.upgrade(), button.upgrade())
        else {
            return;
        };
        if stop.parent().is_some() {
            output.remove(&stop)
        }
        button.set_sensitive(true);
        status.set_text(if ok {
            "Request completed. Check the current state after changes."
        } else {
            "Request did not complete. Check device support and authorization."
        });
        if !restricted && ok && !truncated {
            if let Ok(data) = serde_json::from_slice(&bytes) {
                options::append(&output, &args, &data)
            }
        }
        if !bytes.is_empty() {
            let rendered = ukectl::tui::display::result(&bytes, lang(), true);
            let text = label(&rendered.replace('\0', "�"));
            text.set_selectable(true);
            text.add_css_class("monospace");
            output.append(&text);
        }
        if truncated {
            output.append(&label("Output limit reached."))
        }
    });
}
#[cfg(test)]
pub(crate) use options::check_audio_controls;
pub(crate) use options::runtime;
#[test]
fn reject_invalid_inputs() {
    for (kind, v) in [
        ("percent", "101"),
        ("timeout", "61"),
        ("number", "0"),
        ("id", "-bad"),
        ("file", "relative"),
        ("prompt", "   "),
        ("devices", "bad name"),
        ("devices", "a,a"),
        ("devices", "a,"),
        ("capture-devices", "mic.monitor"),
        ("audio-delay", "5001"),
        ("audio-delay", "-1"),
        ("hex", "gggg"),
        ("range", "-1"),
    ] {
        assert!(validate(kind, v.into()).is_err())
    }
    assert_eq!(validate("hex", "1234".into()).unwrap(), "nec:0x1234")
}
