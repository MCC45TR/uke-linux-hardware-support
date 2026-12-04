// SPDX-License-Identifier: MIT

use super::*;
use ukectl::tui::{terminal::Style, text};

impl App {
    fn parameter_value<'a>(&self, parameter: &'a Value, value: &'a str) -> &'a str {
        parameter["choices"].as_array()
            .and_then(|choices| choices.iter().find(|choice| choice["value"] == value))
            .map_or(value, |choice| self.language.field(&choice["title"]))
    }

    fn button(&mut self, rect: Rect, text: &str, command: Command, primary: bool) {
        if rect.width < 2 || rect.height < 1 { return; }
        let style = if primary { Style::Selected } else { Style::Button };
        self.terminal.fill(rect.row, rect.column, rect.height, rect.width, style);
        let label_width = text::cells(text) as i32;
        self.terminal.line(rect.row + (rect.height - 1) / 2,
            rect.column + ((rect.width - label_width) / 2).max(0), rect.width, text, style);
        self.hits.push((rect, command));
    }

    fn paragraph(&mut self, row: i32, height: i32, text: &str) {
        let columns = self.terminal.dimensions().1;
        let lines = text::wrap(text.as_bytes(), (columns - 6).max(1) as usize, 8192);
        self.scroll_limit = lines.len().saturating_sub(height.max(1) as usize);
        self.page.scroll = self.page.scroll.min(self.scroll_limit);
        for (offset, line) in lines.iter().skip(self.page.scroll).take(height.max(0) as usize).enumerate() {
            self.terminal.line(row + offset as i32, 3, columns - 6, line, Style::Plain);
        }
    }

    fn view_title(&self, view: &View) -> String {
        match view {
            View::Menu(id) => menu::menu(id).map_or("", |menu| menu.title(self.language)).into(),
            View::Searches(query) => format!("{} {query}", self.tr("Search results:", "Arama sonuçları:")),
            View::Favorites => self.tr("Session favorites", "Oturum favorileri").into(),
            View::Guide(id) => self.title(id).into(),
            View::Form(id) => format!("{} — {}", self.tr("Parameters", "Parametreler"), self.title(id)),
            View::Choices(id, field) | View::ChoiceInfo(id, field, _) => self.language.field(&self.parameters(id)[*field]["title"]).into(),
            View::Review(_, _) => self.tr("Review the request", "İsteği incele").into(),
            View::Input(input) => match &input.target {
                EditTarget::Parameter(id, field) => self.language.field(&self.parameters(id)[*field]["title"]).into(),
                EditTarget::Search => self.tr("Search all actions", "Tüm işlemlerde ara").into(),
                EditTarget::Confirmation => self.tr("Type the confirmation", "Onayı yazın").into(),
                EditTarget::Receipt(_) => self.tr("Save a private receipt", "Özel makbuzu kaydet").into(),
                EditTarget::Find(_) => self.tr("Find in result", "Sonuçta bul").into(),
            },
            View::Result(_, raw) => if *raw { self.tr("Raw JSON / output", "Ham JSON / çıktı").into() }
                else { self.tr("Result", "Sonuç").into() },
            View::History => self.tr("Session history", "Oturum geçmişi").into(),
            View::Help => self.tr("Help", "Yardım").into(),
        }
    }

    fn rows(&self, view: &View) -> Vec<Row> {
        match view {
            View::Menu(_) | View::Searches(_) | View::Favorites => self.menu_items(view).unwrap_or_default().into_iter()
                .map(|item| match item {
                    Item::Menu(menu) => Row { title: format!("{}  ›", menu.title(self.language)),
                        subtitle: menu.description(self.language).into() },
                    Item::Action(action) => {
                        let id = action["id"].as_str().unwrap_or("");
                        let favorite = if self.favorites.contains(id) { " *" } else { "" };
                        let effect = if action["effect"] == "read" { self.tr("Read", "Oku") } else { self.tr("Request", "İstek") };
                        Row { title: format!("{}{favorite}", self.language.field(&action["title"])),
                            subtitle: format!("{effect} · {}", self.language.field(&action["description"])) }
                    }
                }).collect(),
            View::Form(id) => {
                let mut rows: Vec<_> = self.parameters(id).iter().map(|parameter| {
                    let value = &self.drafts[id][parameter["id"].as_str().unwrap_or("")];
                    let description = self.parameter_value(parameter, value);
                    Row { title: self.language.field(&parameter["title"]).into(),
                        subtitle: if description.is_empty() { self.tr("Required — select a value", "Gerekli — bir değer seçin").into() }
                            else { description.into() } }
                }).collect();
                rows.push(Row { title: self.tr("Review this request →", "Bu isteği incele →").into(),
                    subtitle: self.tr("Check values and effect before running", "Çalıştırmadan önce değerleri ve etkiyi denetleyin").into() });
                rows
            }
            View::Choices(id, field) => self.parameters(id)[*field]["choices"].as_array().into_iter().flatten()
                .map(|choice| Row { title: self.language.field(&choice["title"]).into(),
                    subtitle: self.language.field(&choice["description"]).into() }).collect(),
            View::History => self.history.iter().map(|(_, entry)| Row { title: self.title(entry.action_id()).into(),
                subtitle: format!("{} {} · {} ms", self.tr("Exit status:", "Çıkış kodu:"), entry.status, entry.elapsed_ms) }).collect(),
            _ => Vec::new(),
        }
    }

    fn draw_rows(&mut self, rows: &[Row], height: i32) {
        if rows.is_empty() {
            self.paragraph(5, height, self.tr("No matching action or result.", "Eşleşen işlem veya sonuç yok."));
            return;
        }
        let (terminal_rows, columns) = self.terminal.dimensions();
        let row_height = if terminal_rows >= 28 { 3 } else { 2 };
        let capacity = (height / row_height).max(1) as usize;
        self.page.selected = self.page.selected.min(rows.len() - 1);
        self.page.top = self.page.top.min(self.page.selected);
        if self.page.selected >= self.page.top + capacity { self.page.top = self.page.selected - capacity + 1; }
        self.page.top = self.page.top.min(rows.len().saturating_sub(capacity));
        for (offset, item) in rows.iter().skip(self.page.top).take(capacity).enumerate() {
            let index = self.page.top + offset;
            let row = 5 + row_height * offset as i32;
            let selected = index == self.page.selected;
            let style = if selected { Style::Selected } else { Style::Plain };
            self.terminal.fill(row, 2, row_height, columns - 4, style);
            self.terminal.line(row, 3, columns - 6,
                &format!("{}{}", if selected { "> " } else { "  " }, item.title), style);
            self.terminal.line(row + 1, 5, columns - 8, &item.subtitle, style);
            self.hits.push((Rect { row, column: 2, height: row_height, width: columns - 4 }, Command::Select(index)));
        }
    }

    fn action_tools(&mut self, columns: i32) {
        let width = (columns - 7) / 3;
        for (index, (label, command)) in [
            (self.tr("Details [D]", "Ayrıntı [D]"), Command::Details),
            (self.tr("Current [F5]", "Mevcut [F5]"), Command::Inspect),
            (self.tr("Preview [F7]", "Önizle [F7]"), Command::Preview),
        ].into_iter().enumerate() {
            self.button(Rect { row: 5, column: 2 + index as i32 * (width + 1), height: 2, width }, label, command, false);
        }
    }

    fn guide_text(&self, id: &str) -> String {
        let action = self.action(id);
        let mut value = format!("{}\n\n{}\n{}", self.language.field(&action["description"]),
            self.tr("What it does", "İşlemin etkisi"), self.language.field(&action["effect_description"]));
        if action["optional_tests_package"] == true {
            value.push_str(self.tr("\n\nRequires the optional uke-control-tests package.", "\n\nİsteğe bağlı uke-control-tests paketi gerekir."));
        }
        if !self.parameters(id).is_empty() {
            value.push_str(self.tr("\n\nContinue to choose parameters. Form defaults are requests.", "\n\nParametreleri seçmek için devam edin. Form varsayılanları istektir."));
        }
        if self.mode != Mode::Live && action["effect"] != "read" {
            value.push_str(self.tr("\n\nChanges are disabled in this mode.", "\n\nBu kipte değişiklikler kapalı."));
        }
        if self.page.details {
            let access = match action["access"].as_str() {
                Some("root") => self.tr("Root; sudo authorizes only this action", "Root; sudo yalnız bu işlemi yetkilendirir"),
                Some("active_local_session") => self.tr("Active local session", "Etkin yerel oturum"),
                _ => self.tr("Current user", "Mevcut kullanıcı"),
            };
            value.push_str(&format!("\n\n{} {access}\nID: {id}", self.tr("Access:", "Yetki:")));
        }
        value
    }

    fn review_text(&self, review: &Review) -> String {
        let action = self.action(review.action_id());
        let mut value = format!("{}\n\n{}\n", self.title(review.action_id()), self.language.field(&action["effect_description"]));
        for parameter in self.parameters(review.action_id()) {
            let key = parameter["id"].as_str().unwrap_or("");
            if let Some(input) = review.values().get(key) {
                let input = self.parameter_value(parameter, input);
                value.push_str(&format!("\n{}: {input}", self.language.field(&parameter["title"])));
            }
        }
        if review.capture_timeout().is_none() {
            value.push_str(self.tr("\n\nThe command continues in the normal terminal. Existing system authentication and backend questions apply.",
                "\n\nKomut normal terminalde sürer. Mevcut sistem yetkilendirmesi ve altyapı soruları geçerlidir."));
        }
        if self.page.details {
            value.push_str(&format!("\n\n{}\n{}", self.tr("Exact arguments:", "Tam argümanlar:"), text::command_arguments(review.arguments())));
        }
        value
    }

    pub(super) fn result_text(&self, sequence: u64, raw: bool) -> String {
        let Some(entry) = self.entry(sequence) else { return self.tr("No result yet.", "Henüz sonuç yok.").into(); };
        let status = if entry.running { self.tr("Reading…", "Okunuyor…") }
            else if entry.cancelled { self.tr("Cancelled", "İptal edildi") }
            else if entry.timed_out { self.tr("Read timed out", "Okuma süresi aşıldı") }
            else if entry.status == 0 { self.tr("Completed", "Tamamlandı") }
            else { self.tr("Not completed", "Tamamlanmadı") };
        let mut value = format!("{}\n{status}", self.title(entry.action_id()));
        if entry.running {
            value.push_str(self.tr("\n\nWaiting for the read query. You can go back while it runs.",
                "\n\nOkuma sorgusu bekleniyor. Çalışırken geri dönebilirsiniz."));
            return value;
        }
        value.push_str(&format!(" · {} {} · {} ms\n\n", self.tr("Exit status:", "Çıkış kodu:"), entry.status, entry.elapsed_ms));
        if entry.truncated { value.push_str(self.tr("Output is partial.\n", "Çıktı kısmidir.\n")); }
        if !entry.output.is_empty() {
            value.push_str(&ukectl::tui::display::result(&entry.output, self.language, raw));
        } else if self.action(entry.action_id())["presentation"] == "terminal" && self.mode != Mode::Fixture {
            value.push_str(self.tr("Output was displayed in the normal terminal.", "Çıktı normal terminalde gösterildi."));
        }
        if !entry.error.is_empty() { value.push_str(&format!("\n\n{}\n{}", self.tr("Details:", "Ayrıntılar:"), text::sanitize(&entry.error))); }
        value
    }

    fn draw_input(&mut self, input: &Edit, columns: i32, rows: i32) -> Option<i32> {
        let available = (columns - 10).max(1) as usize;
        let mut start = input.caret;
        let mut width = 0;
        while start > 0 {
            let w = text::cells(&input.value[start - 1].to_string());
            if width + w >= available { break; }
            width += w;
            start -= 1;
        }
        let visible: String = input.value[start..].iter().collect();
        let description = match &input.target {
            EditTarget::Parameter(id, field) => self.language.field(&self.parameters(id)[*field]["description"]).into(),
            EditTarget::Confirmation => {
                let phrase = self.stack.last().and_then(|page| match &page.view {
                    View::Review(review, _) => Some(review.confirmation(self.language)),
                    _ => None,
                }).unwrap_or("");
                format!("{} {phrase}", self.tr("Type exactly:", "Aynen yazın:"))
            }
            EditTarget::Receipt(_) => self.tr("New file only; contains private observations.", "Yalnız yeni dosya; özel gözlemler içerir.").into(),
            _ => self.tr("Type a word. Enter shows matches; Esc discards.", "Bir sözcük yazın. Enter eşleşmeleri gösterir; Esc vazgeçer.").into(),
        };
        self.terminal.line(5, 3, columns - 21, &description, Style::Plain);
        self.button(Rect { row: 5, column: columns - 19, height: 1, width: 16 },
            if input.touch { self.tr("Hide keyboard", "Klavyeyi gizle") } else { self.tr("Keyboard", "Klavye") }, Command::Keyboard, false);
        self.terminal.fill(6, 2, 1, columns - 4, Style::Selected);
        self.terminal.line(6, 3, 2, "> ", Style::Selected);
        self.terminal.line(6, 5, columns - 10, &visible, Style::Selected);
        let caret = 5 + width as i32;
        if !input.touch { return Some(caret); }
        let numeric = match &input.target {
            EditTarget::Parameter(id, index) => self.parameters(id)[*index]["kind"] == "integer",
            _ => false,
        };
        let body = rows - 11;
        let gap = if body < 10 { 2 } else { 3 };
        let top = 5 + gap;
        let height = ((body - gap) / 5).clamp(1, 3);
        let row_grid = |row: i32, column: i32, count: i32| {
            let left = 2 + column * (columns - 4) / count;
            let right = 2 + (column + 1) * (columns - 4) / count;
            Rect { row: top + row * height, column: left, height, width: right - left - 1 }
        };
        if numeric {
            for row in 0..3 {
                for column in 0..3 {
                    let digit = char::from_digit((1 + row * 3 + column) as u32, 10).unwrap();
                    self.button(row_grid(row, column, 3), &digit.to_string(), Command::Insert(digit), false);
                }
            }
            for (column, (label, command)) in [
                ("−10", Command::Step(-10)), ("−1", Command::Step(-1)), ("0", Command::Insert('0')),
                ("+1", Command::Step(1)), ("+10", Command::Step(10)),
            ].into_iter().enumerate() {
                self.button(row_grid(3, column as i32, 5), label, command, false);
            }
        } else {
            let keys = if input.symbols { ["1234567890", "!@#$%&*()_+", "-=/\\:;\"'[]", ".,?<>|{}~"] }
                else if self.language == Language::Turkish { ["1234567890", "qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç"] }
                else { ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"] };
            for (row, keys) in keys.iter().enumerate() {
                let count = keys.chars().count() as i32;
                for (column, character) in keys.chars().enumerate() {
                    let character = if input.shift && !input.symbols {
                        if self.language == Language::Turkish && character == 'i' { 'İ' }
                        else { character.to_uppercase().next().unwrap_or(character) }
                    } else { character };
                    self.button(row_grid(row as i32, column as i32, count), &character.to_string(), Command::Insert(character), false);
                }
            }
        }
        for (index, (label, command)) in [
            (if input.shift { "abc" } else { "ABC" }, Command::Shift), ("#+=", Command::Symbols),
            (self.tr("Space", "Boşluk"), Command::Insert(' ')), ("←", Command::MoveCaret(-1)),
            ("→", Command::MoveCaret(1)), ("⌫", Command::Erase), (self.tr("Clear", "Temizle"), Command::Clear),
        ].into_iter().enumerate() {
            if !numeric || index >= 3 { self.button(row_grid(4, index as i32, 7), label, command, false); }
        }
        None
    }

    pub(super) fn render(&mut self) {
        self.terminal.erase();
        self.hits.clear();
        self.scroll_limit = 0;
        let (rows, columns) = self.terminal.dimensions();
        if rows < 18 || columns < 64 {
            self.terminal.line(1, 1, columns - 2,
                self.tr("Terminal too small. Minimum: 64×18. q exits.", "Terminal çok küçük. En az 64×18 gerekli. q çıkar."), Style::Warning);
            self.terminal.refresh();
            return;
        }
        let mode = match self.mode {
            Mode::Live => "", Mode::Fixture => self.tr(" · SIMULATION", " · SİMÜLASYON"), Mode::ReadOnly => self.tr(" · READ ONLY", " · SALT OKUNUR"),
        };
        self.terminal.line(0, 2, columns - 4, &format!("UKE CONTROL {}{mode}", env!("CARGO_PKG_VERSION")), Style::Accent);
        if self.work.is_some() {
            self.button(Rect { row: 0, column: columns - 25, height: 1, width: 23 },
                self.tr("Reading… [F9]", "Okunuyor… [F9]"), Command::Active, false);
        }
        let width = (columns - 2) / 4;
        for (index, (label, command)) in [
            (self.tr("Categories", "Kategoriler"), Command::Home),
            (self.tr("Search [/]", "Ara [/]"), Command::Search),
            (self.tr("History [H]", "Geçmiş [H]"), Command::History),
            (self.tr("Help [F1]", "Yardım [F1]"), Command::Help),
        ].into_iter().enumerate() {
            self.button(Rect { row: 1, column: 1 + index as i32 * width, height: 2, width: width - 1 }, label, command, false);
        }
        let view = self.page.view.clone();
        self.terminal.line(4, 2, columns - 4, &self.view_title(&view), Style::Accent);
        let height = rows - 11;
        let mut cursor = None;
        match &view {
            View::Guide(id) => { self.action_tools(columns); self.paragraph(8, height - 3, &self.guide_text(id)); }
            View::Review(review, phrase) => {
                self.action_tools(columns);
                let required = review.confirmation(self.language);
                self.paragraph(8, height - 3 - if required.is_empty() { 0 } else { 2 }, &self.review_text(review));
                if !required.is_empty() {
                    let value = if phrase.is_empty() { required } else { phrase };
                    self.button(Rect { row: rows - 8, column: 2, height: 2, width: columns - 4 },
                        &format!("{} {value}", self.tr("Confirmation:", "Onay:")), Command::Confirm, false);
                }
            }
            View::ChoiceInfo(id, field, choice) => {
                let choice = &self.parameters(id)[*field]["choices"][*choice];
                let text = format!("{}\n\n{} {}", self.language.field(&choice["description"]),
                    self.tr("Value:", "Değer:"), choice["value"].as_str().unwrap_or(""));
                self.paragraph(5, height, &text);
            }
            View::Result(sequence, raw) => {
                let waiting = self.entry(*sequence).is_some_and(|entry| entry.running);
                let width = (columns - 6) / 4;
                for (index, (label, command)) in [
                    (if *raw { self.tr("Readable [J]", "Okunabilir [J]") } else { "JSON [J]" }, Command::Raw),
                    (self.tr("Find [/]", "Bul [/]"), Command::Find),
                    (self.tr("Save [S]", "Kaydet [S]"), Command::Save),
                    if waiting { (self.tr("Stop", "Durdur"), Command::Cancel) }
                        else { (self.tr("Current [F5]", "Mevcut [F5]"), Command::Inspect) },
                ].into_iter().enumerate() {
                    self.button(Rect { row: 5, column: 2 + index as i32 * (width + 1), height: 2, width },
                        label, command, false);
                }
                self.paragraph(8, height - 3, &self.result_text(*sequence, *raw));
            }
            View::Input(input) => cursor = self.draw_input(input, columns, rows),
            View::Help => self.paragraph(5, height, self.tr(
                "NAVIGATION\nUse arrows and Enter, or tap a row or button. Esc goes back. Home opens Categories. F4 switches language. F2 opens favorites.\n\nREQUESTS\nF5 opens current status, F7 opens a preview, and F8 reviews parameters. Changes require a separate Run action. Package, maintenance and publishing actions require typed confirmation.\n\nRESULTS\nRead results stay in memory. Back leaves a running query active. Stop cancels it. J toggles JSON, / searches output, and S saves a private receipt.",
                "GEZİNME\nOkları ve Enter'ı kullanın veya bir satıra ya da düğmeye dokunun. Esc geri döner. Home kategorileri açar. F4 dili değiştirir. F2 favorileri açar.\n\nİSTEKLER\nF5 mevcut durumu, F7 önizlemeyi açar, F8 parametreleri inceletir. Değişiklikler ayrı bir Çalıştır adımı gerektirir. Paket, bakım ve yayımlama işlemleri yazılı onay gerektirir.\n\nSONUÇLAR\nOkuma sonuçları bellekte kalır. Geri dönmek aktif okumayı sürdürür. Durdur iptal eder. J JSON görünümünü değiştirir, / çıktıda arar, S özel makbuz kaydeder.")),
            View::Form(id) => {
                self.draw_rows(&self.rows(&view), height - 3);
                if let Some(parameter) = self.parameters(id).get(self.page.selected) {
                    let description = self.language.field(&parameter["description"]).to_owned();
                    self.terminal.line(rows - 9, 3, columns - 6, &description, Style::Plain);
                }
            }
            _ => self.draw_rows(&self.rows(&view), height),
        }
        let notice = self.notice.clone();
        self.terminal.line(rows - 5, 2, columns - 4, &notice, Style::Warning);
        let back_width = ((columns - 4) / 4).max(15);
        self.button(Rect { row: rows - 4, column: 1, height: 3, width: back_width },
            if self.stack.is_empty() { self.tr("Quit [q]", "Çıkış [q]") } else { self.tr("< Back [Esc]", "< Geri [Esc]") },
            Command::Back, false);
        for (index, (label, delta)) in [("↑", -1), ("↓", 1)].into_iter().enumerate() {
            self.button(Rect { row: rows - 4, column: back_width + 2 + 8 * index as i32, height: 3, width: 7 },
                label, Command::Scroll(delta), false);
        }
        let (label, command) = match view {
            View::Guide(ref id) if self.parameters(id).is_empty() && self.action(id)["effect"] == "read" =>
                (self.tr("Read [Enter]", "Oku [Enter]"), Command::Forward),
            View::Guide(_) => (self.tr("Continue [Enter]", "Devam [Enter]"), Command::Forward),
            View::Form(_) => (self.tr("Review [F8]", "İncele [F8]"), Command::Review),
            View::Choices(_, _) => (self.tr("Details [Enter]", "Açıklama [Enter]"), Command::Forward),
            View::ChoiceInfo(_, _, _) => (self.tr("Choose [Enter]", "Seç [Enter]"), Command::Forward),
            View::Review(_, _) => (self.tr("Run [Enter]", "Çalıştır [Enter]"), Command::Forward),
            View::Input(Edit { target: EditTarget::Search, .. }) =>
                (self.tr("Show results [Enter]", "Sonuçlar [Enter]"), Command::Forward),
            View::Input(_) => (self.tr("Accept [Enter]", "Kabul et [Enter]"), Command::Forward),
            View::Result(_, _) | View::Help => (self.tr("Back [Enter]", "Geri [Enter]"), Command::Back),
            _ => (self.tr("Open [Enter]", "Aç [Enter]"), Command::Forward),
        };
        self.button(Rect { row: rows - 4, column: back_width + 18, height: 3, width: columns - back_width - 19 },
            label, command, true);
        self.terminal.line(rows - 1, 2, columns - 4, self.tr(
            "↑↓ select/scroll · Enter forward · Esc back · Tap buttons · F4 TR/EN",
            "↑↓ seç/kaydır · Enter ileri · Esc geri · Düğmelere dokunun · F4 TR/EN"), Style::Plain);
        if let Some(caret) = cursor { self.terminal.cursor(6, caret); }
        self.terminal.refresh();
    }
}
