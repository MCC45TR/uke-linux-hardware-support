// SPDX-License-Identifier: MIT
use super::*;
fn offer(body: &gtk::Box, title: String, command: Vec<String>, detail: &str, review: bool) {
    offer_with_values(body, title, command, detail, review, vec![])
}
fn offer_with_values(
    body: &gtk::Box,
    title: String,
    command: Vec<String>,
    detail: &str,
    review: bool,
    initial: Vec<String>,
) {
    let button = gtk::Button::with_label(&title);
    let tool = Tool {
        index: 0,
        section: 8,
        group: String::new(),
        title,
        command,
        review,
        detail: detail.into(),
    };
    button.connect_clicked(move |button| {
        open_with_values(button.upcast_ref(), &tool, false, &initial)
    });
    body.append(&button)
}
fn scalar(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn choices(v: &Value) -> Option<String> {
    let mut values = vec![];
    for item in v.as_array()? {
        let s = scalar(item);
        if s.is_empty() || s.contains(['|', '\0']) {
            return None;
        }
        values.push(s);
    }
    (!values.is_empty()).then(|| format!("?New value|{}", values.join("|")))
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn audio_values(settings: Option<&Value>) -> Option<Vec<String>> {
    let Some(p) = settings else {
        return Some(["-", "-", "0", "0", "false"].map(String::from).to_vec());
    };
    let names = |list: &Value, capture| -> Option<String> {
        let devices = audio::devices(list, capture)?;
        if devices.is_empty() {
            return Some("-".into());
        }
        Some(devices.join(","))
    };
    let delay = |v: &Value| {
        v["delay-ms"]
            .as_u64()
            .filter(|n| *n <= 5000)
            .map(|n| n.to_string())
    };
    Some(vec![
        names(&p["uke.playback-fallback"], false)?,
        names(&p["uke.capture-fallback"], true)?,
        delay(&p["uke.playback-return"])?,
        delay(&p["uke.capture-return"])?,
        p["uke.capture-return"]["wait-for-idle"]
            .as_bool()?
            .to_string(),
    ])
}
fn saved_audio(data: &Value) -> Option<Vec<String>> {
    // No settings are valid only for the helper's empty-file revision.
    if data.get("settings").is_none() {
        let empty = glib::compute_checksum_for_data(glib::ChecksumType::Sha256, b"")?;
        if data["audio_revision"] != empty.as_str() {
            return None;
        }
    }
    audio_values(data.get("settings"))
}
fn audio_command(program: &str, revision: &str) -> Vec<String> {
    [
        program,
        "audio",
        revision,
        tr("?Playback priority#devices", "?Oynatma önceliği#devices"),
        tr(
            "?Recording priority#capture-devices",
            "?Kayıt önceliği#capture-devices",
        ),
        tr(
            "?Output delay in ms#audio-delay",
            "?Çıkış gecikmesi (ms)#audio-delay",
        ),
        tr(
            "?Input delay in ms#audio-delay",
            "?Giriş gecikmesi (ms)#audio-delay",
        ),
        tr(
            "?Wait for idle|false|true",
            "?Boşa çıkmasını bekle|false|true",
        ),
    ]
    .map(String::from)
    .to_vec()
}
#[cfg(test)]
pub(crate) fn check_audio_controls() {
    let group = adw::PreferencesGroup::new();
    let saved = ["B,A", "C", "150", "200", "true"];
    let revision = "a".repeat(64);
    let tool = Tool {
        index: 0,
        section: 8,
        group: String::new(),
        title: String::new(),
        command: audio_command(&format!("{DIR}session-settings"), &revision),
        review: true,
        detail: String::new(),
    };
    let inputs: Vec<_> = tool
        .command
        .iter()
        .filter_map(|s| s.strip_prefix('?'))
        .zip(saved)
        .map(|(command, value)| input(&group, command, Some(value)))
        .collect();
    let (args, prompt) = resolve(&tool, &inputs).unwrap();
    assert_eq!(args[2], revision);
    assert_eq!(&args[3..], &saved);
    assert!(prompt.is_none());
    let Field::Choice(combo, _) = &inputs[4] else {
        panic!("missing idle choice")
    };
    assert_eq!(combo.selected(), 1);
    combo.set_selected(0);
    assert_eq!(resolve(&tool, &inputs).unwrap().0[7], "false");
}
pub(super) fn append(body: &gtk::Box, args: &[String], data: &Value) {
    let Some(source) = args[0].strip_prefix(DIR) else {
        return;
    };
    // Only known read providers can offer follow-up controls. Never treat
    // arbitrary JSON output as executable content.
    match source {
        "session-settings" if args.len() == 2 && args[1] == "audio" => {
            if let Some(rev) = data["audio_revision"]
                .as_str()
                .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                let Some(initial) = saved_audio(data) else {
                    body.append(&label(tr(
                        "Could not verify the saved audio priorities.",
                        "Kayıtlı ses öncelikleri doğrulanamadı.",
                    )));
                    return;
                };
                offer_with_values(
                    body,
                    tr("Edit audio priorities", "Ses önceliklerini düzenle").into(),
                    audio_command(&args[0], rev),
                    tr(
                        "Enter up to 32 comma-separated device names in order. Use - for none. Delays are 0–5000 ms. Sign in again after saving.",
                        "Öncelik sırasına göre en çok 32 aygıt adını virgülle ayırarak yazın. Boş liste için - yazın. Gecikmeler 0–5000 ms arasında olmalıdır. Kaydettikten sonra oturumu kapatıp yeniden açın.",
                    ),
                    true,
                    initial,
                )
            }
        }
        "application-status" => {
            for a in rows(&data["applications"]) {
                if !a["invocation"].is_string() || !a["fingerprint"].is_string() {
                    continue;
                }
                offer(body,format!("{} · {}",text(&a["title"]),text(&a["unit"])),vec![format!("{DIR}application-control"),scalar(&a["unit"]),scalar(&a["invocation"]),scalar(&a["fingerprint"]),"?Profile|normal|priority|background|limited".into()],"Only this running application changes. Limited sets a 50% CPU quota and a 1 GiB memory threshold.",true)
            }
        }
        "frequency-status" => {
            for d in rows(&data["devices"]).filter(|v| v["writable"] == true) {
                for field in ["minimum", "maximum", "governor"] {
                    let Some(options) = choices(
                        &d[if field == "governor" {
                            "governors"
                        } else {
                            "frequencies"
                        }],
                    ) else {
                        continue;
                    };
                    offer(
                        body,
                        format!(
                            "{} · {} · {field} ({})",
                            scalar(&d["kind"]),
                            scalar(&d["name"]),
                            scalar(&d[field])
                        ),
                        vec![
                            PK.into(),
                            format!("{DIR}frequency-control"),
                            scalar(&d["kind"]),
                            scalar(&d["name"]),
                            field.into(),
                            scalar(&d["minimum"]),
                            scalar(&d["maximum"]),
                            scalar(&d["governor"]),
                            options,
                        ],
                        "Runtime only. The driver verifies available values and current limits.",
                        true,
                    )
                }
            }
        }
        "resource-status" => {
            for d in rows(data).filter(|v| {
                v["writable"] == true && v["status"] == "available" && !text(&v["path"]).is_empty()
            }) {
                let options = choices(&d["choices"]);
                let range = if options.is_none() {
                    format!(
                        "Range {} to {} {}. ",
                        scalar(&d["minimum"]),
                        scalar(&d["maximum"]),
                        scalar(&d["unit"])
                    )
                } else {
                    String::new()
                };
                offer(body,format!("{} ({})",scalar(&d["title"]),scalar(&d["value"])),vec![PK.into(),format!("{DIR}resource-control"),scalar(&d["id"]),scalar(&d["value"]),scalar(&d["path"]),options.unwrap_or_else(||"?New value#range".into())],&format!("{range}The kernel helper checks the current value before applying a runtime change."),true)
            }
        }
        _ => (),
    }
}
#[test]
fn audio_form_uses_saved_order_delays_and_idle_setting() {
    use serde_json::json;
    assert_eq!(audio_values(None).unwrap(), ["-", "-", "0", "0", "false"]);
    assert!(saved_audio(&json!({"audio_revision": "a".repeat(64)})).is_none());
    let empty = glib::compute_checksum_for_data(glib::ChecksumType::Sha256, b"").unwrap();
    assert!(saved_audio(&json!({"audio_revision": empty.as_str()})).is_some());
    let mut settings = json!({
        "uke.playback-fallback": ["B", "A"],
        "uke.capture-fallback": [],
        "uke.playback-return": {"delay-ms": 123},
        "uke.capture-return": {"delay-ms": 5000, "wait-for-idle": true},
    });
    assert_eq!(
        audio_values(Some(&settings)).unwrap(),
        ["B,A", "-", "123", "5000", "true"],
    );
    for invalid in [json!([]), json!(null), json!({"uke.capture-return": {}})] {
        assert!(audio_values(Some(&invalid)).is_none());
    }
    for bad in [
        json!(["mic.monitor"]),
        json!(["A,A"]),
        json!(["-"]),
        json!(["A", "A"]),
    ] {
        settings["uke.capture-fallback"] = bad;
        assert!(audio_values(Some(&settings)).is_none());
    }
    let full: Vec<_> = (0..32).map(|n| format!("{n:0256}")).collect();
    settings["uke.capture-fallback"] = json!(full);
    let values = audio_values(Some(&settings)).unwrap();
    assert_eq!(
        validate("capture-devices", values[1].clone()).unwrap(),
        full.join(",")
    );
    settings["uke.capture-return"]["delay-ms"] = json!(5001);
    assert!(audio_values(Some(&settings)).is_none());
}
pub(crate) fn runtime(body: &gtk::Box) {
    for driver in [
        "adreno",
        "ufshcd-qcom",
        "qcom-iris",
        "qcom-camss-sm7675",
        "msm_dpu",
    ] {
        for d in fs::read_dir(Path::new("/sys/bus/platform/drivers").join(driver))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = d.file_name().to_string_lossy().into_owned();
            if name.len() > 120
                || !name
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".,_:-".contains(&b))
                || !d.path().is_symlink()
                || !d.path().join("power/runtime_status").is_file()
            {
                continue;
            }
            offer(
                body,
                format!("Power · {name}"),
                [
                    "/usr/bin/ukectl",
                    "hardware",
                    "runtime-pm",
                    "platform",
                    &name,
                    "1000",
                    "--json",
                ]
                .map(String::from)
                .to_vec(),
                "",
                false,
            )
        }
    }
}
