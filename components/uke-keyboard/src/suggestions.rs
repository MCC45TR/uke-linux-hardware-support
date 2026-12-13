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
}

impl WordIndex {
    fn get(&self, index: usize) -> &str {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.text[start as usize..self.ends[index] as usize]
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

    pub(crate) fn starting_with(
        &self,
        mut accept: impl FnMut(char) -> bool,
    ) -> impl Iterator<Item = &str> {
        self.initials.iter().enumerate().filter_map(move |(i, &(initial, start))| {
            let end = self.initials.get(i + 1).map_or(self.ends.len(), |&(_, n)| n);
            accept(initial).then_some(start..end)
        }).flatten().map(move |i| self.get(i))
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
            let start = arena.len() as u32;
            if word.chars().any(char::is_uppercase) {
                arena.push_str(&lowercase(word, turkish));
            } else {
                arena.push_str(word);
            }
            let end = u32::try_from(arena.len()).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            ranges.push((start, end));
        }
        let word = |&(start, end): &(u32, u32)| &arena[start as usize..end as usize];
        ranges.sort_unstable_by(|a, b| word(a).cmp(word(b)));
        ranges.dedup_by(|a, b| word(a) == word(b));
        let mut index = Self {
            text: String::with_capacity(ranges.iter().map(|&(a, b)| (b - a) as usize).sum()),
            ends: Vec::with_capacity(ranges.len()),
            initials: Vec::new(),
        };
        for range in ranges {
            let value = word(&range);
            let Some(initial) = value.chars().next() else { continue };
            if index.initials.last().map(|entry| entry.0) != Some(initial) {
                index.initials.push((initial, index.ends.len()));
            }
            index.text.push_str(value);
            index.ends.push(index.text.len() as u32);
        }
        Ok(index)
    }
}

impl Suggestions {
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
        let turkish = language(locale) == Some("tr_TR");
        let folded = lowercase(prefix, turkish);
        let words = self.words(locale);
        (words.lower_bound(&folded)..words.ends.len())
            .map(|i| words.get(i))
            .take_while(|word| word.starts_with(&folded))
            .filter(|&word| word != folded.as_str())
            .take(3)
            .map(|word| match_case(word, prefix, turkish))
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
            if !self.words.ends.is_empty() {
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

fn match_case(word: &str, prefix: &str, turkish: bool) -> String {
    let mut letters = word.chars();
    if prefix.chars().all(char::is_uppercase) {
        if turkish {
            return word.replace('i', "İ").to_uppercase();
        }
        return word.to_uppercase();
    }
    if prefix.starts_with(char::is_uppercase)
        && let Some(first) = letters.next()
    {
        let capital = if turkish && first == 'i' {
            "İ".into()
        } else {
            first.to_uppercase().to_string()
        };
        return capital + letters.as_str();
    }
    word.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_sorted_unique_words_and_skips_flags_invalid_and_empty_lines() {
        let mut input = "8\nçay/xyz\r\n\nİz\tpo:noun\n3d\niz\nağaç\n".as_bytes().to_vec();
        input.extend_from_slice(b"\xff\nCat");
        let words = WordIndex::read(&input[..], true).unwrap();
        assert_eq!(words.starting_with(|_| true).collect::<Vec<_>>(), ["ağaç", "cat", "iz", "çay"]);
        assert_eq!(words.starting_with(|c| c == 'ç').next(), Some("çay"));
        assert_eq!(words.lower_bound(""), 0);
        assert_eq!(words.lower_bound("i"), 2);
        assert_eq!(words.lower_bound("ı"), 4);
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
        assert_eq!(cache.suggest("tr_TR@f", "iz"), ["izci", "izle"]);
        assert!(cache.suggest("en_US", "h").is_empty());
        assert!(cache.words.text.is_empty());
        assert!(cache.dictionary.is_empty());
        assert!(cache.suggest("../other", "iz").is_empty());
        assert!(cache.pressure().is_none());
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
