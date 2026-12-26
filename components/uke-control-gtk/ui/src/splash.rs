// SPDX-License-Identifier: MIT
use super::{confirmation, tools, tr};
use adw::{gio, glib, gtk, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    process::Command,
    rc::Rc,
};

const HELPER: &str = "/usr/libexec/uke-splashctl";
const REBOOT: &str = "/usr/bin/uke-control";
const PKEXEC: &str = "/usr/bin/pkexec";
const CHOICES: [(&str, &[&str]); 4] = [
    ("profile", &["simple", "normal", "technical"]),
    ("logo", &["auto", "fedora"]),
    ("accent", &["blue", "teal", "violet"]),
    ("bar", &["line", "dots"]),
];
const SWITCHES: [(&str, bool); 10] = [
    ("motion", true),
    ("fade", true),
    ("large", false),
    ("contrast", false),
    ("battery", false),
    ("stages", true),
    ("percent", true),
    ("kernel", false),
    ("slot", false),
    ("errors", true),
];
type Settings = BTreeMap<&'static str, &'static str>;
fn defaults() -> Settings {
    let mut state = Settings::from([
        ("profile", "normal"),
        ("logo", "auto"),
        ("accent", "blue"),
        ("bar", "line"),
    ]);
    for (key, value) in SWITCHES {
        state.insert(key, if value { "1" } else { "0" });
    }
    state
}
fn parse(text: &str) -> Option<Settings> {
    if text.len() > 4096 {
        return None;
    }
    let mut state = Settings::new();
    for line in text.lines() {
        let (name, value) = line.split_once('=')?;
        let (key, choices) = CHOICES
            .into_iter()
            .chain(SWITCHES.map(|(key, _)| (key, &["0", "1"][..])))
            .find(|(key, _)| *key == name)?;
        let value = *choices.iter().find(|v| **v == value)?;
        if state.insert(key, value).is_some() {
            return None;
        }
    }
    (state.len() == CHOICES.len() + SWITCHES.len()).then_some(state)
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let data = Command::new(program).args(args).output().ok()?;
    if !data.status.success() || data.stdout.len() > 4096 {
        return None;
    }
    String::from_utf8(data.stdout).ok()
}

fn save(draft: Settings) -> bool {
    let fields: Vec<_> = draft.iter().map(|(k, v)| format!("{k}={v}")).collect();
    let mut args = vec!["--disable-internal-agent", HELPER, "set"];
    args.extend(fields.iter().map(String::as_str));
    output(PKEXEC, &args).is_some()
        && output(HELPER, &["show"]).and_then(|s| parse(&s)) == Some(draft)
}

fn preview(state: &Settings, sample: u32, device: u32) -> String {
    let logo = if state["logo"] == "auto" {
        match device {
            0 => "POCO Pad X1",
            1 => "Xiaomi Pad 7",
            _ => "Fedora",
        }
    } else {
        "Fedora"
    };
    let title = match sample {
        0 if state["profile"] == "simple" || state["stages"] == "0" => "",
        0 => tr("Starting Fedora", "Fedora başlatılıyor"),
        1 => tr("Installing updates", "Güncellemeler yükleniyor"),
        2 => tr("Waiting for result", "Kurulum sonucu bekleniyor"),
        4 => tr("Touch demo · Tap random keys. Never enter a real password. Only the count is shown.", "Dokunma denemesi · Rastgele tuşlara dokunun. Gerçek parolanızı girmeyin. Yalnızca dokunma sayısı gösterilir."),
        5 => tr("Simulation · Installing updates", "Benzetim · Güncellemeler yükleniyor"),
        6 => tr("Simulation · Shutting down to prevent overheating", "Benzetim · Aşırı ısınmayı önlemek için kapatılıyor"),
        _ => tr("Update failed", "Güncelleme tamamlanamadı"),
    };
    let percent = if matches!(sample, 1 | 5) && state["percent"] == "1" {
        tr(" 64%", " %64")
    } else {
        ""
    };
    let accent = match (sample, state["accent"]) {
        _ if state["contrast"] == "1" => "#ffffff",
        (2, _) => "#ffbf66",
        (3 | 6, _) => "#ff525f",
        (_, "teal") => "#45dfce",
        (_, "violet") => "#ba9bff",
        _ => "#76bbff",
    };
    let progress = match (sample, state["bar"]) {
        (0, "dots") => "○ ○ ○ ○ ● ○ ○ ○ ○",
        (0, _) => "────●────",
        (1 | 5, "dots") => "● ● ● ● ● ● ● ○ ○ ○ ○",
        (1 | 5, _) => "━━━━━━━────",
        (3, _) if state["errors"] == "1" => {
            tr("Check the update log.", "Güncelleme kaydını inceleyin.")
        }
        _ => "",
    };
    let hint = if sample == 5 {
        tr("\nAbout 2 min remaining", "\nYaklaşık 2 dk kaldı")
    } else if state["stages"] == "1" && state["profile"] != "simple" && matches!(sample, 1 | 2) {
        tr("\nDo not switch off your device", "\nCihazı kapatmayın")
    } else {
        ""
    };
    let mut details = vec![];
    if sample == 0 && (state["kernel"] == "1" || state["profile"] == "technical") {
        details.push("7.4.0-18-senemos-development")
    }
    if state["slot"] == "1" || state["profile"] == "technical" {
        details.push(tr("Slot A", "A yuvası"))
    }
    if state["battery"] == "1" {
        details.push("🔋 82%")
    }
    let size = if state["large"] == "1" {
        "x-large"
    } else {
        "medium"
    };
    let detail = details.join(" · ");
    format!("<span foreground=\"white\" size=\"{size}\"><b>{logo}</b>\n{title}{percent}{hint}\n<span foreground=\"{accent}\">{progress}</span>\n{detail}</span>")
}
fn combo(title: &str, names: &[&str]) -> adw::ComboRow {
    adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(names))
        .build()
}

// A layout demonstration only. All character buttons have the same callback.
// No text field, key sequence, authentication request or persistent value.
fn demo_pad(sample: &adw::ComboRow) -> gtk::Box {
    let pad = gtk::Box::new(gtk::Orientation::Vertical, 6);
    pad.set_visible(false);
    let mask = gtk::Label::new(None);
    let count = Rc::new(Cell::new(0usize));
    let adjust = {
        let mask = mask.clone();
        move |delta: i8| {
            let next = if delta == 0 {
                0
            } else {
                count.get().saturating_add_signed(delta.into()).min(32)
            };
            count.set(next);
            mask.set_label(&"•".repeat(next));
        }
    };
    pad.append(&mask);
    let pages = gtk::Stack::new();
    for (id, rows) in [
        (
            "lower",
            ["1234567890", "qwertyuiopğü", "asdfghjklşi", "zxcvbnmöçı"],
        ),
        (
            "upper",
            ["1234567890", "QWERTYUIOPĞÜ", "ASDFGHJKLŞİ", "ZXCVBNMÖÇI"],
        ),
        (
            "symbols",
            ["!@#$%^&*()", "-_=+[]{}<>", ";:'\"\\|~`", ",./?€£₺:"],
        ),
    ] {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 4);
        for text in rows {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            row.set_homogeneous(true);
            for c in text.chars() {
                let key = gtk::Button::with_label(&c.to_string());
                key.add_css_class("flat");
                let tap = adjust.clone();
                key.connect_clicked(move |_| tap(1));
                row.append(&key);
            }
            page.append(&row);
        }
        pages.add_named(&page, Some(id));
    }
    let scroll = gtk::ScrolledWindow::builder()
        .child(&pages)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .build();
    pad.append(&scroll);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    controls.set_homogeneous(true);
    for (text, delta) in [
        ("×", 0),
        ("ABC", 0),
        ("#+=", 0),
        ("___", 1),
        ("←", -1),
        ("OK", 0),
    ] {
        let tap = adjust.clone();
        let stack = pages.clone();
        let key = gtk::Button::with_label(text);
        key.connect_clicked(move |_| {
            if matches!(text, "ABC" | "#+=") {
                let target = if text == "ABC" { "upper" } else { "symbols" };
                stack.set_visible_child_name(
                    if stack.visible_child_name().as_deref() == Some(target) {
                        "lower"
                    } else {
                        target
                    },
                );
            } else {
                tap(delta);
                if delta == 0 {
                    stack.set_visible_child_name("lower")
                }
            }
        });
        controls.append(&key);
    }
    pad.append(&controls);
    let weak = pad.downgrade();
    sample.connect_selected_notify(move |choice| {
        adjust(0);
        pages.set_visible_child_name("lower");
        if let Some(pad) = weak.upgrade() {
            pad.set_visible(choice.selected() == 4);
        }
    });
    pad
}

pub fn append(
    body: &gtk::Box,
    owner: &gtk::Widget,
    fixture: bool,
    restricted: bool,
    pending: Rc<Cell<bool>>,
) {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Startup screen", "Açılış ekranı"))
        .build();
    body.append(&group);
    let result = adw::ActionRow::builder()
        .title(tr("Last system update", "Son sistem güncellemesi"))
        .subtitle(tr("Result not verified.", "Sonuç doğrulanamadı."))
        .use_markup(false)
        .build();
    group.add(&result);
    let sample = combo(
        tr("Preview", "Önizleme"),
        &[
            tr("Startup", "Açılış"),
            tr("Installing updates", "Güncellemeler yükleniyor"),
            tr("Waiting for result", "Kurulum sonucu bekleniyor"),
            tr("Update failed", "Güncelleme tamamlanamadı"),
            tr("Touch keyboard demo", "Dokunmatik klavye denemesi"),
            tr("Update time demo", "Güncelleme süresi denemesi"),
            tr("Thermal shutdown demo", "Termal kapanış denemesi"),
        ],
    );
    sample.set_selected(1);
    group.add(&sample);
    let device = combo(
        tr("Example device", "Örnek cihaz"),
        &["POCO Pad X1", "Xiaomi Pad 7", tr("Other", "Diğer")],
    );
    group.add(&device);
    let label = gtk::Label::builder()
        .use_markup(true)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .height_request(155)
        .build();
    let css = gtk::CssProvider::new();
    css.load_from_data("label { background-color: #10141e; padding: 12px; } label.strong { background-color: black; }");
    #[allow(deprecated)]
    label
        .style_context()
        .add_provider(&css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    group.add(&label);
    group.add(&demo_pad(&sample));
    let state = Rc::new(RefCell::new(defaults()));
    let saved = Rc::new(RefCell::new(None::<Settings>));
    let save_button = gtk::Button::builder()
        .label(tr("Save startup screen", "Açılış ekranını kaydet"))
        .sensitive(false)
        .halign(gtk::Align::Start)
        .build();
    let weak_label = label.downgrade();
    let transition = adw::TimedAnimation::new(
        &label,
        0.35,
        1.,
        180,
        adw::CallbackAnimationTarget::new(move |opacity| {
            if let Some(label) = weak_label.upgrade() {
                label.set_opacity(opacity)
            }
        }),
    );
    let redraw = {
        let device = device.downgrade();
        let sample = sample.downgrade();
        let state = state.clone();
        let saved = saved.clone();
        let button = save_button.downgrade();
        move || {
            let Some(sample) = sample.upgrade() else {
                return;
            };
            let draft = state.borrow();
            if draft["contrast"] == "1" {
                label.add_css_class("strong")
            } else {
                label.remove_css_class("strong")
            }
            let Some(device) = device.upgrade() else {
                return;
            };
            device.set_visible(draft["logo"] == "auto");
            label.set_markup(&preview(&draft, sample.selected(), device.selected()));
            if let Some(button) = button.upgrade() {
                button.set_sensitive(
                    !restricted
                        && saved
                            .borrow()
                            .as_ref()
                            .is_some_and(|current| *current != *draft),
                );
            }
        }
    };
    redraw();
    let update = redraw.clone();
    device.connect_selected_notify(move |_| update());
    let update = redraw.clone();
    let options = state.clone();
    sample.connect_selected_notify(move |_| {
        update();
        let state = options.borrow();
        if state["motion"] == "1" && state["fade"] == "1" {
            transition.play();
        }
    });
    let choices = [
        combo(
            tr("Profile", "Görünüm"),
            &[
                tr("Simple", "Sade"),
                tr("Informative", "Bilgilendirici"),
                tr("Technical", "Teknik"),
            ],
        ),
        combo("Logo", &[tr("Automatic", "Otomatik"), "Fedora"]),
        combo(
            tr("Accent", "Vurgu rengi"),
            &[
                tr("Blue", "Mavi"),
                tr("Teal", "Turkuaz"),
                tr("Violet", "Mor"),
            ],
        ),
        combo(
            tr("Progress", "İlerleme"),
            &[tr("Line", "Çizgi"), tr("Dots", "Noktalar")],
        ),
    ];
    for ((key, values), row) in CHOICES.into_iter().zip(&choices) {
        row.set_selected(
            values
                .iter()
                .position(|v| *v == state.borrow()[key])
                .unwrap() as u32,
        );
        let state = state.clone();
        let update = redraw.clone();
        row.connect_selected_notify(move |row| {
            if let Some(value) = values.get(row.selected() as usize) {
                state.borrow_mut().insert(key, value);
                update();
            }
        });
        group.add(row);
    }
    let labels = [
        tr("Allow motion", "Harekete izin ver"),
        tr("Fade between screens", "Ekranlar arasında yumuşak geçiş"),
        tr("Large text", "Büyük yazı"),
        tr("High contrast", "Yüksek karşıtlık"),
        tr("Battery level", "Pil düzeyi"),
        tr("Stage names", "Aşama adları"),
        tr("Progress percentage", "İlerleme yüzdesi"),
        tr("Kernel version", "Çekirdek sürümü"),
        tr("Boot slot", "Açılış yuvası"),
        tr("Error hints", "Hata ipuçları"),
    ];
    let mut switches = vec![];
    for ((key, active), title) in SWITCHES.into_iter().zip(labels) {
        let row = adw::SwitchRow::builder()
            .title(title)
            .active(active)
            .build();
        let state = state.clone();
        let update = redraw.clone();
        row.connect_active_notify(move |row| {
            state
                .borrow_mut()
                .insert(key, if row.is_active() { "1" } else { "0" });
            update();
        });
        group.add(&row);
        switches.push(row);
    }
    let message = gtk::Label::builder().wrap(true).xalign(0.).build();
    body.append(&gtk::Label::builder().xalign(0.).wrap(true).label(tr("These settings apply system-wide. Early startup uses the next boot image built with these settings. Saving leaves both boot slots untouched.","Bu ayarlar tüm sistem için geçerlidir. Erken açılışta bu ayarlarla hazırlanan bir sonraki açılış imajı kullanılır. Kaydetmek iki yuvayı da değiştirmez.")).build());
    body.append(&message);
    body.append(&save_button);
    if fixture {
        return;
    }
    let status = message.clone();
    let active = saved.clone();
    group.set_sensitive(false);
    let panel = group.clone();
    glib::spawn_future_local(async move {
        if let Ok((config, summary)) = gio::spawn_blocking(|| {
            (
                output(HELPER, &["show"]).and_then(|text| parse(&text)),
                output(HELPER, &["result"]),
            )
        })
        .await
        {
            if let Some(text) = summary.filter(|s| !s.trim().is_empty()) {
                result.set_subtitle(text.trim());
            }
            if let Some(config) = config {
                for ((key, values), row) in CHOICES.into_iter().zip(choices) {
                    row.set_selected(values.iter().position(|v| *v == config[key]).unwrap() as u32);
                }
                for ((key, _), row) in SWITCHES.into_iter().zip(switches) {
                    row.set_active(config[key] == "1");
                }
                active.replace(Some(config));
            }
        }
        if active.borrow().is_none() {
            status.set_text(tr(
                "Preview only. Startup settings are unavailable.",
                "Yalnızca önizleme. Açılış ayarlarına erişilemiyor.",
            ));
        }
        panel.set_sensitive(true);
    });
    if restricted {
        return;
    }
    let busy = pending.clone();
    let status = message.clone();
    save_button.connect_clicked(move |button| {
        if busy.get() || saved.borrow().is_none() {
            return;
        }
        busy.set(true);
        button.set_sensitive(false);
        group.set_sensitive(false);
        let draft = state.borrow().clone();
        let request = draft.clone();
        let saved = saved.clone();
        let busy = busy.clone();
        let status = status.clone();
        let group = group.clone();
        let update = redraw.clone();
        glib::spawn_future_local(async move {
            if matches!(gio::spawn_blocking(move || save(request)).await, Ok(true)) {
                saved.replace(Some(draft));
                status.set_text(tr(
                    "Startup screen settings saved.",
                    "Açılış ekranı ayarları kaydedildi.",
                ));
            } else {
                status.set_text(tr(
                    "Could not verify the saved settings.",
                    "Kaydedilen ayarlar doğrulanamadı.",
                ));
            }
            busy.set(false);
            group.set_sensitive(true);
            update();
        });
    });
    for (target, title, question) in [
        (
            "recovery",
            tr("Restart into Recovery…", "Kurtarma moduna geç…"),
            tr("Restart into Recovery?", "Kurtarma moduna geçilsin mi?"),
        ),
        (
            "bootloader",
            tr("Restart into Fastboot…", "Fastboot moduna geç…"),
            tr("Restart into Fastboot?", "Fastboot moduna geçilsin mi?"),
        ),
    ] {
        let provider = if target == "recovery" {
            "/usr/bin/uke-recoveryctl"
        } else {
            "/usr/bin/systemctl"
        };
        let button = gtk::Button::builder()
            .halign(gtk::Align::Start)
            .label(title)
            .sensitive(
                tools::executable(REBOOT)
                    && tools::executable(PKEXEC)
                    && tools::executable(provider),
            )
            .build();
        body.append(&button);
        let owner = owner.downgrade();
        let pending = pending.clone();
        let message = message.clone();
        button.connect_clicked(move |_| {
            let Some(window) = owner.upgrade() else {return};
            if pending.get() {return}
            let dialog = confirmation(
                question,
                tr("Save your work before restarting. Unsaved changes will be lost.",
                    "Yeniden başlatmadan önce çalışmalarınızı kaydedin. Kaydedilmemiş değişiklikler kaybolacak."),
                tr("Restart now","Şimdi yeniden başlat")
            );
            let pending = pending.clone();
            let message = message.clone();
            dialog.connect_response(None, move |_,answer| {
                if answer != "apply" || pending.replace(true) {return}
                let pending = pending.clone();
                let message = message.clone();
                glib::spawn_future_local(async move {
                    let command = ["--disable-internal-agent",REBOOT,"restart-target",target];
                    let ok = matches!(gio::spawn_blocking(move || output(PKEXEC,&command)).await, Ok(Some(_)));
                    pending.set(false);
                    message.set_text(if ok {
                        tr("Restart requested.","Yeniden başlatma istendi.")
                    } else {
                        tr("Request cancelled or refused.","İstek iptal edildi veya reddedildi.")
                    });
                });
            });
            dialog.present(Some(&window));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_status_is_separate_from_real_result() {
        let s = defaults();
        assert!(preview(&s, 5, 0).contains("2 "));
        assert!(!preview(&s, 6, 0).contains("64"));
        assert!(!preview(&s, 4, 0).contains("64"));
    }
    #[test]
    fn complete_valid_settings_required() {
        let text = defaults()
            .iter()
            .map(|(k, v)| format!("{k}={v}\n"))
            .collect::<String>();
        assert_eq!(parse(&text), Some(defaults()));
        assert!(parse(&text.replace("motion=1", "motion=2")).is_none());
        assert!(parse(&text.replace("slot=0\n", "")).is_none());
        assert!(parse(&(text + "slot=0\n")).is_none());
    }
    #[test]
    fn preview_clears_percentage_before_result() {
        let mut state = defaults();
        assert!(preview(&state, 1, 0).contains("64"));
        assert!(!preview(&state, 2, 0).contains("64"));
        state.insert("percent", "0");
        assert!(!preview(&state, 1, 0).contains("64"));
    }
}
