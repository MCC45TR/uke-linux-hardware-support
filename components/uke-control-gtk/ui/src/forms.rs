// SPDX-License-Identifier: MIT
use super::*;
use std::collections::BTreeMap;
use ukectl::tui::Parameters;

pub enum Field {
    Number(gtk::SpinButton),
    Choice(adw::ComboRow, Vec<String>),
    Text(adw::EntryRow),
}
impl Field {
    pub fn value(&self) -> String {
        match self {
            Self::Number(w) => {
                w.update();
                w.value().to_string()
            }
            Self::Choice(w, v) => v.get(w.selected() as usize).cloned().unwrap_or_default(),
            Self::Text(w) => w.text().to_string(),
        }
    }
}
pub type Fields = BTreeMap<String, Field>;
pub fn values(fields: &Fields) -> Parameters {
    fields.iter().map(|(k, v)| (k.clone(), v.value())).collect()
}
pub fn choice(
    group: &adw::PreferencesGroup,
    title: &str,
    names: &[&str],
    values: Vec<String>,
    current: &str,
    details: Vec<String>,
) -> Field {
    let selected = values.iter().position(|s| s == current).unwrap_or(0);
    let model = gtk::StringList::new(names);
    let row = adw::ComboRow::builder()
        .use_markup(false)
        .title(title)
        .model(&model)
        .selected(selected as u32)
        .build();
    if !details.is_empty() {
        row.set_subtitle(&details[selected]);
        row.connect_selected_notify(move |w| {
            if let Some(s) = details.get(w.selected() as usize) {
                w.set_subtitle(s)
            }
        });
    }
    group.add(&row);
    Field::Choice(row, values)
}
fn picker(row: &adw::EntryRow, kind: &str) {
    let action = match kind {
        "save" => gtk::FileChooserAction::Save,
        "folder" => gtk::FileChooserAction::SelectFolder,
        _ => gtk::FileChooserAction::Open,
    };
    let button = gtk::Button::builder()
        .icon_name("folder-open-symbolic")
        .tooltip_text(tr("Browse", "Göz at"))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let target = row.downgrade();
    button.connect_clicked(move |b| {
        let Some(parent) = b.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let dialog = gtk::FileChooserNative::new(
            Some(tr("Select a local path", "Yerel yol seç")),
            Some(&parent),
            action,
            None,
            None,
        );
        let target = target.clone();
        glib::spawn_future_local(async move {
            if dialog.run_future().await == gtk::ResponseType::Accept {
                if let (Some(row), Some(p)) =
                    (target.upgrade(), dialog.file().and_then(|f| f.path()))
                {
                    row.set_text(&p.to_string_lossy())
                }
            }
            dialog.destroy()
        });
    });
    row.add_suffix(&button);
}
pub fn entry(group: &adw::PreferencesGroup, title: &str, kind: &str, initial: &str) -> Field {
    let row = adw::EntryRow::builder()
        .title(title)
        .use_markup(false)
        .text(initial)
        .build();
    if matches!(kind, "number" | "range" | "timeout" | "percent") {
        row.set_input_purpose(gtk::InputPurpose::Digits)
    }
    if matches!(
        kind,
        "file" | "program" | "path" | "absolute_path" | "folder" | "save"
    ) {
        picker(&row, kind)
    }
    if kind == "rgb_hex" {
        let button = gtk::ColorButton::builder()
            .use_alpha(false)
            .valign(gtk::Align::Center)
            .build();
        if let Ok(rgba) = gtk::gdk::RGBA::parse(initial) {
            button.set_rgba(&rgba)
        }
        let target = row.downgrade();
        button.connect_color_set(move |b| {
            if let Some(row) = target.upgrade() {
                let c = b.rgba();
                let hex = |n: f32| (n * 255.).round() as u8;
                row.set_text(&format!(
                    "#{:02X}{:02X}{:02X}",
                    hex(c.red()),
                    hex(c.green()),
                    hex(c.blue())
                ))
            }
        });
        row.add_suffix(&button);
    }
    group.add(&row);
    Field::Text(row)
}
pub fn build(body: &gtk::Box, action: &Value, draft: &Parameters) -> Fields {
    let mut fields = Fields::new();
    if draft.is_empty() {
        return fields;
    }
    let group = adw::PreferencesGroup::builder()
        .title(tr("Options", "Seçenekler"))
        .description(tr(
            "Defaults are proposed values. Read the device to check current settings.",
            "Varsayılanlar önerilen değerlerdir. Güncel ayarlar için cihazı okuyun.",
        ))
        .build();
    body.append(&group);
    let id = text(&action["id"]);
    for p in action["parameters"].as_array().unwrap() {
        let key = text(&p["id"]);
        let title = local(&p["title"]);
        let desc = local(&p["description"]);
        let value = &draft[key];
        let field = match text(&p["kind"]) {
            "choice" => {
                let opts = p["choices"].as_array().unwrap();
                let names: Vec<_> = opts.iter().map(|o| local(&o["title"])).collect();
                choice(
                    &group,
                    title,
                    &names,
                    opts.iter().map(|o| text(&o["value"]).into()).collect(),
                    value,
                    opts.iter()
                        .map(|o| local(&o["description"]).to_owned())
                        .collect(),
                )
            }
            "integer" => {
                let low = p["minimum"].as_f64().unwrap();
                let high = p["maximum"].as_f64().unwrap();
                let spin = gtk::SpinButton::with_range(low, high, 1.);
                spin.set_value(value.parse().unwrap_or(low));
                spin.set_valign(gtk::Align::Center);
                spin.set_tooltip_text(Some(&format!("{low}–{high}")));
                let row = adw::ActionRow::builder()
                    .title(title)
                    .subtitle(desc)
                    .use_markup(false)
                    .activatable_widget(&spin)
                    .build();
                row.add_suffix(&spin);
                group.add(&row);
                Field::Number(spin)
            }
            kind => {
                let kind = if matches!(id, "snapshot.save" | "snapshot.save-all")
                    && matches!(kind, "path" | "absolute_path")
                {
                    "save"
                } else {
                    kind
                };
                let field = entry(&group, title, kind, value);
                if let Field::Text(row) = &field {
                    row.set_tooltip_text(Some(desc))
                }
                if !desc.is_empty() {
                    let note = label(desc);
                    note.add_css_class("caption");
                    group.add(&note)
                }
                field
            }
        };
        fields.insert(key.to_owned(), field);
    }
    if id == "charge.thresholds" {
        if let (Some(Field::Number(a)), Some(Field::Number(b))) =
            (fields.get("start"), fields.get("end"))
        {
            body.append(&limits::slider(a, b))
        }
    }
    fields
}
