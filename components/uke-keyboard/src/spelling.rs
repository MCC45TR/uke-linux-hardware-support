//! Local touch suggestions. Keep dictionary initialization and spelling searches
//! off both the Qt thread and the KWin request loop.
#[path = "spelling/predict.rs"]
mod predict;
use crate::input::FocusToken;
use crate::suggestions::{Suggestions, dictionary_path, language};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::{self, NonNull};
use std::sync::{Arc, Condvar, Mutex};
#[cfg(test)]
use std::sync::mpsc;
use std::time::Duration;

pub(crate) struct Request {
    pub focus: FocusToken,
    pub locale: String,
    pub prefix: String,
    pub history: String,
    pub limit: usize,
    pub generation: u64,
}

// One worker owns the dictionaries. Only the latest waiting context matters,
// even when an in-flight Hunspell call takes longer than a burst of edits.
#[derive(Default)]
struct Inbox {
    next: Option<Request>,
    // A prediction is in flight or the worker still owns dictionaries.
    active: bool,
    reset: bool,
    stopped: bool,
}

impl Inbox {
    fn idle(&self) -> bool {
        self.next.is_none() && !self.reset && !self.stopped
    }
}

#[derive(Default)]
struct Queue {
    inbox: Mutex<Inbox>,
    wake: Condvar,
}

pub(crate) struct Worker(Arc<Queue>);

impl Worker {
    pub(crate) fn send(&self, request: Request) -> Result<(), ()> {
        let mut inbox = self.0.inbox.lock().map_err(|_| ())?;
        let wake = inbox.idle();
        inbox.next = Some(request);
        if wake {
            self.0.wake.notify_one();
        }
        Ok(())
    }

    // Forget queued text synchronously. The worker can only interrupt a
    // native dictionary call when it returns, so the UI still checks focus
    // and generation before displaying a result.
    pub(crate) fn cancel(&self) {
        if let Ok(mut inbox) = self.0.inbox.lock() {
            inbox.next = None;
            if !inbox.active || inbox.reset {
                return;
            }
            inbox.reset = true;
            self.0.wake.notify_one();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Ok(mut inbox) = self.0.inbox.lock() {
            inbox.next = None;
            inbox.stopped = true;
            self.0.wake.notify_one();
        }
    }
}

enum Action {
    Predict(Request),
    Release,
}

impl Queue {
    fn current(&self) -> bool {
        self.inbox.lock().is_ok_and(|inbox| inbox.idle())
    }

    fn receive(&self, loaded: bool) -> Option<Action> {
        let mut inbox = self.inbox.lock().ok()?;
        inbox.active = loaded;
        let mut inbox = if loaded {
            self.wake.wait_timeout_while(inbox, Duration::from_secs(60), |s| s.idle()).ok()?.0
        } else {
            // A disabled or seed-only worker never arms an idle timer.
            self.wake.wait_while(inbox, |s| s.idle()).ok()?
        };
        if inbox.stopped {
            return None;
        }
        if std::mem::take(&mut inbox.reset) {
            // A new request may have arrived since cancellation. Release the
            // old dictionaries first and leave that request in the slot.
            return Some(Action::Release);
        }
        let next = inbox.next.take();
        inbox.active = next.is_some();
        Some(next.map_or(Action::Release, Action::Predict))
    }
}

pub(crate) fn start(
    publish: impl Fn(Request, Vec<String>) + Send + 'static,
) -> Option<Worker> {
    let queue = Arc::new(Queue::default());
    let worker = Worker(queue.clone());
    std::thread::Builder::new().name("keyboard-spelling".into()).spawn(move || {
        loop {
            let mut index = Suggestions::default();
            let mut checker = None;
            let mut current = String::new();
            loop {
                let loaded = index.loaded() || checker.is_some();
                let action = queue.receive(loaded);
                let Some(Action::Predict(request)) = action else {
                    if loaded {
                        // glibc can retain fragmented dictionary allocations.
                        // Reclaim free pages off the UI thread after dropping both.
                        drop((checker, index));
                        crate::release_free_pages();
                    }
                    if action.is_none() {
                        return;
                    }
                    break;
                };
                let Request { locale, prefix, .. } = &request;
                let name = language(locale).unwrap_or_default();
                if name != current {
                    index.select_language(locale);
                    checker = None;
                    current = name.to_owned();
                }
                let limit = request.limit.clamp(1, 12);
                let mut words = predict::predict(name, &request.history, prefix, limit);
                if !prefix.is_empty() && words.len() < limit && queue.current() {
                    for candidate in index.completions(locale, prefix, limit) {
                        if !words.contains(&candidate) {
                            words.push(candidate);
                            if words.len() == limit { break; }
                        }
                    }
                }
                // A broad prefix already offers good matches. Only pay for
                // fuzzy search on a sparse result, regardless of screen size.
                if queue.current() && words.len() < limit.div_ceil(3) && prefix.chars().nth(2).is_some()
                    && !index.words(locale).contains(prefix)
                {
                    let engine = checker.get_or_insert_with(|| dictionary_path(name)
                        .and_then(|path| Hunspell::open(&path)));
                    if let Some(engine) = engine && queue.current() {
                        engine.complete(prefix, &mut words, limit);
                    }
                }
                // Even a proper name outside the dictionary can be accepted.
                if words.is_empty() && !prefix.is_empty() && !name.is_empty() {
                    words.push(prefix.to_owned());
                }
                if queue.current() {
                    publish(request, words);
                }
            }
        }
    }).ok()?;
    Some(worker)
}

// Fedora ships the stable C interface in the existing hunspell runtime.
#[link(name = "libhunspell-1.7.so.0", modifiers = "+verbatim")]
unsafe extern "C" {
    fn Hunspell_create(aff: *const c_char, dic: *const c_char) -> *mut c_void;
    fn Hunspell_destroy(handle: *mut c_void);
    fn Hunspell_get_dic_encoding(handle: *mut c_void) -> *const c_char;
    fn Hunspell_spell(handle: *mut c_void, word: *const c_char) -> c_int;
    fn Hunspell_suggest(handle: *mut c_void, list: *mut *mut *mut c_char, word: *const c_char) -> c_int;
    fn Hunspell_free_list(handle: *mut c_void, list: *mut *mut *mut c_char, count: c_int);
}

struct Hunspell(NonNull<c_void>);

impl Hunspell {
    fn open(path: &Path) -> Option<Self> {
        let aff = path.with_extension("aff");
        if !aff.is_file() || !path.is_file() {
            return None;
        }
        let aff = CString::new(aff.as_os_str().as_encoded_bytes()).ok()?;
        let dic = CString::new(path.as_os_str().as_encoded_bytes()).ok()?;
        // SAFETY: both paths are terminated and live through creation. The
        // encoding is borrowed from the handle and checked before use.
        unsafe {
            let engine = Self(NonNull::new(Hunspell_create(aff.as_ptr(), dic.as_ptr()))?);
            let encoding = Hunspell_get_dic_encoding(engine.0.as_ptr());
            (!encoding.is_null() && CStr::from_ptr(encoding).to_bytes().eq_ignore_ascii_case(b"UTF-8"))
                .then_some(engine)
        }
    }

    fn complete(&mut self, prefix: &str, words: &mut Vec<String>, limit: usize) {
        let Ok(word) = CString::new(prefix) else { return };
        let handle = self.0.as_ptr();
        // SAFETY: this thread owns the handle. Copy UTF-8 candidates before
        // freeing the entire list with the same handle and original count.
        unsafe {
            if Hunspell_spell(handle, word.as_ptr()) != 0 {
                return;
            }
            let mut list = ptr::null_mut();
            let count = Hunspell_suggest(handle, &mut list, word.as_ptr());
            if count > 0 && !list.is_null() {
                for entry in std::slice::from_raw_parts(list, count as usize) {
                    if words.len() >= limit { break; }
                    if !entry.is_null() && let Ok(text) = CStr::from_ptr(*entry).to_str()
                        && !text.is_empty() && text != prefix && !words.iter().any(|w| w == text)
                    {
                        words.push(text.to_owned());
                    }
                }
                Hunspell_free_list(handle, &mut list, count);
            }
        }
    }
}

impl Drop for Hunspell {
    fn drop(&mut self) {
        // SAFETY: unique non-null handle returned by Hunspell_create.
        unsafe { Hunspell_destroy(self.0.as_ptr()) }
    }
}

#[test]
fn system_hunspell_corrects_typos_without_duplicates_or_autocorrection() {
    let path = dictionary_path("en_US").unwrap();
    let mut engine = Hunspell::open(&path).expect("Fedora English test dictionary");
    let mut words = vec!["help".to_owned()];
    engine.complete("hello", &mut words, 3);
    assert_eq!(words, ["help"]);
    engine.complete("helllo", &mut words, 3);
    assert!(words.iter().any(|word| word == "hello"));
    let before = words.clone();
    engine.complete("helllo", &mut words, 3);
    assert_eq!(words, before);
    assert!(words.len() <= 3);
    assert!(Hunspell::open(Path::new("/nonexistent/missing.dic")).is_none());
}

#[test]
fn worker_switches_dictionaries_and_returns_only_local_candidates() {
    let focus = crate::input::InputContext::default().activate();
    let (tx, rx) = mpsc::channel();
    let worker = start(move |request, words| tx.send((request, words)).unwrap()).unwrap();
    for (locale, prefix) in [("en_US", "keyboar"), ("../other", "keyboar"), ("en_US", "helllo")] {
        worker.send(Request { focus, locale: locale.into(), prefix: prefix.into(), history: String::new(), limit: 6, generation: 1 }).unwrap();
        let (response, words) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((response.focus, response.locale.as_str(), response.prefix.as_str()), (focus, locale, prefix));
        match (locale, prefix) {
            ("en_US", "keyboar") => assert!(words.iter().any(|word| word == "keyboard")),
            ("en_US", "helllo") => assert!(words.iter().any(|word| word == "hello")),
            _ => assert!(words.is_empty()),
        }
    }
}

#[test]
fn width_limits_completions_and_next_words_without_padding() {
    let focus = crate::input::InputContext::default().activate();
    let (tx, rx) = mpsc::channel();
    let worker = start(move |_, words| tx.send(words).unwrap()).unwrap();
    for (history, prefix, limit) in [("", "a", 8), ("hello ", "", 7), ("hello ", "", 2), ("", "", 12)] {
        worker.send(Request {
            focus, locale: "en_US".into(), prefix: prefix.into(),
            history: history.into(), limit, generation: 1,
        }).unwrap();
        let words = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(words.len(), limit);
        assert_eq!(words.iter().collect::<std::collections::BTreeSet<_>>().len(), limit);
        if !history.is_empty() { assert_eq!(words[0], "world"); }
    }
}

#[cfg(test)]
mod worker_tests {
    use super::*;

    fn request(generation: u64) -> Request {
        Request {
            focus: crate::input::InputContext::default().activate(),
            locale: "en_US".into(),
            prefix: String::new(),
            history: "hello ".into(),
            limit: 3,
            generation,
        }
    }

    #[test]
    fn cancel_without_work_does_not_wake_an_empty_worker() {
        let queue = Arc::new(Queue::default());
        let worker = Worker(queue.clone());
        worker.cancel();
        assert!(queue.current());
        worker.send(request(1)).unwrap();
        worker.cancel();
        assert!(queue.current());
        worker.send(request(2)).unwrap();
        assert!(matches!(queue.receive(false), Some(Action::Predict(r)) if r.generation == 2));
        worker.cancel();
        worker.cancel();
        assert!(matches!(queue.receive(true), Some(Action::Release)));
        assert!(queue.current());
    }

    #[test]
    fn replace_waiting_edits_and_clear_before_reusing_the_worker() {
        let queue = Arc::new(Queue::default());
        let worker = Worker(queue.clone());
        assert!(queue.current());
        for generation in 1..=512 {
            worker.send(request(generation)).unwrap();
        }
        assert!(!queue.current());
        assert!(matches!(queue.receive(false), Some(Action::Predict(r)) if r.generation == 512));
        assert!(queue.current());
        worker.send(request(513)).unwrap();
        worker.cancel();
        assert!(queue.inbox.lock().unwrap().next.is_none());
        assert!(!queue.current());
        worker.send(request(514)).unwrap();
        assert!(matches!(queue.receive(true), Some(Action::Release)));
        assert!(matches!(queue.receive(false), Some(Action::Predict(r)) if r.generation == 514));
        drop(worker);
        assert!(queue.receive(true).is_none());
    }

    #[test]
    fn privacy_change_drops_waiting_context_and_allows_a_new_editor() {
        let (entered, events) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let worker = start(move |r, _| {
            entered.send(r.generation).unwrap();
            if r.generation == 1 {
                gate.recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }).unwrap();
        let timeout = Duration::from_secs(10);
        worker.send(request(1)).unwrap();
        assert_eq!(events.recv_timeout(timeout), Ok(1));
        worker.send(request(2)).unwrap();
        worker.cancel();
        worker.send(request(3)).unwrap();
        resume.send(()).unwrap();
        assert_eq!(events.recv_timeout(timeout), Ok(3));
        drop(worker);
        assert_eq!(events.recv_timeout(timeout), Err(mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn disconnect_discards_pending_text_even_during_a_slow_callback() {
        let (entered, events) = mpsc::channel();
        let (resume, gate) = mpsc::channel();
        let worker = start(move |r, _| {
            entered.send(r.generation).unwrap();
            if r.generation == 1 {
                gate.recv_timeout(Duration::from_secs(10)).unwrap();
            }
        }).unwrap();
        worker.send(request(1)).unwrap();
        assert_eq!(events.recv_timeout(Duration::from_secs(10)), Ok(1));
        for generation in 2..=257 {
            worker.send(request(generation)).unwrap();
        }
        drop(worker);
        resume.send(()).unwrap();
        assert_eq!(
            events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
