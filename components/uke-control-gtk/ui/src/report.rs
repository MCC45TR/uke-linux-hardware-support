// SPDX-License-Identifier: MIT
//! A captured command can contain a single very long line. Keep Pango's
//! layout bounded even after escaping bytes or formatting nested JSON.
use super::{gtk, label, lang, tr, Rc};
use adw::prelude::*;
use ukectl::tui::{display, text};

const PAGE_BYTES: usize = 4096;
const PAGE_LINES: usize = 64;

struct Pages {
    content: String,
    offsets: Vec<usize>,
}

impl Pages {
    fn new(content: String) -> Self {
        let mut offsets = vec![0];
        let mut pos = 0;
        while pos < content.len() {
            let mut end = (pos + PAGE_BYTES).min(content.len());
            while !content.is_char_boundary(end) {
                end -= 1;
            }
            let slice = &content[pos..end];
            if let Some((i, _)) = slice.match_indices('\n').nth(PAGE_LINES - 1) {
                end = pos + i + 1;
            } else if end < content.len() {
                // Prefer whole lines unless that would leave most of a page empty.
                if let Some(i) = slice.rfind('\n').filter(|&i| i >= PAGE_BYTES / 2) {
                    end = pos + i + 1;
                }
            }
            offsets.push(end);
            pos = end;
        }
        if offsets.len() == 1 {
            offsets.push(0);
        }
        Self { content, offsets }
    }

    fn count(&self) -> usize {
        self.offsets.len() - 1
    }

    fn page(&self, index: usize) -> &str {
        &self.content[self.offsets[index]..self.offsets[index + 1]]
    }
}

fn observation(bytes: &[u8], raw: bool) -> String {
    // Avoid expanding a large, deeply nested result solely for indentation.
    if raw && bytes.len() > 64 * 1024 {
        return text::sanitize(bytes);
    }
    let rendered = display::result(bytes, lang(), raw);
    // JSON decoding can restore embedded control and directional characters.
    if rendered.chars().any(|c| {
        (c.is_control() && c != '\n')
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) {
        text::sanitize(rendered.as_bytes())
    } else {
        rendered
    }
}

pub(super) fn output(bytes: &[u8], raw: bool) -> gtk::Widget {
    view(
        observation(bytes, raw),
        if raw { "monospace" } else { "body" },
    )
}

pub(super) fn error(bytes: &[u8]) -> gtk::Widget {
    view(text::sanitize(bytes), "error")
}

fn view(content: String, style: &str) -> gtk::Widget {
    let pages = Pages::new(content);
    let value = label(pages.page(0));
    value.set_selectable(true);
    value.add_css_class(style);
    if pages.count() == 1 {
        return value.upcast();
    }

    let group = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let caption = tr("Page", "Sayfa");
    let page = gtk::SpinButton::with_range(1., pages.count() as f64, 1.);
    page.set_numeric(true);
    page.set_width_chars(pages.count().to_string().len() as i32);
    let title = label(caption);
    title.set_mnemonic_widget(Some(&page));
    row.append(&title);
    row.append(&page);
    row.append(&label(&format!("/ {}", pages.count())));
    let copy = gtk::Button::with_label(tr("Copy all", "Tümünü kopyala"));
    let tooltip = tr("Copy all pages", "Tüm sayfaları kopyala");
    copy.set_tooltip_text(Some(tooltip));
    row.append(&copy);
    group.append(&row);
    group.append(&value);

    let pages = Rc::new(pages);
    page.connect_value_changed({
        let pages = pages.clone();
        move |button| {
            let index = button.value_as_int().clamp(1, pages.count() as i32);
            value.set_text(pages.page(index as usize - 1));
        }
    });
    copy.connect_clicked(move |button| button.clipboard().set_text(&pages.content));
    group.upcast()
}

#[cfg(test)]
pub(super) fn check_controls() {
    let short = output(b"{}", false);
    assert!(short.is::<gtk::Label>());
    let widget = error(format!("{}Şarj", "x".repeat(PAGE_BYTES)).as_bytes());
    assert!(widget.measure(gtk::Orientation::Horizontal, -1).0 <= 320);
    let spin = super::widgets::find::<gtk::SpinButton>(&widget).unwrap();
    let value = widget
        .last_child()
        .unwrap()
        .downcast::<gtk::Label>()
        .unwrap();
    assert_eq!(value.text().len(), PAGE_BYTES);
    spin.set_value(2.);
    assert_eq!(value.text().as_str(), "Şarj");
    spin.set_value(1.);
    assert!(value.text().as_str().bytes().all(|x| x == b'x'));
    assert!(value.is_selectable());
    let weak = value.downgrade();
    drop(value);
    drop(spin);
    drop(widget);
    assert!(weak.upgrade().is_none());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(input: String) -> usize {
        let pages = Pages::new(input.clone());
        let mut observed = String::new();
        for index in 0..pages.count() {
            let page = pages.page(index);
            assert!(page.len() <= PAGE_BYTES);
            assert!(page.lines().count() <= PAGE_LINES);
            assert!(!page.is_empty() || input.is_empty());
            observed.push_str(page);
        }
        assert_eq!(observed, input);
        pages.count()
    }

    #[test]
    fn long_lines_and_unicode_round_trip() {
        assert_eq!(round_trip(String::new()), 1);
        assert_eq!(round_trip("a".repeat(PAGE_BYTES)), 1);
        assert_eq!(round_trip("a".repeat(1024 * 1024)), 256);
        for i in 0..4 {
            assert!(
                round_trip(format!(
                    "{}{}",
                    "a".repeat(PAGE_BYTES - i),
                    "🔋 Şarj 电池\n".repeat(2500)
                )) > 2
            );
        }
    }

    #[test]
    fn short_rows_and_escaped_diagnostics_are_bounded() {
        assert_eq!(round_trip("\n".repeat(PAGE_LINES)), 1);
        assert_eq!(round_trip("\n".repeat(PAGE_LINES + 1)), 2);
        assert!(round_trip(text::sanitize(&[0, 255, 9, 13].repeat(65536))) > 200);
        assert!(round_trip(observation(&vec![0; 1024 * 1024], false)) > 1000);
    }

    #[test]
    fn large_raw_data_preserves_bytes_without_pretty_printing() {
        let raw = format!(
            "{}{}{}",
            "[".repeat(60),
            "0,".repeat(40_000) + "1",
            "]".repeat(60)
        );
        assert_eq!(observation(raw.as_bytes(), true), raw);
        let message = observation(br#"{"name":"a\u0000b\u202ec"}"#, false);
        assert!(message.contains(r"a\u0000b\u202ec"));
        assert!(!message.contains(['\u{202e}', '\0']));
    }
}
