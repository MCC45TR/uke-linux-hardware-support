use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FocusToken(u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Deletion {
    pub index: i32,
    pub length: u32,
}

#[derive(PartialEq, Eq)]
pub struct SurroundingText {
    text: String,
    cursor_bytes: usize,
    cursor_units: i32,
    anchor_units: i32,
}

impl SurroundingText {
    pub fn new(text: String, cursor: u32, anchor: u32) -> Option<Self> {
        let cursor = cursor as usize;
        let anchor = anchor as usize;
        if !text.is_char_boundary(cursor) || !text.is_char_boundary(anchor) {
            return None;
        }
        // Both Qt offsets share the same prefix. Count it once, including
        // when the selection is collapsed (the common typing path).
        let first = cursor.min(anchor);
        let last = cursor.max(anchor);
        let start = text[..first].encode_utf16().count();
        let end = start + text[first..last].encode_utf16().count();
        let (cursor_units, anchor_units) = if cursor <= anchor {
            (i32::try_from(start).ok()?, i32::try_from(end).ok()?)
        } else {
            (i32::try_from(end).ok()?, i32::try_from(start).ok()?)
        };
        Some(Self {
            text,
            cursor_bytes: cursor,
            cursor_units,
            anchor_units,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> i32 {
        self.cursor_units
    }

    pub fn anchor(&self) -> i32 {
        self.anchor_units
    }

    /// A backward swipe extends by Unicode word boundaries. Include intervening
    /// spaces, keep each emoji intact, and never cross a paragraph break.
    pub fn erase_suffix(&self, steps: u32) -> Option<&str> {
        if steps == 0 || self.cursor_units != self.anchor_units || self.cursor_bytes == 0 {
            return None;
        }
        if self.cursor_bytes < self.text.len()
            && !self.text.grapheme_indices(true).any(|(i, _)| i == self.cursor_bytes)
        {
            return None;
        }
        let line = self.text[..self.cursor_bytes]
            .rsplit(['\r', '\n', '\u{2028}', '\u{2029}'])
            .next()?;
        let mut start = line.len();
        let mut remaining = steps;
        for (offset, segment) in line.split_word_bound_indices().rev() {
            if segment.trim().is_empty() {
                continue;
            }
            start = offset;
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        (start < line.len()).then_some(&line[start..])
    }

    // Bound work and memory even if a client sends a very long paragraph.
    #[cfg(feature = "qt-panel")]
    pub(crate) fn touch_context(&self) -> Option<(&str, &str)> {
        let prefix = self.word_before_cursor(0)?;
        let end = self.cursor_bytes - prefix.len();
        let start = self.text.ceil_char_boundary(end.saturating_sub(512));
        let history = self.text[start..end].rsplit(['\r', '\n']).next()?;
        Some((history, prefix))
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn touch_edit(&self, word: &str) -> Option<(String, i32, i32)> {
        let (history, prefix) = self.touch_context()?;
        let word = word.trim();
        if word.is_empty() || word.chars().any(char::is_control) {
            return None;
        }
        let before = prefix.encode_utf16().count() as i32;
        let next = self.text[self.cursor_bytes..].chars().next();
        let mut commit = String::with_capacity(word.len() + 2);
        if prefix.is_empty() && history.ends_with(['.', ',', '?', '!', ';', ':']) {
            commit.push(' ');
        }
        commit.push_str(word);
        // Advance over one existing space. Never separate the word from a
        // following comma, period or other closing punctuation.
        let replace_space = next == Some(' ');
        if next.is_none() || replace_space {
            commit.push(' ');
        }
        Some((commit, -before, before + i32::from(replace_space)))
    }

    pub fn word_prefix(&self) -> Option<&str> {
        self.word_before_cursor(2)
    }

    pub(crate) fn word_before_cursor(&self, minimum: usize) -> Option<&str> {
        if self.cursor_units != self.anchor_units
            || self.text[self.cursor_bytes..]
                .chars()
                .next()
                .is_some_and(char::is_alphabetic)
        {
            return None;
        }
        let before = &self.text[..self.cursor_bytes];
        let mut start = before.len();
        let mut count = 0;
        for (offset, ch) in before.char_indices().rev() {
            if !ch.is_alphabetic() {
                break;
            }
            if count == 32 {
                return None;
            }
            start = offset;
            count += 1;
        }
        (count >= minimum).then_some(&before[start..])
    }

    #[cfg(feature = "qt-panel")]
    pub(crate) fn ends_at_cursor(&self, suffix: &str, cursor: i32) -> bool {
        self.cursor_units == cursor
            && self.anchor_units == cursor
            && self.text[..self.cursor_bytes].ends_with(suffix)
    }

    pub fn replacement(&self, start: i32, length: i32) -> Option<Deletion> {
        // KWin translates this to before/after byte counts around the cursor.
        if start > 0 || length <= 0 || start.checked_add(length)? < 0 {
            return None;
        }
        let start_units = self.cursor_units.checked_add(start)?;
        let end_units = start_units.checked_add(length)?;
        let start_byte = byte_boundary(&self.text, start_units.try_into().ok()?)?;
        let end_byte = byte_boundary(&self.text, end_units.try_into().ok()?)?;
        Some(Deletion {
            index: -i32::try_from(self.cursor_bytes.checked_sub(start_byte)?).ok()?,
            length: (end_byte - start_byte).try_into().ok()?,
        })
    }
}

fn byte_boundary(text: &str, target: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, character) in text.char_indices() {
        if units == target {
            return Some(byte);
        }
        units += character.len_utf16();
        if units > target {
            return None;
        }
    }
    (units == target).then_some(text.len())
}

struct FocusedContext {
    token: FocusToken,
    serial: Option<u32>,
}

#[derive(Default)]
pub struct InputContext {
    generation: u64,
    active: Option<FocusedContext>,
}

impl InputContext {
    pub fn activate(&mut self) -> FocusToken {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("focus token overflow");
        let token = FocusToken(self.generation);
        self.active = Some(FocusedContext {
            token,
            serial: None,
        });
        token
    }

    pub fn deactivate(&mut self, token: FocusToken) {
        if self
            .active
            .as_ref()
            .is_some_and(|context| context.token == token)
        {
            self.active = None;
        }
    }

    pub fn set_serial(&mut self, token: FocusToken, serial: u32) {
        if let Some(context) = &mut self.active
            && context.token == token
        {
            context.serial = Some(serial);
        }
    }

    pub fn commit_serial(&self, token: FocusToken) -> Option<u32> {
        self.active
            .as_ref()
            .filter(|context| context.token == token)
            .and_then(|context| context.serial)
    }
}

#[cfg(all(test, feature = "qt-panel"))]
#[test]
fn touch_spaces_are_atomic_and_preserve_unicode_and_punctuation() {
    let at = |s: &str, i: u32| SurroundingText::new(s.into(), i, i).unwrap();
    let tr = at("😊 öğ", 9);
    assert_eq!(tr.touch_context(), Some(("😊 ", "öğ")));
    assert_eq!(tr.touch_edit("öğle"), Some(("öğle ".into(), -2, 2)));
    assert_eq!(tr.replacement(-2, 2), Some(Deletion { index: -4, length: 4 }));
    assert_eq!(at("hi ", 2).touch_edit("hill"), Some(("hill ".into(), -2, 3)));
    assert_eq!(at("hi,", 2).touch_edit("hill"), Some(("hill".into(), -2, 2)));
    assert_eq!(at("hi ", 3).touch_edit("there"), Some(("there ".into(), 0, 0)));
    assert_eq!(at("hi!", 3).touch_edit("Yes"), Some((" Yes ".into(), 0, 0)));
    assert_eq!(at("hi", 1).touch_context(), None);
    assert_eq!(SurroundingText::new("hi".into(), 2, 1).unwrap().touch_context(), None);
    assert_eq!(at("a", 1).touch_context(), Some(("", "a")));
    assert_eq!(at("", 0).touch_context(), Some(("", "")));
}
