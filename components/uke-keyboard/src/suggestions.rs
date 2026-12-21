use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Suggestions {
    dictionary: String,
    words: WordIndex,
    pressure: Option<File>,
}

// Sorted UTF-8 bytes, one exclusive end per word. Group boundaries let glide
// reject an entire initial without looking up every word's first and last key.
#[derive(Default)]
pub(crate) struct WordIndex {
    text: String,
    ends: Vec<u32>,
    initials: Vec<(char, usize)>,
    // Two bits per entry. Only irregular spellings need another string.
    casing: Vec<u8>,
    mixed: Vec<(usize, Box<str>)>,
    turkish: bool,
}

impl WordIndex {
    fn get(&self, index: usize) -> &str {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.text[start as usize..self.ends[index] as usize]
    }

    pub(crate) fn spelling(&self, i: usize, shift: bool, caps: bool) -> String {
        let class = (self.casing[i / 4] >> (2 * (i % 4))) & 3;
        let word = if class == 3 {
            let pos = self.mixed.partition_point(|(index, _)| *index < i);
            &*self.mixed[pos].1
        } else {
            self.get(i)
        };
        display_word(word, self.turkish, shift || class == 1, caps || class == 2)
    }

    fn lower_bound(&self, prefix: &str) -> usize {
        let mut lo = 0;
        let mut hi = self.ends.len();
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.get(mid) < prefix {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    pub(crate) fn contains(&self, word: &str) -> bool {
        let folded = lowercase(word, self.turkish);
        let i = self.lower_bound(&folded);
        i < self.ends.len() && self.get(i) == folded
    }

    pub(crate) fn starting_with(
        &self,
        mut accept: impl FnMut(char) -> bool,
    ) -> impl Iterator<Item = (usize, &str)> {
        self.initials.iter().enumerate().filter_map(move |(i, &(initial, start))| {
            let end = self.initials.get(i + 1).map_or(self.ends.len(), |&(_, n)| n);
            accept(initial).then_some(start..end)
        }).flatten().map(move |i| (i, self.get(i)))
    }

    pub(crate) fn read(mut source: impl BufRead, turkish: bool) -> io::Result<Self> {
        // Do not allocate a String for each Hunspell affix list. The Turkish
        // dictionary's flags are much larger than the words we need.
        let mut line = Vec::new();
        source.read_until(b'\n', &mut line)?;
        let mut arena = String::new();
        let mut ranges = Vec::new();
        loop {
            line.clear();
            if source.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            let raw = line.split(|b| matches!(*b, b'/' | b'\t' | b' ' | b'\r' | b'\n'))
                .next().unwrap_or_default();
            let Ok(word) = std::str::from_utf8(raw) else { continue };
            if word.is_empty() || !word.chars().all(char::is_alphabetic) {
                continue;
            }
            let original = arena.len() as u32;
            let start = if word.chars().any(char::is_uppercase) {
                arena.push_str(word);
                let start = u32::try_from(arena.len())
                    .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
                arena.push_str(&lowercase(word, turkish));
                start
            } else {
                arena.push_str(word);
                original
            };
            let end = u32::try_from(arena.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            ranges.push((start, end, original));
        }
        let word = |&(start, end, _): &(u32, u32, u32)| &arena[start as usize..end as usize];
        let original = |&(start, _, from): &(u32, u32, u32)| &arena[from as usize..start as usize];
        // A lowercase homograph wins even when the dictionary lists it last.
        ranges.sort_unstable_by(|a, b| word(a).cmp(word(b))
            .then_with(|| original(a).cmp(original(b))));
        ranges.dedup_by(|a, b| word(a) == word(b));
        let mut index = Self {
            text: String::with_capacity(ranges.iter().map(|&(a, b, _)| (b - a) as usize).sum()),
            ends: Vec::with_capacity(ranges.len()),
            casing: vec![0; ranges.len().div_ceil(4)],
            turkish,
            ..Self::default()
        };
        for range in ranges {
            let value = word(&range);
            let Some(initial) = value.chars().next() else { continue };
            if index.initials.last().map(|entry| entry.0) != Some(initial) {
                index.initials.push((initial, index.ends.len()));
            }
            let source = original(&range);
            if !source.is_empty() {
                let i = index.ends.len();
                let class = if source == display_word(value, turkish, true, false) {
                    1
                } else if source == display_word(value, turkish, false, true) {
                    2
                } else {
                    index.mixed.push((i, source.into()));
                    3
                };
                index.casing[i / 4] |= class << (2 * (i % 4));
            }
            index.text.push_str(value);
            index.ends.push(index.text.len() as u32);
        }
        Ok(index)
    }
}

impl Suggestions {
    pub(crate) fn loaded(&self) -> bool {
        !self.words.ends.is_empty()
    }

    pub(crate) fn select_language(&mut self, locale: &str) {
        if !self.dictionary.is_empty() && language(locale) != Some(self.dictionary.as_str()) {
            *self = Self::default();
        }
    }

    pub(crate) fn pressure(&self) -> Option<&File> {
        self.pressure.as_ref()
    }

    pub(crate) fn suggest(&mut self, locale: &str, prefix: &str) -> Vec<String> {
        self.select_language(locale);
        if prefix.chars().nth(1).is_none() {
            return Vec::new();
        }
        self.completions(locale, prefix, 3)
    }

    pub(crate) fn completions(&mut self, locale: &str, prefix: &str, limit: usize) -> Vec<String> {
        let turkish = language(locale) == Some("tr_TR");
        let folded = lowercase(prefix, turkish);
        let shift = prefix.starts_with(char::is_uppercase);
        let caps = shift && prefix.chars().nth(1).is_some() && prefix.chars().all(char::is_uppercase);
        let words = self.words(locale);
        (words.lower_bound(&folded)..words.ends.len())
            .take_while(|&i| words.get(i).starts_with(&folded))
            .map(|i| words.spelling(i, shift, caps))
            .filter(|candidate| candidate != prefix)
            .take(limit)
            .collect()
    }

    pub(crate) fn words(&mut self, locale: &str) -> &WordIndex {
        self.select_language(locale);
        if self.dictionary.is_empty() && let Some(name) = language(locale) {
            self.dictionary = name.to_owned();
            self.words = dictionary_path(name)
                .and_then(|path| File::open(path).ok())
                .and_then(|file| WordIndex::read(BufReader::new(file), name == "tr_TR").ok())
                .unwrap_or_default();
            if self.loaded() {
                self.pressure = pressure_watch().ok();
            }
        }
        &self.words
    }
}

// A per-open PSI event, never a global threshold change. Non-privileged
// clients use a two-second window. No timer or dedicated monitoring thread.
fn pressure_watch() -> io::Result<File> {
    let mut file = OpenOptions::new().read(true).write(true).open("/proc/pressure/memory")?;
    file.write_all(b"some 200000 2000000\n")?;
    Ok(file)
}

pub(crate) fn language(locale: &str) -> Option<&str> {
    let name = locale.split('@').next()?;
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(name)
}

pub(crate) fn dictionary_path(locale: &str) -> Option<PathBuf> {
    Some(PathBuf::from(format!(
        "/usr/share/hunspell/{}.dic",
        language(locale)?
    )))
}

pub(crate) fn lowercase(text: &str, turkish: bool) -> String {
    if turkish {
        text.replace('I', "ı").replace('İ', "i").to_lowercase()
    } else {
        text.to_lowercase()
    }
}

pub(crate) fn display_word(word: &str, turkish: bool, shift: bool, caps: bool) -> String {
    if !shift && !caps {
        return word.to_owned();
    }
    if caps {
        return if turkish {
            word.replace('i', "İ").to_uppercase()
        } else {
            word.to_uppercase()
        };
    }
    let mut letters = word.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    let mut result = if turkish && first == 'i' {
        "İ".into()
    } else {
        first.to_uppercase().collect::<String>()
    };
    result.push_str(letters.as_str());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_sorted_unique_words_and_skips_flags_invalid_and_empty_lines() {
        let mut input = "8\nçay/xyz\r\n\nİz\tpo:noun\n3d\niz\nağaç\n".as_bytes().to_vec();
        input.extend_from_slice(b"\xff\nCat");
        let words = WordIndex::read(&input[..], true).unwrap();
        assert_eq!(words.starting_with(|_| true).map(|(_, word)| word).collect::<Vec<_>>(), ["ağaç", "cat", "iz", "çay"]);
        assert_eq!(words.starting_with(|c| c == 'ç').next(), Some((3, "çay")));
        assert_eq!(words.lower_bound(""), 0);
        assert_eq!(words.lower_bound("i"), 2);
        assert_eq!(words.lower_bound("ı"), 4);
        assert!(words.contains("iz"));
        assert!(!words.contains("i"));
        assert!(!words.contains("zzz"));
        assert_eq!(words.text.len(), "ağaçcatizçay".len());
        assert_eq!(words.ends.len() * size_of::<u32>(), 16);
    }

    #[test]
    fn locale_changes_evict_without_prefetching_and_variants_reuse() {
        let mut cache = Suggestions {
            dictionary: "tr_TR".into(),
            words: WordIndex::read("3\nizci\nizle\nİZCİ\n".as_bytes(), true).unwrap(),
            pressure: None,
        };
        assert!(cache.words.contains("İZCİ"));
        assert!(!cache.words.contains("IZCI"));
        assert_eq!(cache.suggest("tr_TR@f", "iz"), ["izci", "izle"]);
        assert!(cache.suggest("en_US", "h").is_empty());
        assert!(cache.words.text.is_empty());
        assert!(cache.dictionary.is_empty());
        assert!(cache.suggest("../other", "iz").is_empty());
        assert!(cache.pressure().is_none());
    }

    #[test]
    fn offers_dictionary_spelling_without_overriding_lowercase_homographs() {
        let mut suggestions = Suggestions {
            dictionary: "tr_TR".into(),
            words: WordIndex::read(
                "9\nİzmir\nAnkara\nTBMM\nIğdır\nİTÜ\nGül\ngül\nOpenGL\niPhone\n".as_bytes(), true,
            ).unwrap(),
            pressure: None,
        };
        for (prefix, target) in [
            ("izm", "İzmir"), ("anka", "Ankara"), ("tb", "TBMM"), ("Tb", "TBMM"),
            ("ığd", "Iğdır"), ("it", "İTÜ"), ("ip", "iPhone"), ("op", "OpenGL"),
            ("gü", "gül"), ("Gü", "Gül"), ("İZM", "İZMİR"), ("tbmm", "TBMM"),
        ] {
            assert_eq!(suggestions.suggest("tr_TR@f", prefix), [target], "{prefix}");
        }
        assert!(suggestions.suggest("tr_TR", "TBMM").is_empty());
        assert!(suggestions.suggest("tr_TR", "İzmir").is_empty());
    }

    #[test]
    fn completes_turkish_prefixes_with_the_correct_case() {
        let mut suggestions = Suggestions {
            dictionary: "tr_TR".into(),
            words: WordIndex::read("4\niz\nizci\nizleme\nışık\n".as_bytes(), true).unwrap(),
            pressure: None,
        };
        assert_eq!(suggestions.suggest("tr_TR@f", "İz"), ["İzci", "İzleme"]);
        assert_eq!(suggestions.suggest("tr_TR", "IŞ"), ["IŞIK"]);
        assert!(suggestions.suggest("tr_TR", "i").is_empty());
    }
}
