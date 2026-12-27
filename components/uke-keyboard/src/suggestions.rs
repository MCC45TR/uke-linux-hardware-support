use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

#[derive(Default)]
pub(crate) struct Suggestions {
    dictionary: String,
    words: WordIndex,
    pressure: Option<File>,
}

#[path = "dawg.rs"]
mod dawg;

#[derive(Default)]
pub(crate) struct WordIndex {
    lexicon: Arc<Lexicon>,
    hot: RefCell<Hot>,
}

#[derive(Default)]
struct Lexicon {
    graph: dawg::Graph,
    // Two bits per entry. Only irregular spellings need another string.
    casing: Vec<u8>,
    mixed: Vec<(usize, Box<str>)>,
    turkish: bool,
}

// Only dictionary entries are cached. Never retain editor prefixes, results
// or swipe paths. Repeated scans earn a decoded block, single scans do not.
struct Block {
    rank: usize,
    text: String,
    ends: Vec<u32>,
}
impl Block {
    fn bytes(&self) -> usize {
        self.text.capacity() + 4 * self.ends.capacity()
    }
    fn visit(&self, emit: &mut impl FnMut(usize, &str)) {
        let mut start = 0;
        for (i, &end) in self.ends.iter().enumerate() {
            emit(self.rank + i, &self.text[start..end as usize]);
            start = end as usize;
        }
    }
}

#[derive(Default)]
struct Hot {
    blocks: VecDeque<Block>,
    recent: VecDeque<usize>,
}
impl Hot {
    const LIMIT: usize = 192 * 1024;
    fn scan(
        &mut self,
        graph: &dawg::Graph,
        ch: char,
        node: dawg::Node,
        emit: &mut impl FnMut(usize, &str),
    ) {
        let hits = self.recent.iter().filter(|&&r| r == node.rank).count();
        if self.recent.len() == 16 {
            self.recent.pop_front();
        }
        self.recent.push_back(node.rank);
        if let Some(i) = self.blocks.iter().position(|b| b.rank == node.rank) {
            let block = self.blocks.remove(i).unwrap();
            block.visit(emit);
            self.blocks.push_front(block);
            return;
        }
        let mut path = String::with_capacity(32);
        path.push(ch);
        let budget = match hits {
            0 => 0,
            1 => Self::LIMIT / 3,
            2..=3 => Self::LIMIT / 2,
            _ => Self::LIMIT,
        };
        if node.count * 5 > budget {
            graph.visit(node, &mut path, &mut |rank, word| {
                emit(rank, word);
                true
            });
            return;
        }
        let available = budget - node.count * 4;
        let mut block = Block {
            rank: node.rank,
            text: String::with_capacity(available),
            ends: Vec::with_capacity(node.count),
        };
        graph.visit(node, &mut path, &mut |rank, word| {
            emit(rank, word);
            if block.text.len() + word.len() <= available {
                block.text.push_str(word);
                block.ends.push(block.text.len() as u32);
            }
            true
        });
        if block.ends.len() != node.count {
            return;
        }
        block.text.shrink_to_fit();
        if block.bytes() > budget {
            return;
        }
        let mut used = self.blocks.iter().map(Block::bytes).sum::<usize>();
        while used + block.bytes() > Self::LIMIT || self.blocks.len() >= 6 {
            used -= self.blocks.pop_back().unwrap().bytes();
        }
        self.blocks.push_front(block);
    }
}

impl WordIndex {
    pub(crate) fn spelling(&self, i: usize, shift: bool, caps: bool) -> String {
        self.render(i, &self.lexicon.graph.word(i), shift, caps)
    }

    fn render(&self, i: usize, word: &str, shift: bool, caps: bool) -> String {
        let class = (self.lexicon.casing[i / 4] >> (2 * (i % 4))) & 3;
        let word = if class == 3 {
            let pos = self.lexicon.mixed.partition_point(|(index, _)| *index < i);
            &*self.lexicon.mixed[pos].1
        } else {
            word
        };
        display_word(
            word,
            self.lexicon.turkish,
            shift || class == 1,
            caps || class == 2,
        )
    }

    pub(crate) fn contains(&self, word: &str) -> bool {
        self.lexicon
            .graph
            .contains(&lowercase(word, self.lexicon.turkish))
    }

    pub(crate) fn scan(
        &self,
        mut accept: impl FnMut(char) -> bool,
        mut emit: impl FnMut(usize, &str),
    ) {
        let mut hot = self.hot.borrow_mut();
        for (ch, node) in self.lexicon.graph.roots() {
            if accept(ch) {
                hot.scan(&self.lexicon.graph, ch, node, &mut emit);
            }
        }
    }

    // The spelling and glide workers can share sealed pages. The weak
    // entry cannot keep a dictionary resident after idle or pressure eviction.
    fn open(file: File, turkish: bool) -> io::Result<Self> {
        #[derive(PartialEq, Eq)]
        struct Source(u64, u64, u64, i64, i64, bool);
        static SHARED: Mutex<Vec<(Source, Weak<Lexicon>)>> = Mutex::new(Vec::new());
        let meta = file.metadata()?;
        let id = Source(
            meta.dev(),
            meta.ino(),
            meta.len(),
            meta.ctime(),
            meta.ctime_nsec(),
            turkish,
        );
        let mut cache = SHARED.lock().unwrap_or_else(|err| err.into_inner());
        cache.retain(|(_, entry)| entry.strong_count() > 0);
        if let Some((_, entry)) = cache.iter().find(|(key, _)| *key == id)
            && let Some(lexicon) = entry.upgrade()
        {
            return Ok(Self {
                lexicon,
                hot: RefCell::default(),
            });
        }
        let index = Self::read(BufReader::with_capacity(128 * 1024, file), turkish)?;
        cache.push((id, Arc::downgrade(&index.lexicon)));
        Ok(index)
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
            let raw = line
                .split(|b| matches!(*b, b'/' | b'\t' | b' ' | b'\r' | b'\n'))
                .next()
                .unwrap_or_default();
            let Ok(word) = std::str::from_utf8(raw) else {
                continue;
            };
            // Bound recursion for malformed dictionary entries.
            if word.is_empty() || word.len() > 256 || !word.chars().all(char::is_alphabetic) {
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
            let end = u32::try_from(arena.len())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            ranges.push((start, end, original));
        }
        let word = |&(start, end, _): &(u32, u32, u32)| &arena[start as usize..end as usize];
        let original = |&(start, _, from): &(u32, u32, u32)| &arena[from as usize..start as usize];
        // A lowercase homograph wins even when the dictionary lists it last.
        ranges.sort_unstable_by(|a, b| {
            word(a)
                .cmp(word(b))
                .then_with(|| original(a).cmp(original(b)))
        });
        ranges.dedup_by(|a, b| word(a) == word(b));
        let mut index = Lexicon {
            graph: dawg::Graph::new(&ranges.iter().map(word).collect::<Vec<_>>()),
            casing: vec![0; ranges.len().div_ceil(4)],
            turkish,
            ..Lexicon::default()
        };
        for (i, range) in ranges.into_iter().enumerate() {
            let value = word(&range);
            let source = original(&range);
            if !source.is_empty() {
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
        }
        Ok(Self {
            lexicon: Arc::new(index),
            hot: RefCell::default(),
        })
    }
}

impl Suggestions {
    pub(crate) fn loaded(&self) -> bool {
        !self.words.lexicon.casing.is_empty()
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
        let caps =
            shift && prefix.chars().nth(1).is_some() && prefix.chars().all(char::is_uppercase);
        let words = self.words(locale);
        let mut result = Vec::new();
        if limit > 0 {
            words.lexicon.graph.complete(&folded, |i, word| {
                let candidate = words.render(i, word, shift, caps);
                if candidate != prefix {
                    result.push(candidate);
                }
                result.len() < limit
            });
        }
        result
    }

    pub(crate) fn words(&mut self, locale: &str) -> &WordIndex {
        self.select_language(locale);
        if self.dictionary.is_empty()
            && let Some(name) = language(locale)
        {
            self.dictionary = name.to_owned();
            self.words = dictionary_path(name)
                .and_then(|path| File::open(path).ok())
                .and_then(|file| WordIndex::open(file, name == "tr_TR").ok())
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
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/proc/pressure/memory")?;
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
    fn adaptive_scans_promote_evict_and_preserve_results() {
        let words = WordIndex::read(b"8\na\nb\nc\nd\ne\nf\ng\nh\n".as_slice(), false).unwrap();
        for ch in 'a'..='h' {
            for n in 0..3 {
                let mut result = vec![];
                words.scan(|c| c == ch, |_, word| result.push(word.to_owned()));
                assert_eq!(result, [ch.to_string()]);
                let cache = words.hot.borrow();
                assert_eq!(cache.blocks.iter().any(|b| b.text == ch.to_string()), n > 0);
                assert!(cache.blocks.iter().map(Block::bytes).sum::<usize>() <= Hot::LIMIT);
            }
        }
        let cache = words.hot.borrow();
        assert_eq!(cache.blocks.len(), 6);
        assert_eq!(cache.blocks.front().unwrap().text, "h");
        assert_eq!(cache.blocks.back().unwrap().text, "c");
    }

    #[test]
    fn active_readers_share_only_the_matching_dictionary() {
        let file = || File::open("Cargo.toml").unwrap();
        let first = WordIndex::open(file(), false).unwrap();
        let other = WordIndex::open(file(), true).unwrap();
        let second = WordIndex::open(file(), false).unwrap();
        assert!(Arc::ptr_eq(&first.lexicon, &second.lexicon));
        assert!(!Arc::ptr_eq(&first.lexicon, &other.lexicon));
        let weak = Arc::downgrade(&other.lexicon);
        drop(other);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn packs_sorted_unique_words_and_skips_flags_invalid_and_empty_lines() {
        let mut input = "8\nçay/xyz\r\n\nİz\tpo:noun\n3d\niz\nağaç\n"
            .as_bytes()
            .to_vec();
        input.extend_from_slice(b"\xff\nCat");
        let words = WordIndex::read(&input[..], true).unwrap();
        let mut seen = Vec::new();
        words.scan(|_| true, |i, word| seen.push((i, word.to_string())));
        assert_eq!(
            seen,
            [
                (0, "ağaç".into()),
                (1, "cat".into()),
                (2, "iz".into()),
                (3, "çay".into())
            ]
        );
        for _ in 0..3 {
            words.scan(|c| c == 'ç', |i, word| assert_eq!((i, word), (3, "çay")));
        }
        assert_eq!(words.hot.borrow().blocks.len(), 1);
        assert!(words.contains("iz"));
        assert!(!words.contains("i"));
        assert!(!words.contains("zzz"));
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
        assert!(!cache.loaded());
        assert!(cache.dictionary.is_empty());
        assert!(cache.suggest("../other", "iz").is_empty());
        assert!(cache.pressure().is_none());
    }

    #[test]
    fn offers_dictionary_spelling_without_overriding_lowercase_homographs() {
        let mut suggestions = Suggestions {
            dictionary: "tr_TR".into(),
            words: WordIndex::read(
                "9\nİzmir\nAnkara\nTBMM\nIğdır\nİTÜ\nGül\ngül\nOpenGL\niPhone\n".as_bytes(),
                true,
            )
            .unwrap(),
            pressure: None,
        };
        for (prefix, target) in [
            ("izm", "İzmir"),
            ("anka", "Ankara"),
            ("tb", "TBMM"),
            ("Tb", "TBMM"),
            ("ığd", "Iğdır"),
            ("it", "İTÜ"),
            ("ip", "iPhone"),
            ("op", "OpenGL"),
            ("gü", "gül"),
            ("Gü", "Gül"),
            ("İZM", "İZMİR"),
            ("tbmm", "TBMM"),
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
