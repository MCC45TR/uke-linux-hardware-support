// SPDX-License-Identifier: MIT
mod app;
mod audio;
mod encryption;
mod forms;
mod helper;
#[path = "../../shared/secret.rs"]
mod secret;
#[path = "../../shared/system.rs"]
mod system;
mod tools;
use std::rc::Rc;
use ukectl::tui::{Catalog, Fixture, Language, Mode};
mod accessories;
mod limits;
#[path = "../../native/src/live_floor.rs"]
mod live_floor;
mod refresh;
mod report;
mod splash;
use adw::{glib, gtk, prelude::*};
use serde_json::Value;
use std::io::Read;

type Open = fn(&gtk::Widget, &Tool, bool);
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone)]
struct Tool {
    command: Vec<String>,
    index: usize,
    section: i32,
    group: String,
    title: String,
    detail: String,
    review: bool,
}

fn permitted(fixture: bool, restricted: bool, review: bool) -> bool {
    !fixture && !(restricted && review)
}

fn turkish() -> bool {
    glib::language_names()
        .iter()
        .next()
        .is_some_and(|s| s.as_str().starts_with("tr"))
}

fn tr(english: &'static str, turkish_text: &'static str) -> &'static str {
    if turkish() {
        turkish_text
    } else {
        english
    }
}

fn keywords(group: i32) -> &'static str {
    match group {
        0 => "cihaz klavye oturum erişilebilirlik kimlik",
        1 => "pil geçmiş şarj enerji güç",
        2 => "ekran yansıtma beyaz dengesi dokunma görüntü parlaklık",
        3 => "ışık bildirim renk desen fener",
        4 => "bağlantı ağ uzak masaüstü koruma",
        5 => "etiket okuyucu kızılötesi",
        6 => "ses mikrofon çıkış kulaklık oynatma dönüştürme",
        7 => "disk bellek takas arşiv kopya depolama",
        8 => "çekirdek işlemci grafik sıcaklık frekans sınır açılış",
        9 => "uygulama android kurulum kısayol yapay zekâ zeka model",
        10 => "sistem güncelleme yenilikler",
        11 => "destek hata tanılama rapor kurtarma",
        _ => "",
    }
}

fn matches(text: &str, query: &str) -> bool {
    let fold = |s: &str| s.replace('İ', "i").to_lowercase();
    let haystack = fold(text);
    fold(query)
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

#[derive(Clone)]
struct Access {
    owner: glib::WeakRef<gtk::Widget>,
    fixture: bool,
    restricted: bool,
    open: Open,
}
impl Access {
    fn allowed(&self, tool: &Tool) -> bool {
        permitted(self.fixture, self.restricted, tool.review)
    }

    fn activate(&self, tool: &Tool) {
        if self.allowed(tool) {
            if let Some(parent) = self.owner.upgrade() {
                (self.open)(&parent, tool, self.restricted);
            }
        }
    }
}

fn browse(access: Access, tools: std::rc::Rc<Vec<Tool>>) {
    let Some(owner) = access.owner.upgrade() else {
        return;
    };
    let dialog = adw::Dialog::builder()
        .title(tr("Find a tool", "Araç bul"))
        .content_width(580)
        .content_height(680)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search tools and topics", "Araç ve konu ara"))
        .margin_start(14)
        .margin_end(14)
        .margin_bottom(12)
        .build();
    toolbar.add_top_bar(&search);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .margin_top(8)
        .margin_bottom(20)
        .margin_start(14)
        .margin_end(14)
        .css_classes(["boxed-list"])
        .build();
    let empty = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title(tr("No matching tools", "Eşleşen araç yok"))
        .build();
    list.set_placeholder(Some(&empty));
    let mut terms = Vec::new();
    for tool in tools.iter() {
        let row = adw::ActionRow::builder()
            .title(&tool.title)
            .subtitle(&tool.group)
            .use_markup(false)
            .activatable(true)
            .sensitive(access.allowed(tool))
            .build();
        row.add_suffix(&gtk::Image::from_icon_name(if tool.review {
            "document-edit-symbolic"
        } else {
            "go-next-symbolic"
        }));
        if !tool.detail.is_empty() {
            row.set_tooltip_text(Some(&tool.detail));
        }
        terms.push(format!(
            "{} {} {} {}",
            tool.title,
            tool.group,
            tool.detail,
            keywords(tool.section)
        ));
        let dialog = dialog.downgrade();
        let index = tool.index;
        let actions = tools.clone();
        let access = access.clone();
        row.connect_activated(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
            access.activate(&actions[index]);
        });
        list.append(&row);
    }
    let query = search.downgrade();
    list.set_filter_func(move |row| {
        query.upgrade().is_some_and(|s| {
            terms
                .get(row.index() as usize)
                .is_some_and(|text| matches(text, s.text().as_str()))
        })
    });
    let results = list.downgrade();
    search.connect_search_changed(move |_| {
        if let Some(results) = results.upgrade() {
            results.invalidate_filter();
        }
    });
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();
    toolbar.set_content(Some(&scroll));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(&owner));
    search.grab_focus();
}

fn append_tools(
    owner: &gtk::Widget,
    body: &gtk::Box,
    section: i32,
    tools: Rc<Vec<Tool>>,
    fixture: bool,
    restricted: bool,
    open: Open,
) {
    let access = Access {
        owner: owner.downgrade(),
        fixture,
        restricted,
        open,
    };
    if section == 0 || section == 12 {
        let find = adw::ButtonContent::builder()
            .icon_name("system-search-symbolic")
            .label(tr("Find a tool", "Araç bul"))
            .build();
        let button = gtk::Button::builder()
            .child(&find)
            .halign(gtk::Align::Start)
            .build();
        let tools = tools.clone();
        let access = access.clone();
        button.connect_clicked(move |_| browse(access.clone(), tools.clone()));
        body.append(&button);
    }
    if section == 0 && !fixture {
        accessories::append(&body);
    }
    if section == 2 && !fixture {
        refresh::append(&body, restricted);
    }
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(6)
        .row_spacing(6)
        .homogeneous(true)
        .build();
    for tool in tools.iter().filter(|t| t.section == section) {
        let label = gtk::Label::builder()
            .label(&tool.title)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build();
        let button = gtk::Button::builder()
            .child(&label)
            .sensitive(access.allowed(tool))
            .build();
        if !tool.detail.is_empty() {
            button.set_tooltip_text(Some(&tool.detail));
        }
        let actions = tools.clone();
        let index = tool.index;
        let access = access.clone();
        button.connect_clicked(move |_| access.activate(&actions[index]));
        grid.insert(&button, -1);
    }
    if grid.first_child().is_some() {
        body.append(&grid);
    }
}

fn about(parent: &gtk::Widget) {
    adw::AboutDialog::builder()
        .application_name("Uke Control")
        .application_icon("org.uke.Control.Gtk")
        .version(VERSION)
        .license_type(gtk::License::MitX11)
        .comments(tr(
            "Device settings for Uke Linux",
            "Uke Linux cihaz ayarları",
        ))
        .build()
        .present(Some(parent));
}

fn feed() -> Option<Value> {
    let file = std::fs::File::open("/usr/share/uke-control-gtk/changelog.json").ok()?;
    serde_json::from_reader(file.take(2 * 1024 * 1024)).ok()
}

fn news(body: &gtk::Box) {
    let group = adw::PreferencesGroup::builder()
        .title(format!("Uke Control GTK {VERSION}"))
        .description(tr(
            "Find tools across categories in English or Turkish. Look under Status or Advanced.",
            "Durum veya Gelişmiş sayfasından tüm kategorilerde Türkçe ve İngilizce araç arayın.",
        ))
        .build();
    body.append(&group);
    let Some(feed) = feed() else { return };
    for (key, title) in [
        ("kernel_releases", tr("Kernel", "Çekirdek")),
        ("entries", tr("Shared controls", "Ortak denetimler")),
    ] {
        let Some(entries) = feed[key].as_array() else {
            continue;
        };
        let group = adw::PreferencesGroup::builder().title(title).build();
        for item in entries.iter().take(30) {
            let Some(version) = item["version"].as_str() else {
                continue;
            };
            let row = adw::ExpanderRow::builder()
                .title(version)
                .use_markup(false)
                .subtitle(item["summary"].as_str().unwrap_or_default())
                .build();
            for change in item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                row.add_row(
                    &adw::ActionRow::builder()
                        .title(change)
                        .use_markup(false)
                        .build(),
                );
            }
            group.add(&row);
        }
        body.append(&group);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tool_search() {
        assert!(matches("Sound Audio priorities ses", "SES prio"));
        assert!(matches(keywords(2), "BEYAZ DENGESİ"));
        assert!(matches(keywords(9), "yapay zeka"));
        assert!(!matches(keywords(9), "beyaz"));
    }
    #[test]
    fn access_modes() {
        for review in [true, false] {
            assert!(!permitted(true, false, review));
            assert!(!permitted(true, true, review));
            assert!(permitted(false, false, review));
            assert_eq!(permitted(false, true, review), !review);
        }
    }
}

#[cfg(test)]
mod widgets {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SELECTED: AtomicUsize = AtomicUsize::new(usize::MAX);
    fn open(_: &gtk::Widget, tool: &Tool, _: bool) {
        SELECTED.store(tool.index, Ordering::Relaxed);
    }
    pub(super) fn find<T: IsA<gtk::Widget>>(root: &gtk::Widget) -> Option<T> {
        if let Ok(widget) = root.clone().downcast::<T>() {
            return Some(widget);
        }
        let mut child = root.first_child();
        while let Some(widget) = child {
            if let Some(found) = find::<T>(&widget) {
                return Some(found);
            }
            child = widget.next_sibling();
        }
        None
    }
    #[test]
    #[ignore = "Requires a graphical session"]
    fn browse_and_choose() {
        adw::init().unwrap();
        super::refresh::check_controls();
        super::tools::check_audio_controls();
        super::report::check_controls();
        let window = adw::Window::new();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        window.set_content(Some(&content));
        window.present();
        let rows = [("Battery", 1, true), ("White balance", 2, false)]
            .into_iter()
            .enumerate()
            .map(|(index, (title, section, review))| Tool {
                index,
                title: title.into(),
                section,
                review,
                group: String::new(),
                detail: String::new(),
                command: vec![],
            })
            .collect();
        append_tools(
            window.upcast_ref(),
            &content,
            12,
            Rc::new(rows),
            false,
            true,
            open,
        );
        content
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        let dialog = window.visible_dialog().unwrap();
        let list = find::<gtk::ListBox>(dialog.upcast_ref()).unwrap();
        let search = find::<gtk::SearchEntry>(dialog.upcast_ref()).unwrap();
        assert!(!list.row_at_index(0).unwrap().is_sensitive());
        search.set_text("beyaz");
        search.emit_by_name::<()>("search-changed", &[]);
        assert!(!list.row_at_index(0).unwrap().is_child_visible());
        let result = list
            .row_at_index(1)
            .unwrap()
            .downcast::<adw::ActionRow>()
            .unwrap();
        assert!(result.is_child_visible());
        result.emit_by_name::<()>("activated", &[]);
        assert_eq!(SELECTED.load(Ordering::Relaxed), 1);
        window.close();
    }
}
fn lang() -> Language {
    if turkish() {
        Language::Turkish
    } else {
        Language::English
    }
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn local(v: &Value) -> &str {
    let s = lang().field(v);
    if s.is_empty() {
        text(&v["en"])
    } else {
        s
    }
}
fn label(s: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(s)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(0.)
        .build()
}
fn page() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(16)
        .margin_top(18)
        .margin_bottom(28)
        .margin_start(20)
        .margin_end(20)
        .build()
}
fn notice(owner: &gtk::Widget, title: &str, body: &str) {
    let dialog = adw::AlertDialog::new(Some(title), Some(body));
    dialog.add_response("ok", tr("Close", "Kapat"));
    dialog.present(Some(owner));
}
fn confirmation(title: &str, message: &str, action: &str) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::new(Some(title), Some(message));
    dialog.set_body_use_markup(false);
    dialog.add_response("cancel", tr("Cancel", "Vazgeç"));
    dialog.add_response("apply", action);
    dialog.set_response_appearance("apply", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog
}
fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut fixture, mut start, mut read_only, mut smoke) = (None, None, false, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--fixture" if args.len() > 0 => fixture = args.next(),
            "--start" if args.len() > 0 => start = args.next(),
            "--read-only" => read_only = true,
            "--smoke-test" => smoke = true,
            "--version" => {
                println!("Uke Control GTK {VERSION}");
                return 0.into();
            }
            "--help" => {
                println!("Usage: uke-control-gtk [--fixture FILE] [--read-only] [--start ACTION] [--version] [--list-actions] [--smoke-test]");
                return 0.into();
            }
            "--list-actions" => {
                let c = Catalog::load().expect("embedded catalog");
                for a in c.search("", lang()).unwrap() {
                    println!("{}", text(&a["id"]))
                }
                return 0.into();
            }
            _ => {
                eprintln!("Unknown or incomplete option: {arg}");
                return 64.into();
            }
        }
    }
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("Run Uke Control GTK as a normal session user.");
        return 77.into();
    }
    match app::run(fixture.as_deref(), start, read_only || smoke, smoke) {
        Ok(code) => code.into(),
        Err(e) => {
            eprintln!("Uke Control GTK: {e}");
            65.into()
        }
    }
}
