// SPDX-License-Identifier: MIT
use super::*;
fn offer(body: &gtk::Box, title: String, command: Vec<String>, detail: &str, review: bool) {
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
    button.connect_clicked(move |button| open(button.upcast_ref(), &tool, false));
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
                offer(body,"Edit audio priorities".into(),[args[0].as_str(),"audio",rev,"?Playback priority#devices","?Recording priority#devices","?Output delay in ms#range","?Input delay in ms#range","?Wait for idle|false|true"].map(String::from).to_vec(),"Enter up to 32 comma-separated names in order. Use - for none. Delays are 0–5000 ms. Sign in again after saving.",true)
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
