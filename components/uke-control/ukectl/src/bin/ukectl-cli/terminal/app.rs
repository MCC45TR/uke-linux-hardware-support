// SPDX-License-Identifier: MIT

mod screen;

use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};
use ukectl::tui::{
    menu::{self, Item},
    run_terminal,
    terminal::{Event, Key, PointerEvent, PointerKind, Terminal},
    text,
    touch::{Gesture, Rect, Touch},
    Catalog, Entry, Execution, Fixture, Language, Mode, Options, Parameters, Query, Review,
};

#[derive(Clone)]
enum View {
    Menu(String),
    Searches(String),
    Favorites,
    Guide(String),
    Form(String),
    Choices(String, usize),
    ChoiceInfo(String, usize, usize),
    Review(Review, String),
    Input(Edit),
    Result(u64, bool),
    History,
    Help,
}

#[derive(Clone)]
enum EditTarget { Parameter(String, usize), Search, Confirmation, Receipt(u64), Find(u64) }

#[derive(Clone)]
struct Edit {
    target: EditTarget,
    value: Vec<char>,
    caret: usize,
    touch: bool,
    shift: bool,
    symbols: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Command {
    Back, Forward, Home, Search, History, Help, Favorites, Select(usize), Scroll(i32),
    Details, Inspect, Preview, Review, Active, Cancel, Raw, Save, Find, Confirm,
    Insert(char), Erase, Clear, Shift, Symbols, Keyboard, MoveCaret(i32), Step(i32),
}

struct Page {
    view: View,
    selected: usize,
    top: usize,
    scroll: usize,
    details: bool,
}

impl Page {
    fn new(view: View) -> Self {
        Self { view, selected: 0, top: 0, scroll: 0, details: false }
    }
}

enum Work {
    Real(Query),
    Synthetic { entry: Entry, ready: Instant, status: i32 },
}

struct Row {
    title: String,
    subtitle: String,
}

pub struct App {
    terminal: Terminal,
    catalog: Catalog,
    fixture: Option<Fixture>,
    language: Language,
    mode: Mode,
    page: Page,
    stack: Vec<Page>,
    drafts: BTreeMap<String, Parameters>,
    favorites: BTreeSet<String>,
    history: VecDeque<(u64, Entry)>,
    work: Option<(u64, Work)>,
    sequence: u64,
    notice: String,
    find: String,
    hits: Vec<(Rect, Command)>,
    touch: Touch<Command>,
    drag_cells: i32,
    scroll_limit: usize,
}

impl App {
    pub fn new(options: Options, terminal: Terminal) -> Result<Self, String> {
        let catalog = Catalog::load()?;
        let mode = Mode::session(&options);
        let fixture = options.fixture.as_deref().map(|path| Fixture::load(path, &catalog)).transpose()?;
        let start = catalog.start(&options.start)?;
        let trail: Vec<_> = start.trail.iter().map(|menu| menu.id.to_owned()).collect();
        let start_action = start.action.map(|action| action["id"].as_str().unwrap_or("").to_owned());
        let topic = start.topic;
        let mut app = Self {
            terminal, catalog, fixture, language: options.language, mode,
            page: Page::new(View::Menu("home".into())), stack: Vec::new(), drafts: BTreeMap::new(),
            favorites: BTreeSet::new(), history: VecDeque::new(), work: None, sequence: 0,
            notice: String::new(), find: String::new(), hits: Vec::new(), touch: Touch::new(),
            scroll_limit: 0, drag_cells: 0,
        };
        for id in trail { app.push(View::Menu(id))?; }
        if let Some(id) = start_action { app.guide(id, topic)?; }
        Ok(app)
    }

    fn tr<'a>(&self, en: &'a str, tr: &'a str) -> &'a str { self.language.choose(en, tr) }
    fn action(&self, id: &str) -> &Value { self.catalog.action(id).expect("admitted action") }
    fn title(&self, id: &str) -> &str { self.language.field(&self.action(id)["title"]) }
    fn parameters(&self, id: &str) -> &[Value] { self.action(id)["parameters"].as_array().expect("action parameters") }

    fn push(&mut self, view: View) -> Result<(), String> {
        if self.stack.len() >= 64 { return Err("Navigation limit reached; go back first".into()); }
        self.stack.push(std::mem::replace(&mut self.page, Page::new(view)));
        self.changed();
        Ok(())
    }

    fn changed(&mut self) { self.touch.invalidate(); self.drag_cells = 0; self.hits.clear(); self.notice.clear(); }

    fn back(&mut self) {
        if let Some(page) = self.stack.pop() {
            self.page = page;
            self.changed();
        } else {
            self.notice = self.tr("At Categories. Use Quit or q to exit.", "Kategorilerdesiniz. Çıkmak için Çıkış veya q kullanın.").into();
        }
    }

    fn guide(&mut self, id: String, topic: Option<&str>) -> Result<(), String> {
        if !self.drafts.contains_key(&id) { self.drafts.insert(id.clone(), self.catalog.defaults(&id)?); }
        if let Some(topic) = topic { self.drafts.get_mut(&id).unwrap().insert("topic".into(), topic.into()); }
        self.push(View::Guide(id))
    }

    fn menu_items(&self, view: &View) -> Result<Vec<Item<'_>>, String> {
        match view {
            View::Menu(id) => self.catalog.items(id),
            View::Searches(query) => Ok(self.catalog.search(query, self.language)?.into_iter().map(Item::Action).collect()),
            View::Favorites => Ok(self.catalog.search("", self.language)?.into_iter()
                .filter(|action| self.favorites.contains(action["id"].as_str().unwrap_or(""))).map(Item::Action).collect()),
            _ => Ok(Vec::new()),
        }
    }

    fn edit(&mut self, target: EditTarget, value: String, touch: bool) -> Result<(), String> {
        let value: Vec<_> = value.chars().collect();
        let caret = value.len();
        self.push(View::Input(Edit { target, value, caret, touch, shift: false, symbols: false }))
    }

    fn open_parameter(&mut self, id: String, selected: usize, touch: bool) -> Result<(), String> {
        let Some(parameter) = self.parameters(&id).get(selected) else { return self.review(&id); };
        let key = parameter["id"].as_str().unwrap_or("");
        let value = self.drafts[&id][key].clone();
        if parameter["kind"] == "choice" {
            let choice = parameter["choices"].as_array().and_then(|choices| choices.iter().position(|choice| choice["value"] == value));
            self.push(View::Choices(id, selected))?;
            self.page.selected = choice.unwrap_or(0);
            Ok(())
        } else {
            self.edit(EditTarget::Parameter(id, selected), value, touch)
        }
    }

    fn accept_edit(&mut self, input: Edit) -> Result<(), String> {
        let value: String = input.value.iter().collect();
        match input.target {
            EditTarget::Search => {
                self.page = Page::new(View::Searches(value));
                self.changed();
            }
            EditTarget::Parameter(id, field) => {
                let key = self.parameters(&id)[field]["id"].as_str().unwrap_or("").to_owned();
                self.catalog.validate_parameter(&id, &key, &value)?;
                self.drafts.get_mut(&id).unwrap().insert(key, value);
                self.back();
            }
            EditTarget::Confirmation => {
                self.back();
                if let View::Review(_, phrase) = &mut self.page.view { *phrase = value; }
            }
            EditTarget::Receipt(sequence) => {
                let entry = self.entry(sequence).ok_or("Result is no longer available")?;
                entry.save(&value, self.mode)?;
                self.back();
                self.notice = format!("{} {value}", self.tr("Private receipt saved:", "Özel makbuz kaydedildi:"));
            }
            EditTarget::Find(sequence) => {
                self.find = value;
                self.back();
                self.find_result(sequence, true);
            }
        }
        Ok(())
    }

    fn review(&mut self, id: &str) -> Result<(), String> {
        let request = self.catalog.review(id, &self.drafts[id])?;
        self.push(View::Review(request, String::new()))
    }

    fn entry(&self, sequence: u64) -> Option<&Entry> {
        if let Some((active, work)) = &self.work {
            if *active == sequence {
                return Some(match work { Work::Real(query) => query.result(), Work::Synthetic { entry, .. } => entry });
            }
        }
        self.history.iter().find(|(id, _)| *id == sequence).map(|(_, entry)| entry)
    }

    fn complete(&mut self, sequence: u64, entry: Entry) {
        self.notice = format!("{} {} · {}", self.tr("Finished:", "Tamamlandı:"), self.title(entry.action_id()), entry.status);
        self.history.push_back((sequence, entry));
        let bytes = |history: &VecDeque<(u64, Entry)>| history.iter()
            .map(|(_, entry)| entry.output.len() + entry.error.len()).sum::<usize>();
        while self.history.len() > 32 || (self.history.len() > 1 && bytes(&self.history) > 8 * 1024 * 1024) {
            self.history.pop_front();
        }
    }

    fn tick(&mut self) {
        let Some((sequence, mut work)) = self.work.take() else { return; };
        match &mut work {
            Work::Real(query) => query.poll(),
            Work::Synthetic { entry, ready, status } if Instant::now() >= *ready => {
                entry.status = *status;
                entry.running = false;
            }
            _ => {}
        }
        match work {
            Work::Real(query) if !query.result().running => self.complete(sequence, query.into_result().unwrap()),
            Work::Synthetic { entry, .. } if !entry.running => self.complete(sequence, entry),
            work => self.work = Some((sequence, work)),
        }
    }

    fn cancel(&mut self) {
        if let Some((_, work)) = &mut self.work {
            match work {
                Work::Real(query) => query.cancel(),
                Work::Synthetic { entry, ready, status } => {
                    entry.cancelled = true;
                    entry.output.clear();
                    entry.error.clear();
                    *ready = Instant::now();
                    *status = 130;
                }
            }
        }
    }

    fn begin(&mut self, review: Review, phrase: &str, approved: bool) -> Result<(), String> {
        if self.work.is_some() { return Err("A read is still running. Open its result and use Stop before starting another action.".into()); }
        let execution = review.admit(self.mode, self.language, phrase, approved)?;
        let sequence = self.sequence + 1;
        if self.stack.len() >= 64 { return Err("Navigation limit reached; go back first".into()); }
        match execution {
            Execution::Capture => self.work = Some((sequence, Work::Real(Query::start(&review, self.mode, self.language)?))),
            Execution::Synthetic => {
                let mut entry = Entry::new(&review);
                let fixture = self.fixture.as_ref().and_then(|fixture| fixture.result(review.action_id()));
                let (delay, status) = if let Some(record) = fixture {
                    entry.output = record.output.as_bytes().to_vec();
                    entry.error = record.error.as_bytes().to_vec();
                    (record.delay, i32::from(record.status))
                } else {
                    entry.output = br#"{"available":false,"reason":"no_fixture_result"}"#.to_vec();
                    entry.error = self.tr("No synthetic result for this action.", "Bu işlem için örnek sonuç yok.").as_bytes().to_vec();
                    (Duration::from_millis(100), 69)
                };
                entry.elapsed_ms = delay.as_millis() as u64;
                self.work = Some((sequence, Work::Synthetic { entry, ready: Instant::now() + delay, status }));
            }
            Execution::Terminal => {
                let title = self.title(review.action_id()).to_owned();
                let paused = self.terminal.pause()?;
                println!("\n{title}\n{}", text::command_arguments(review.arguments()));
                let entry = run_terminal(&review, self.mode, self.language, phrase, approved);
                drop(paused);
                self.complete(sequence, entry?);
            }
        }
        self.sequence = sequence;
        self.push(View::Result(sequence, false))
    }

    fn activate(&mut self, touch: bool) -> Result<(), String> {
        match self.page.view.clone() {
            view @ (View::Menu(_) | View::Searches(_) | View::Favorites) => {
                let items = self.menu_items(&view)?;
                match items.get(self.page.selected) {
                    Some(Item::Menu(menu)) => {
                        if let Some((id, topic)) = menu.diagnostic() { self.guide(id.into(), Some(topic)) }
                        else { self.push(View::Menu(menu.id.into())) }
                    }
                    Some(Item::Action(action)) => self.guide(action["id"].as_str().unwrap_or("").into(), None),
                    None => Ok(()),
                }
            }
            View::Guide(id) => {
                let action = self.action(&id);
                if !self.parameters(&id).is_empty() { self.push(View::Form(id)) }
                else if action["effect"] == "read" && action["presentation"] == "capture" {
                    self.begin(self.catalog.review(&id, &self.drafts[&id])?, "", false)
                } else { self.review(&id) }
            }
            View::Form(id) => self.open_parameter(id, self.page.selected, touch),
            View::Choices(id, field) => self.push(View::ChoiceInfo(id, field, self.page.selected)),
            View::ChoiceInfo(id, field, choice) => {
                let parameter = &self.parameters(&id)[field];
                let key = parameter["id"].as_str().unwrap_or("").to_owned();
                let value = parameter["choices"][choice]["value"].as_str().ok_or("Invalid choice")?.to_owned();
                self.drafts.get_mut(&id).unwrap().insert(key, value);
                self.back(); self.back();
                Ok(())
            }
            View::Review(review, phrase) => {
                if phrase != review.confirmation(self.language) && touch { self.edit(EditTarget::Confirmation, phrase, true) }
                else { self.begin(review, &phrase, true) }
            }
            View::Input(input) => self.accept_edit(input),
            View::History => {
                if let Some((sequence, _)) = self.history.get(self.page.selected) { self.push(View::Result(*sequence, false))?; }
                Ok(())
            }
            View::Result(_, _) | View::Help => { self.back(); Ok(()) }
        }
    }

    fn current_action(&self) -> Option<&str> {
        match &self.page.view {
            View::Guide(id) | View::Form(id) | View::Choices(id, _) | View::ChoiceInfo(id, _, _) => Some(id),
            View::Review(review, _) => Some(review.action_id()),
            View::Result(sequence, _) => self.entry(*sequence).map(Entry::action_id),
            _ => None,
        }
    }

    fn related(&mut self, preview: bool) -> Result<(), String> {
        let Some(id) = self.current_action() else { return Ok(()); };
        let field = if preview { "preview_action" } else { "inspect_action" };
        match self.action(id)[field].as_str().map(str::to_owned) {
            Some(target) => self.guide(target, None),
            None => {
                self.notice = self.tr("No separate observation or preview is defined.", "Ayrı gözlem veya önizleme tanımlı değil.").into();
                Ok(())
            }
        }
    }

    fn find_result(&mut self, sequence: u64, first: bool) {
        let width = self.terminal.dimensions().1.saturating_sub(6).max(1) as usize;
        if self.entry(sequence).is_none() { return; }
        let query = self.find.to_lowercase();
        let raw = matches!(self.page.view, View::Result(_, true));
        let formatted = self.result_text(sequence, raw);
        let lines = ukectl::tui::text::wrap(formatted.as_bytes(), width, 8192);
        if query.is_empty() { return; }
        let start = if first { 0 } else { self.page.scroll.saturating_add(1) % lines.len() };
        if let Some(found) = (start..lines.len()).chain(0..start)
            .find(|&index| lines[index].to_lowercase().contains(&query)) {
            self.page.scroll = found;
        } else {
            self.notice = self.tr("No matching output.", "Eşleşen çıktı yok.").into();
        }
    }

    fn list_count(&self) -> usize {
        match &self.page.view {
            view @ (View::Menu(_) | View::Searches(_) | View::Favorites) => self.menu_items(view).map_or(0, |items| items.len()),
            View::Form(id) => self.parameters(id).len() + 1,
            View::Choices(id, field) => self.parameters(id)[*field]["choices"].as_array().map_or(0, Vec::len),
            View::History => self.history.len(),
            _ => 0,
        }
    }

    fn scroll(&mut self, delta: i32) {
        let count = self.list_count();
        if count == 0 { self.page.scroll = self.page.scroll.saturating_add_signed(delta as isize).min(self.scroll_limit); }
        else { self.page.selected = self.page.selected.saturating_add_signed(delta as isize).min(count - 1); }
    }

    fn drag(&mut self, cells: i32) {
        let count = self.list_count();
        if count == 0 {
            self.scroll(cells);
            return;
        }
        let rows = self.terminal.dimensions().0;
        let row_height = if rows >= 28 { 3 } else { 2 };
        let form_space = if matches!(self.page.view, View::Form(_)) { 3 } else { 0 };
        let capacity = ((rows - 11 - form_space) / row_height).max(1) as usize;
        self.drag_cells = self.drag_cells.saturating_add(cells);
        let steps = self.drag_cells / row_height;
        self.drag_cells %= row_height;
        self.page.top = self.page.top.saturating_add_signed(steps as isize).min(count.saturating_sub(capacity));
        self.page.selected = self.page.selected.clamp(self.page.top, (self.page.top + capacity - 1).min(count - 1));
    }

    fn edit_key(&mut self, event: Event) -> Result<(), String> {
        let View::Input(edit) = &mut self.page.view else { return Ok(()); };
        match event {
            Event::Character('\u{1b}') => self.back(),
            Event::Character('\n' | '\r') | Event::Special(Key::Enter) => self.activate(false)?,
            Event::Special(Key::Left) => edit.caret = edit.caret.saturating_sub(1),
            Event::Special(Key::Right) => edit.caret = (edit.caret + 1).min(edit.value.len()),
            Event::Special(Key::Home) => edit.caret = 0,
            Event::Special(Key::End) => edit.caret = edit.value.len(),
            Event::Character('\u{15}') => { edit.value.clear(); edit.caret = 0; }
            Event::Character('\u{8}' | '\u{7f}') | Event::Special(Key::Backspace) => {
                if edit.caret > 0 { edit.caret -= 1; edit.value.remove(edit.caret); }
            }
            Event::Special(Key::Delete) if edit.caret < edit.value.len() => { edit.value.remove(edit.caret); }
            Event::Character(value) if !value.is_control() => self.insert(value),
            _ => {}
        }
        Ok(())
    }

    fn insert(&mut self, value: char) {
        if let View::Input(edit) = &mut self.page.view {
            if !value.is_control() && edit.value.iter().map(|letter| letter.len_utf8()).sum::<usize>() + value.len_utf8() <= 4096 {
                edit.value.insert(edit.caret, value);
                edit.caret += 1;
            }
        }
    }

    fn step(&mut self, delta: i32) -> Result<(), String> {
        let (id, field) = match &self.page.view {
            View::Input(Edit { target: EditTarget::Parameter(id, field), .. }) => (id.clone(), *field),
            _ => return Ok(()),
        };
        let parameter = &self.parameters(&id)[field];
        let Some((minimum, maximum)) = parameter["minimum"].as_u64().zip(parameter["maximum"].as_u64()) else {
            return Ok(());
        };
        let name = parameter["id"].as_str().unwrap_or("").to_owned();
        if let View::Input(edit) = &mut self.page.view {
            let raw: String = edit.value.iter().collect();
            let value = if raw.is_empty() { minimum } else {
                self.catalog.validate_parameter(&id, &name, &raw)?;
                raw.parse::<u64>().map_err(|_| "Invalid integer value")?
            };
            edit.value = value.saturating_add_signed(i64::from(delta)).clamp(minimum, maximum).to_string().chars().collect();
            edit.caret = edit.value.len();
        }
        Ok(())
    }

    fn dispatch(&mut self, command: Command, touch: bool) -> Result<bool, String> {
        match command {
            Command::Back if self.stack.is_empty() && touch => return Ok(self.quit()),
            Command::Back => self.back(),
            Command::Forward => self.activate(touch)?,
            Command::Home => { self.stack.clear(); self.page = Page::new(View::Menu("home".into())); self.changed(); }
            Command::Search => self.edit(EditTarget::Search, String::new(), touch)?,
            Command::History => {
                self.push(View::History)?;
                self.page.selected = self.history.len().saturating_sub(1);
            }
            Command::Help if matches!(self.page.view, View::Help) => self.back(),
            Command::Help => self.push(View::Help)?,
            Command::Favorites => self.push(View::Favorites)?,
            Command::Select(index) => { self.page.selected = index; self.activate(touch)?; }
            Command::Scroll(delta) => self.scroll(delta),
            Command::Details => { self.page.details = !self.page.details; self.page.scroll = 0; }
            Command::Inspect => self.related(false)?,
            Command::Preview => self.related(true)?,
            Command::Review => {
                if let View::Form(id) = &self.page.view { self.review(&id.clone())?; }
            }
            Command::Active => {
                if let Some((sequence, _)) = &self.work { self.push(View::Result(*sequence, false))?; }
            }
            Command::Cancel => self.cancel(),
            Command::Raw => {
                if let View::Result(_, raw) = &mut self.page.view { *raw = !*raw; self.page.scroll = 0; }
            }
            Command::Save | Command::Find => {
                if let View::Result(sequence, _) = self.page.view {
                    if command == Command::Save {
                        if self.mode != Mode::Live {
                            self.notice = self.tr("Saving is disabled in this mode.", "Bu kipte kaydetme devre dışı.").into();
                        } else if self.entry(sequence).is_some_and(|entry| !entry.running) {
                            self.edit(EditTarget::Receipt(sequence), format!("uke-tui-result-{sequence}.json"), touch)?;
                        }
                    }
                    else { self.edit(EditTarget::Find(sequence), self.find.clone(), touch)?; }
                }
            }
            Command::Confirm => {
                if let View::Review(_, phrase) = &self.page.view {
                    self.edit(EditTarget::Confirmation, phrase.clone(), touch)?;
                }
            }
            Command::Insert(value) => self.insert(value),
            Command::Erase => self.edit_key(Event::Special(Key::Backspace))?,
            Command::Clear => self.edit_key(Event::Character('\u{15}'))?,
            Command::Shift | Command::Symbols | Command::Keyboard => {
                if let View::Input(edit) = &mut self.page.view {
                    match command {
                        Command::Shift => edit.shift = !edit.shift,
                        Command::Symbols => edit.symbols = !edit.symbols,
                        _ => edit.touch = !edit.touch,
                    }
                }
            }
            Command::MoveCaret(delta) => {
                if let View::Input(edit) = &mut self.page.view {
                    edit.caret = edit.caret.saturating_add_signed(delta as isize).min(edit.value.len());
                }
            }
            Command::Step(delta) => self.step(delta)?,
        }
        Ok(false)
    }

    fn quit(&mut self) -> bool {
        if self.work.is_some() {
            self.cancel();
            self.notice = self.tr("Read stopping. Press q again after it exits.", "Okuma durduruluyor. Çıktıktan sonra yeniden q basın.").into();
            false
        } else { true }
    }

    fn pointer(&mut self, events: Vec<PointerEvent>) -> Result<bool, String> {
        for event in events {
            if matches!(event.kind, PointerKind::Wheel(_) | PointerKind::Release) { self.drag_cells = 0; }
            let target = self.hits.iter().rev().find(|(rect, _)| rect.contains(event.row, event.column))
                .map(|(_, command)| command);
            let now = Instant::now();
            match self.touch.handle(event, target, now) {
                Some(Gesture::Scroll(delta)) => self.scroll(delta),
                Some(Gesture::Drag(cells)) => self.drag(cells),
                Some(Gesture::Activate(command)) => {
                    if self.dispatch(command, true)? { return Ok(true); }
                    if self.hits.is_empty() { self.touch.after_navigation(now); }
                }
                None => {}
            }
        }
        Ok(false)
    }

    fn key(&mut self, event: Event) -> Result<bool, String> {
        if let Event::Pointer(events) = event { return self.pointer(events); }
        if event == Event::Resize { self.changed(); return Ok(false); }
        if matches!(self.page.view, View::Input(_)) { self.edit_key(event)?; return Ok(false); }
        let command = match event {
            Event::Character('q' | 'Q') => return Ok(self.quit()),
            Event::Character('\u{1b}') | Event::Special(Key::Left) => Command::Back,
            Event::Character('\n' | '\r') | Event::Special(Key::Enter | Key::Right) => Command::Forward,
            Event::Character('j' | '\t') | Event::Special(Key::Down) => Command::Scroll(1),
            Event::Character('k') | Event::Special(Key::Up | Key::BackTab) => Command::Scroll(-1),
            Event::Special(Key::PageDown | Key::PageUp) => {
                let amount = ((self.terminal.dimensions().0 - 11) / 2 - 1).max(1);
                Command::Scroll(if event == Event::Special(Key::PageDown) { amount } else { -amount })
            }
            Event::Special(Key::Home) => Command::Home,
            Event::Character('h' | 'H') => Command::History,
            Event::Character('?') | Event::Special(Key::Function(1)) => Command::Help,
            Event::Special(Key::Function(2)) => Command::Favorites,
            Event::Character('/') | Event::Special(Key::Function(3)) => {
                if matches!(self.page.view, View::Result(_, _)) { Command::Find } else { Command::Search }
            }
            Event::Special(Key::Function(4)) => {
                self.language = if self.language == Language::English { Language::Turkish } else { Language::English };
                if let View::Review(_, phrase) = &mut self.page.view { phrase.clear(); }
                self.changed();
                return Ok(false);
            }
            Event::Special(Key::Function(5)) => Command::Inspect,
            Event::Special(Key::Function(7)) => Command::Preview,
            Event::Special(Key::Function(8)) => Command::Review,
            Event::Special(Key::Function(9)) => Command::Active,
            Event::Character('d' | 'D') => Command::Details,
            Event::Character('c' | 'C') => Command::Confirm,
            Event::Character('J') => Command::Raw,
            Event::Character('s' | 'S') => Command::Save,
            Event::Character('x') if matches!(self.page.view, View::Result(_, _)) => Command::Cancel,
            Event::Character('n') => {
                if let View::Result(sequence, _) = self.page.view { self.find_result(sequence, false); }
                return Ok(false);
            }
            Event::Character(' ') => {
                if let View::Guide(id) = &self.page.view {
                    if !self.favorites.remove(id) { self.favorites.insert(id.clone()); }
                }
                return Ok(false);
            }
            _ => return Ok(false),
        };
        self.dispatch(command, false)
    }

    pub fn run(&mut self) -> u8 {
        loop {
            self.tick();
            self.render();
            let event = self.terminal.event(self.work.is_some().then_some(Duration::from_millis(80)));
            match event {
                Event::Closed => return 0,
                Event::Interrupted(signal) => return (128 + signal) as u8,
                Event::Idle => continue,
                event => {
                    let (rows, columns) = self.terminal.dimensions();
                    if !matches!(event, Event::Resize) && (rows < 18 || columns < 64) {
                        if event == Event::Character('q') && self.quit() { return 0; }
                        continue;
                    }
                    if self.work.is_none() { self.notice.clear(); }
                    match self.key(event) {
                        Ok(true) => return 0,
                        Ok(false) => {}
                        Err(error) => self.notice = format!("{} {error}", self.tr("Request refused:", "İstek reddedildi:")),
                    }
                }
            }
        }
    }
}
