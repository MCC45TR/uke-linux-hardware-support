// SPDX-License-Identifier: MIT
use super::*;
use adw::gio;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
use ukectl::tui::{Entry, Execution, Parameters, Query, Review};
mod smoke;

type Section = (String, String, String, Vec<String>);
fn sections() -> Vec<Section> {
    serde_json::from_str(include_str!("sections.json")).expect("sections")
}
fn tools(sections: &[Section]) -> Vec<Tool> {
    let rows: Vec<Value> = serde_json::from_str(include_str!("tools.json")).expect("tools");
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let section = row[0].as_u64().unwrap() as usize;
            Tool {
                index,
                section: section as i32,
                group: sections[section].0.clone(),
                title: text(&row[1]).into(),
                command: serde_json::from_value(row[2].clone()).unwrap(),
                review: row[3].as_bool().unwrap_or(false),
                detail: text(&row[4]).into(),
            }
        })
        .collect()
}
struct Client {
    catalog: Catalog,
    mode: Mode,
    fixture: Option<Fixture>,
    sections: Vec<Section>,
    tools: Rc<Vec<Tool>>,
}
impl Client {
    fn new(path: Option<&str>, read_only: bool) -> Result<Self, String> {
        let catalog = Catalog::load()?;
        let fixture = path
            .map(|p| Fixture::load(Path::new(p), &catalog))
            .transpose()?;
        let mode = if fixture.is_some() {
            Mode::Fixture
        } else if read_only {
            Mode::ReadOnly
        } else {
            Mode::Live
        };
        let sections = sections();
        let tools = Rc::new(tools(&sections));
        Ok(Self {
            catalog,
            fixture,
            mode,
            sections,
            tools,
        })
    }
    fn plan(&self, id: &str, params: &Parameters) -> Result<Review, String> {
        let review = self.catalog.review(id, params)?;
        if id == "sensors.sample" {
            let s = &review.values()["source"];
            if s.is_empty()
                || s.len() > 256
                || s.starts_with('-')
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_.:-".contains(&b))
            {
                return Err("Select a source from the sensor inventory.".into());
            }
        }
        Ok(review)
    }
    fn launch(&self, review: &Review, phrase: &str) -> Result<(), String> {
        let plan = self.plan(review.action_id(), review.values())?;
        if self.mode != Mode::Live
            || unsafe { libc::geteuid() } == 0
            || plan.admit(self.mode, lang(), phrase, true)? != Execution::Terminal
        {
            return Err("Terminal continuation disabled.".into());
        }
        let mut args = if tools::executable("/usr/bin/gnome-terminal") {
            vec!["/usr/bin/gnome-terminal", "--wait", "--"]
        } else if tools::executable("/usr/bin/konsole") {
            vec!["/usr/bin/konsole", "--separate", "-e"]
        } else {
            return Err("Install GNOME Terminal or Konsole.".into());
        };
        let helper = "/usr/libexec/uke-control/frontend-request";
        if !tools::executable(helper) {
            return Err("Install the matching Uke Control frontend helper.".into());
        }
        args.extend([helper, plan.action_id()]);
        let params = handoff(&plan);
        args.extend(params.iter().map(String::as_str));
        let argv: Vec<_> = args.iter().map(std::ffi::OsStr::new).collect();
        gio::Subprocess::newv(
            &argv,
            gio::SubprocessFlags::STDOUT_SILENCE | gio::SubprocessFlags::STDERR_SILENCE,
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}
// frontend-request 3.82.x translates the old wire value to Dev.
fn handoff(plan: &Review) -> Vec<String> {
    plan.values()
        .iter()
        .map(|(key, value)| {
            if matches!(plan.action_id(), "channel.set" | "channel.preview")
                && key == "channel"
                && value == "dev"
            {
                "channel=unstable".into()
            } else {
                format!("{key}={value}")
            }
        })
        .collect()
}

struct View {
    client: Rc<Client>,
    owner: glib::WeakRef<adw::ApplicationWindow>,
    split: adw::OverlaySplitView,
    scroll: gtk::ScrolledWindow,
    title: adw::WindowTitle,
    back: gtk::Button,
    section: Cell<usize>,
    trail: RefCell<Vec<String>>,
    fields: RefCell<forms::Fields>,
    drafts: RefCell<BTreeMap<String, Parameters>>,
    results: RefCell<BTreeMap<String, Rc<Entry>>>,
    pending: Rc<Cell<bool>>,
    cancel: RefCell<Option<gio::Cancellable>>,
    controls: RefCell<Option<Controls>>,
}
#[derive(Clone)]
struct Controls {
    run: gtk::Button,
    stop: gtk::Button,
    status: gtk::Label,
    output: gtk::Box,
}
impl Controls {
    fn busy(&self, busy: bool) {
        self.run.set_sensitive(!busy);
        self.stop.set_visible(busy)
    }
    fn render(&self, result: &Entry) {
        self.busy(false);
        let summary = if result.cancelled {
            tr("Cancelled", "İptal edildi")
        } else if result.timed_out {
            "Timed out"
        } else if result.truncated {
            "Output limit reached"
        } else if result.status != 0 {
            tr("Unavailable", "Kullanılamıyor")
        } else {
            tr("Observation received", "Okuma tamamlandı")
        };
        self.status.set_text(&format!(
            "{summary} · {} ms · exit {}",
            result.elapsed_ms, result.status
        ));
        while let Some(child) = self.output.first_child() {
            self.output.remove(&child)
        }
        if result.output.is_empty() {
            self.output.append(&label(
                "No observation data was returned. Missing readings remain unknown.",
            ));
        } else {
            let formatted =
                |raw| ukectl::tui::display::result(&result.output, lang(), raw).replace('\0', "�");
            let summary = label(&formatted(false));
            summary.set_selectable(true);
            summary.add_css_class("body");
            self.output.append(&summary);
            let raw = gtk::Expander::new(Some(tr("Raw observation", "Ham çıktı")));
            raw.connect_expanded_notify({
                let bytes = result.output.clone();
                move |exp| {
                    if exp.is_expanded() && exp.child().is_none() {
                        let value = label(
                            &ukectl::tui::display::result(&bytes, lang(), true).replace('\0', "�"),
                        );
                        value.set_selectable(true);
                        value.add_css_class("monospace");
                        exp.set_child(Some(&value))
                    }
                }
            });
            self.output.append(&raw);
        }
        if !result.error.is_empty() {
            let error = label(&ukectl::tui::text::sanitize(&result.error).replace('\0', "�"));
            error.set_selectable(true);
            error.add_css_class("error");
            self.output.append(&label("Provider / execution error"));
            self.output.append(&error)
        }
        let refresh = gtk::Button::with_label(tr("Refresh observation", "Yeniden oku"));
        let button = self.run.downgrade();
        refresh.connect_clicked(move |_| {
            if let Some(b) = button.upgrade().filter(|b| b.is_sensitive()) {
                b.emit_clicked()
            }
        });
        self.output.append(&refresh);
    }
}
fn heading(body: &gtk::Box, title: &str, subtitle: &str) {
    let main = label(title);
    main.add_css_class("title-1");
    body.append(&main);
    let sub = label(subtitle);
    sub.add_css_class("dim-label");
    body.append(&sub)
}
fn title(a: &Value) -> &str {
    if turkish() {
        return local(&a["title"]);
    }
    match text(&a["id"]) {
        "status" => "Device status",
        "overview.battery" => "Battery",
        "charge.mode" => "Charging policy",
        "charge.limit" => "Charge limit",
        "desktop.rotation" => "Automatic rotation",
        "desktop.brightness" => "Automatic brightness",
        "flashlight.state" => "Flashlight",
        "flashlight.level" => "Flashlight brightness",
        "led.color" => "Notification light color",
        "microphone.select" => "Preferred microphone",
        _ => local(&a["title"]),
    }
}
impl View {
    fn id(&self) -> Option<String> {
        self.trail.borrow().last().cloned()
    }
    fn leave(&self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel()
        }
        if let Some(id) = self.id() {
            self.drafts
                .borrow_mut()
                .insert(id, forms::values(&self.fields.borrow()));
        }
        self.fields.take();
        self.controls.take();
    }
    fn show(&self, body: &gtk::Box, title: &str, action: bool) {
        self.title.set_subtitle(title);
        self.back.set_sensitive(action);
        let clamp = adw::Clamp::builder()
            .maximum_size(900)
            .tightening_threshold(650)
            .child(body)
            .build();
        self.scroll.set_child(Some(&clamp));
        self.scroll.vadjustment().set_value(0.);
        if self.split.is_collapsed() {
            self.split.set_show_sidebar(false)
        }
    }
    fn section(self: &Rc<Self>, n: usize) {
        self.leave();
        self.trail.borrow_mut().clear();
        self.section.set(n);
        let Some(window) = self.owner.upgrade() else {
            return;
        };
        let (name, _, summary, ids) = &self.client.sections[n];
        let body = page();
        heading(&body, name, summary);
        let fixture = self.client.mode == Mode::Fixture;
        let restricted = self.client.mode != Mode::Live;
        if n == 10 {
            splash::append(&body, window.upcast_ref(), fixture, restricted, self.pending.clone());
        }
        if n == 0 {
            let card = adw::ActionRow::builder()
                .title(tr("Device status", "Cihaz durumu"))
                .subtitle(tr(
                    "Read current values and check which providers are available.",
                    "Güncel değerleri okuyun ve kullanılabilen sağlayıcıları görün.",
                ))
                .use_markup(false)
                .build();
            let read = gtk::Button::builder()
                .label(tr("Read status", "Durumu oku"))
                .css_classes(["suggested-action", "pill"])
                .valign(gtk::Align::Center)
                .build();
            let weak = Rc::downgrade(self);
            read.connect_clicked(move |_| {
                if let Some(v) = weak.upgrade() {
                    v.open("status", false);
                    v.request()
                }
            });
            card.add_suffix(&read);
            card.set_activatable_widget(Some(&read));
            let g = adw::PreferencesGroup::new();
            g.add(&card);
            body.append(&g);
        }
        if !restricted && matches!(n, 0 | 7) {
            encryption::append(&body, window.upcast_ref(), self.pending.clone())
        }
        append_tools(
            window.upcast_ref(),
            &body,
            n as i32,
            self.client.tools.clone(),
            fixture,
            restricted,
            tools::open,
        );
        if !fixture && n == 11 {
            tools::runtime(&body)
        }
        if n != 9 {
            let search = gtk::SearchEntry::builder()
                .placeholder_text(if n == 12 {
                    tr("Search all actions", "Tüm işlemlerde ara")
                } else {
                    tr("Filter this page", "Sayfada ara")
                })
                .build();
            body.append(&search);
            let list = gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .css_classes(["boxed-list"])
                .build();
            list.set_placeholder(Some(
                &adw::StatusPage::builder()
                    .title(tr("No results", "Sonuç yok"))
                    .icon_name("system-search-symbolic")
                    .build(),
            ));
            let catalog = &self.client.catalog;
            let entries = if n == 12 {
                catalog.search("", lang()).unwrap()
            } else {
                ids.iter().map(|id| catalog.action(id).unwrap()).collect()
            };
            let mut terms = vec![];
            for action in entries {
                let id = text(&action["id"]).to_owned();
                let description = local(&action["description"]);
                let row = adw::ActionRow::builder()
                    .use_markup(false)
                    .activatable(true)
                    .title(title(action))
                    .subtitle(description)
                    .subtitle_lines(2)
                    .tooltip_text(&id)
                    .build();
                row.add_suffix(&gtk::Image::from_icon_name(if action["effect"] == "read" {
                    "go-next-symbolic"
                } else {
                    "document-edit-symbolic"
                }));
                let weak = Rc::downgrade(self);
                terms.push(format!(
                    "{} {} {} {}",
                    id,
                    title(action),
                    action["title"],
                    action["description"]
                ));
                row.connect_activated(move |_| {
                    if let Some(v) = weak.upgrade() {
                        v.open(&id, false)
                    }
                });
                list.append(&row);
            }
            let query = search.downgrade();
            list.set_filter_func(move |row| {
                query.upgrade().is_some_and(|s| {
                    terms
                        .get(row.index() as usize)
                        .is_some_and(|t| matches(t, &s.text()))
                })
            });
            let results = list.downgrade();
            search.connect_search_changed(move |_| {
                if let Some(l) = results.upgrade() {
                    l.invalidate_filter()
                }
            });
            body.append(&list);
        }
        self.show(&body, name, false)
    }
    fn go_back(self: &Rc<Self>) {
        if self.id().is_none() {
            return;
        }
        self.leave();
        self.trail.borrow_mut().pop();
        if let Some(id) = self.id() {
            self.draw(&id)
        } else {
            self.section(self.section.get())
        }
    }
    fn open(self: &Rc<Self>, id: &str, related: bool) {
        if related {
            let old = forms::values(&self.fields.borrow());
            let mut draft = self.client.catalog.defaults(id).unwrap();
            for (k, v) in &mut draft {
                if let Some(value) = old.get(k) {
                    v.clone_from(value)
                }
            }
            self.drafts.borrow_mut().insert(id.to_owned(), draft);
        }
        self.leave();
        if !related {
            self.trail.borrow_mut().clear()
        }
        self.trail.borrow_mut().push(id.to_owned());
        self.draw(id);
    }
    fn draw(self: &Rc<Self>, id: &str) {
        let a = self.client.catalog.action(id).unwrap();
        let body = page();
        let read = a["effect"] == "read";
        let captured = a["presentation"] == "capture";
        heading(&body, title(a), local(&a["description"]));
        let technical = gtk::Expander::new(Some(tr("Technical details", "Teknik ayrıntılar")));
        let note = format!(
            "{id} · {} · {}\n{}",
            text(&a["access"]),
            text(&a["effect"]),
            text(&a["description"]["en"])
        );
        technical.set_child(Some(&label(&note)));
        body.append(&technical);
        let draft = self
            .drafts
            .borrow()
            .get(id)
            .cloned()
            .unwrap_or_else(|| self.client.catalog.defaults(id).unwrap());
        self.fields.replace(forms::build(&body, a, &draft));
        let toolbar = gtk::FlowBox::builder()
            .min_children_per_line(1)
            .max_children_per_line(3)
            .selection_mode(gtk::SelectionMode::None)
            .column_spacing(6)
            .row_spacing(6)
            .build();
        let run = gtk::Button::with_label(if captured {
            tr("Read current state", "Güncel durumu oku")
        } else if read {
            tr("Review terminal observation", "Uçbirim sorgusunu incele")
        } else {
            tr("Review request…", "İsteği incele…")
        });
        run.add_css_class("suggested-action");
        toolbar.insert(&run, -1);
        let weak = Rc::downgrade(self);
        run.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.request()
            }
        });
        for (key, name) in [
            (
                "inspect_action",
                tr("Inspect current state", "Durumu incele"),
            ),
            ("preview_action", tr("Preview request", "Önizleme")),
        ] {
            if let Some(target) = a[key].as_str().filter(|s| !s.is_empty()) {
                let button = gtk::Button::with_label(name);
                let weak = Rc::downgrade(self);
                let target = target.to_owned();
                button.connect_clicked(move |_| {
                    if let Some(v) = weak.upgrade() {
                        v.open(&target, true)
                    }
                });
                toolbar.insert(&button, -1);
            }
        }
        body.append(&toolbar);
        let stop = gtk::Button::with_label(tr("Stop reading", "Okumayı durdur"));
        stop.set_visible(false);
        body.append(&stop);
        let weak = Rc::downgrade(self);
        stop.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                if let Some(token) = v.cancel.borrow().as_ref() {
                    token.cancel()
                }
            }
        });
        let status = label(if captured {
            tr("No observation requested yet.", "Henüz okuma yapılmadı.")
        } else if self.client.mode != Mode::Live {
            tr(
                "Review only. Terminal continuation is disabled.",
                "Yalnızca inceleme. Uçbirimine geçiş kapalı.",
            )
        } else {
            "Review the request before continuing in a terminal."
        });
        body.append(&status);
        let output = gtk::Box::new(gtk::Orientation::Vertical, 12);
        body.append(&output);
        let controls = Controls {
            run,
            stop,
            status,
            output,
        };
        if let Some(e) = self.results.borrow().get(id) {
            controls.render(e)
        }
        self.controls.replace(Some(controls));
        self.show(&body, title(a), true);
    }
    fn request(self: &Rc<Self>) {
        if self.cancel.borrow().is_some() {
            return;
        }
        let Some(ui) = self.controls.borrow().clone() else {
            return;
        };
        let id = self.id().unwrap();
        let review = match self.client.plan(&id, &forms::values(&self.fields.borrow())) {
            Ok(r) => r,
            Err(e) => return ui.status.set_text(&e),
        };
        if review.capture_timeout().is_none() {
            self.review(review, &ui);
            return;
        }
        let token = gio::Cancellable::new();
        self.cancel.replace(Some(token.clone()));
        ui.busy(true);
        ui.status.set_text(tr("Reading…", "Okunuyor…"));
        let weak = Rc::downgrade(self);
        let client = self.client.clone();
        // Keep the main context alive while a closed window's query is reaped.
        let hold = self.owner.upgrade().and_then(|window| window.application())
            .map(|app| app.hold());
        glib::spawn_future_local(async move {
            let _hold = hold;
            let result = observe(&client, &review, &token).await;
            let Some(view) = weak.upgrade() else { return };
            if !view
                .cancel
                .borrow()
                .as_ref()
                .is_some_and(|c| c == &token)
            {
                return;
            }
            view.cancel.take();
            ui.busy(false);
            match result {
                Ok(entry) => {
                    ui.render(&entry);
                    view.results.borrow_mut().insert(id, Rc::new(entry));
                }
                Err(e) => ui.status.set_text(&e),
            }
        });
    }
    fn review(&self, review: Review, ui: &Controls) {
        let risk=match review.effect(){
            ukectl::tui::Effect::Maintenance=>"This operation can change storage or prepare a restart. Keep a backup and a tested external recovery route. The backend will ask for its own confirmations.",
            ukectl::tui::Effect::Publish=>"Check the destination and the report for personal information before publishing.",
            ukectl::tui::Effect::Packages=>"This request can install, remove or replace system packages.",
            ukectl::tui::Effect::LocalFile=>"This request writes a local file.",
            ukectl::tui::Effect::Device=>"This request changes device settings.",
            ukectl::tui::Effect::Read=>"This observation needs a terminal."
        };
        let Some(parent) = self.owner.upgrade() else {
            return;
        };
        let description = format!(
            "{risk}\n\n{} · {:?} · {:?}\n\n{}\n\n{}",
            review.action_id(),
            review.access(),
            review.effect(),
            ukectl::tui::text::command_arguments(review.arguments()),
            if self.client.mode == Mode::Live {
                "Continue in a terminal for authorization. Check the result there."
            } else {
                "Review only. Terminal continuation is disabled."
            }
        );
        let dialog = confirmation(
            tr("Review request", "İsteği incele"),
            &description,
            tr("Open terminal", "Uçbirimi aç"),
        );
        let phrase = review.confirmation(lang()).to_owned();
        let entry = gtk::Entry::new();
        let enabled = self.client.mode == Mode::Live;
        dialog.set_response_enabled("apply", enabled && phrase.is_empty());
        if !phrase.is_empty() {
            let extra = gtk::Box::new(gtk::Orientation::Vertical, 8);
            extra.append(&label(&format!("Type {phrase} to confirm.")));
            extra.append(&entry);
            dialog.set_extra_child(Some(&extra));
            let weak = dialog.downgrade();
            entry.connect_changed(move |input| {
                if let Some(d) = weak.upgrade() {
                    d.set_response_enabled("apply", enabled && input.text().as_str() == phrase)
                }
            });
        }
        let client = self.client.clone();
        let target = ui.status.downgrade();
        dialog.connect_response(Some("apply"), move |_, _| {
            if let Some(status) = target.upgrade().filter(|s| s.root().is_some()) {
                match client.launch(&review, &entry.text()) {
                    Ok(()) => status.set_text("Terminal opened. Verify completion there."),
                    Err(e) => status.set_text(&e),
                }
            }
        });
        dialog.present(Some(&parent));
    }
}
async fn observe(client: &Client, review: &Review, stop: &gio::Cancellable) -> Result<Entry, String> {
    if let Some(fixture) = &client.fixture {
        if review.admit(client.mode, lang(), "", false)? != Execution::Synthetic {
            return Err("Simulation required".into());
        }
        let mut entry = Entry::new(review);
        let start = Instant::now();
        if let Some(data) = fixture.result(review.action_id()) {
            if !data.delay.is_zero() && !stop.is_cancelled() {
                let timer = glib::timeout_future(data.delay);
                let _ = gio::CancellableFuture::new(timer, stop.clone()).await;
            }
            if stop.is_cancelled() {
                entry.cancelled = true;
                entry.status = 130
            } else {
                entry.status = data.status.into();
                entry.output = data.output.as_bytes().into();
                entry.error = data.error.as_bytes().into()
            }
        } else {
            entry.status = 69;
            entry.error = b"No sample supplied. No command was executed.".to_vec()
        }
        entry.running = false;
        entry.elapsed_ms = start.elapsed().as_millis() as u64;
        return Ok(entry);
    }
    let (listener, signal) = std::os::unix::net::UnixStream::pair()
        .map_err(|e| format!("Cannot prepare query cancellation: {e}"))?;
    // Closing the peer wakes the worker even if both command pipes are quiet.
    let handler = stop.connect_cancelled(move |_| drop(signal));
    let (review, mode, language) = (review.clone(), client.mode, lang());
    let cancelled = stop.clone();
    let result = gio::spawn_blocking(move || {
        if cancelled.is_cancelled() {
            let mut entry = Entry::new(&review);
            entry.running = false;
            entry.cancelled = true;
            entry.status = 130;
            return Ok(entry);
        }
        Query::start(&review, mode, language)?.wait_gtk(listener)
    })
    .await;
    if let Some(handler) = handler {
        stop.disconnect_cancelled(handler);
    }
    result.map_err(|_| "Query worker failed".to_owned())?
}
fn window(app: &adw::Application, client: Rc<Client>, start: Option<&str>) -> Rc<View> {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Uke Control")
        .icon_name("org.uke.Control.Gtk")
        .default_width(1100)
        .default_height(790)
        .width_request(360)
        .height_request(400)
        .build();
    let sidebar = gtk::ListBox::builder()
        .css_classes(["navigation-sidebar"])
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    for (title, icon, _, _) in &client.sections {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.set_margin_top(9);
        row.set_margin_bottom(9);
        row.set_margin_start(8);
        row.set_margin_end(8);
        row.append(&gtk::Image::from_icon_name(icon));
        row.append(&gtk::Label::new(Some(title)));
        sidebar.append(&row)
    }
    let side = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&sidebar)
        .build();
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    let split = adw::OverlaySplitView::builder()
        .sidebar(&side)
        .content(&scroll)
        .min_sidebar_width(246.)
        .max_sidebar_width(290.)
        .build();
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let title = adw::WindowTitle::new("Uke Control", "");
    header.set_title_widget(Some(&title));
    let toggle = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-symbolic")
        .tooltip_text(tr("Show sections", "Bölümler"))
        .build();
    split
        .bind_property("show-sidebar", &toggle, "active")
        .bidirectional()
        .sync_create()
        .build();
    let back = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text(tr("Back", "Geri"))
        .build();
    header.pack_start(&toggle);
    header.pack_start(&back);
    let info = gtk::Button::builder()
        .icon_name("help-about-symbolic")
        .tooltip_text(tr("About", "Hakkında"))
        .build();
    info.connect_clicked(|b| about(b.upcast_ref()));
    header.pack_end(&info);
    toolbar.add_top_bar(&header);
    if client.mode != Mode::Live {
        let message = if client.mode == Mode::Fixture {
            tr(
                "Simulation · Live tools and changes are disabled",
                "Simülasyon · Canlı araçlar ve değişiklikler kapalı",
            )
        } else {
            tr(
                "Read only · Changes are disabled",
                "Salt okunur · Değişiklikler kapalı",
            )
        };
        toolbar.add_top_bar(&adw::Banner::builder().title(message).revealed(true).build());
    }
    toolbar.set_content(Some(&split));
    window.set_content(Some(&toolbar));
    let bp = adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 800sp").unwrap());
    bp.add_setters(&[(&split, "collapsed", true), (&split, "show-sidebar", false)]);
    window.add_breakpoint(bp);
    let view = Rc::new(View {
        owner: window.downgrade(),
        client,
        split,
        scroll,
        title,
        back,
        section: Cell::new(0),
        trail: RefCell::default(),
        fields: RefCell::default(),
        drafts: RefCell::default(),
        results: RefCell::default(),
        pending: Rc::default(),
        cancel: RefCell::default(),
        controls: RefCell::default(),
    });
    let weak = Rc::downgrade(&view);
    view.back.connect_clicked(move |_| {
        if let Some(v) = weak.upgrade() {
            v.go_back()
        }
    });
    let weak = Rc::downgrade(&view);
    sidebar.connect_row_activated(move |_, row| {
        if let Some(v) = weak.upgrade() {
            v.section(row.index() as usize)
        }
    });
    let controller = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&view);
    controller.connect_key_pressed(move |_, key, _, mods| {
        if let Some(v) = weak.upgrade() {
            if key == gtk::gdk::Key::q && mods.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                if let Some(w) = v.owner.upgrade() {
                    w.close()
                }
                return glib::Propagation::Stop;
            }
            if key == gtk::gdk::Key::Escape {
                if v.split.is_collapsed() && v.split.shows_sidebar() {
                    v.split.set_show_sidebar(false)
                } else {
                    v.go_back()
                }
                return glib::Propagation::Stop;
            }
        }
        glib::Propagation::Proceed
    });
    window.add_controller(controller);
    let on_close = view.clone();
    window.connect_close_request(move |_| {
        on_close.leave();
        glib::Propagation::Proceed
    });
    let section = start
        .map(|id| {
            if id == "splash" { return 10; }
            view.client
                .sections
                .iter()
                .position(|s| s.3.iter().any(|item| item == id))
                .unwrap_or(12)
        })
        .unwrap_or(0);
    sidebar.select_row(sidebar.row_at_index(section as i32).as_ref());
    view.section.set(section);
    if let Some(id) = start.filter(|id| *id != "splash") {
        view.open(id, false)
    } else {
        view.section(section)
    }
    window.present();
    view
}
pub(super) fn run(
    path: Option<&str>,
    start: Option<String>,
    read_only: bool,
    smoke: bool,
) -> Result<u8, String> {
    let client = Rc::new(Client::new(path, read_only)?);
    if let Some(id) = start.as_deref().filter(|id| *id != "splash") {
        client.catalog.action(id)?;
    }
    let app = adw::Application::builder()
        .application_id("org.uke.Control.Gtk")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let status = Rc::new(Cell::new(u8::from(smoke)));
    let outcome = status.clone();
    app.connect_activate(move|app|{
        let view=window(app,client.clone(),start.as_deref());
        if smoke{
            let status=outcome.clone();
            glib::spawn_future_local(async move{
                match smoke::test(&view).await{
                    Ok(()) => {
                        if view.client.mode == Mode::Fixture {
                            println!("GTK smoke passed · 13 sections, 143 actions, guarded review and asynchronous reads");
                        } else {
                            println!("GTK smoke passed · read-only charging status");
                        }
                        status.set(0)
                    }
                    Err(e)=>eprintln!("GTK smoke failed: {e}")
                }
                if let Some(w)=view.owner.upgrade(){w.close()}
            });
        }
    });
    let code = app.run_with_args(&["uke-control-gtk"]);
    Ok(if code == glib::ExitCode::SUCCESS {
        status.get()
    } else {
        1
    })
}
#[cfg(test)]
mod tests;
