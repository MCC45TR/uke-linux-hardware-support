use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use dbus::Message;
use dbus::arg::Array;
use dbus::blocking::{BlockingSender, Connection};

use crate::kwin_dbus::TIMEOUT;

const SERVICE: &str = "org.kde.klipper";
const PATH: &str = "/klipper";
const INTERFACE: &str = "org.kde.klipper.klipper";
const MAX_ENTRIES: usize = 50;
pub(crate) const MAX_PINS: usize = 20;
const MAX_ENTRY_BYTES: usize = 60 * 1024;
const MAX_TOTAL_BYTES: usize = 512 * 1024;
const MAX_PREVIEW_CHARS: usize = 80;

#[derive(Default)]
pub(crate) struct History {
    pub text: Vec<String>,
    pub images: Vec<(usize, u32, u32)>,
}

pub(crate) fn history(bus: &Connection) -> Option<History> {
    let reply = call(bus, "getClipboardHistoryMenu")?;
    let items: Array<'_, &str, _> = reply.read1().ok()?;
    let mut images = Vec::new();
    let labels = items.enumerate().map(|(index, item)| {
        if index < MAX_ENTRIES && let Some((width, height)) = image_size(item) {
            images.push((index, width, height));
        }
        item
    });
    Some(History {
        text: text_entries(labels, MAX_ENTRIES, MAX_TOTAL_BYTES),
        images,
    })
}

const CHANGES: &str = "type='signal',sender='org.kde.klipper',path='/klipper',interface='org.kde.klipper.klipper',member='clipboardHistoryUpdated'";

// Do not fetch the clipboard to monitor inactivity. While enabled, add a
// single deadline to the existing session poll, reset by Klipper's signal.
#[derive(Default)]
pub(crate) struct Expiry {
    delay: Option<Duration>,
    pub deadline: Option<Instant>,
}

impl Expiry {
    fn duration(minutes: u32) -> Option<Duration> {
        matches!(minutes, 1 | 5 | 15 | 60).then(|| Duration::from_secs(u64::from(minutes) * 60))
    }

    pub fn configure(&mut self, bus: &Connection, minutes: u32) {
        let delay = Self::duration(minutes);
        match (self.delay, delay) {
            (Some(_), None) => {
                let _ = bus.remove_match_no_cb(CHANGES);
            }
            (None, Some(_)) if bus.add_match_no_cb(CHANGES).is_err() => return,
            _ => (),
        }
        self.delay = delay;
        self.restart(Instant::now());
    }

    fn restart(&mut self, now: Instant) {
        self.deadline = self.delay.map(|delay| now + delay);
    }

    pub fn observe(&mut self, message: &Message) {
        if self.delay.is_some()
            && message.msg_type() == dbus::MessageType::Signal
            && message.interface().is_some_and(|name| name == INTERFACE)
            && message.path().is_some_and(|path| path == PATH)
            && message.member().is_some_and(|member| member == "clipboardHistoryUpdated")
        {
            self.restart(Instant::now());
        }
    }

    // RemoveMatch gives a bus ordering boundary. Drain earlier notifications
    // before clearing, and avoid rearming on our own history-cleared signal.
    pub fn pause_if_due(&mut self, bus: &Connection) -> bool {
        if !self.deadline.is_some_and(|due| Instant::now() >= due) {
            return false;
        }
        if bus.remove_match_no_cb(CHANGES).is_err() {
            self.deadline = None;
            return false;
        }
        true
    }

    pub fn finish(&mut self, bus: &Connection, unlocked: bool) -> bool {
        let due = self.deadline.is_some_and(|due| Instant::now() >= due);
        if due {
            self.deadline = None;
        }
        let cleared = due && unlocked && clear_history(bus);
        if bus.add_match_no_cb(CHANGES).is_err() {
            *self = Self::default();
        }
        cleared
    }
}

pub(crate) fn clear_history(bus: &Connection) -> bool {
    call(bus, "clearClipboardHistory").is_some()
}

pub(crate) fn saved_pins(pins: Vec<String>) -> Vec<String> {
    text_entries(
        pins.iter().map(String::as_str),
        MAX_PINS,
        MAX_PINS * MAX_ENTRY_BYTES,
    )
}

fn call(bus: &Connection, method: &str) -> Option<Message> {
    let mut request = Message::new_method_call(SERVICE, PATH, INTERFACE, method).ok()?;
    request.set_auto_start(false);
    bus.send_with_reply_and_block(request, TIMEOUT).ok()
}

fn text_entries<'a>(
    items: impl IntoIterator<Item = &'a str>,
    limit: usize,
    mut remaining: usize,
) -> Vec<String> {
    let mut entries = Vec::<String>::new();
    for item in items {
        if item.len() > remaining.min(MAX_ENTRY_BYTES)
            || item.trim().is_empty()
            || item.contains('\0')
            || image_size(item).is_some()
            || entries.iter().any(|entry| entry == item)
        {
            continue;
        }
        entries.push(item.to_owned());
        remaining -= item.len();
        if entries.len() == limit {
            break;
        }
    }
    entries
}

fn image_size(item: &str) -> Option<(u32, u32)> {
    let (w, h) = item.strip_prefix("▨ ")?.split_once(['x', '×'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

// Plasma 6 Klipper exports size labels, not file URLs. Use only rows
// advertised by its live menu, in the same order, on known version 3.
const IMAGE_IDS: &str = "
    SELECT CASE WHEN a.data_uuid IS NOT NULL AND COALESCE(m.text, '') = ''
                AND length(m.uuid) = 40 AND length(a.data_uuid) = 40
           THEN m.uuid || '/' || a.data_uuid ELSE '' END
    FROM main AS m LEFT JOIN aux AS a ON m.uuid = a.uuid AND a.mimetype = 'image/png'
    WHERE (SELECT db_version FROM version LIMIT 1) = 3
    ORDER BY m.last_used_time DESC, m.added_time DESC LIMIT 50";

fn image_ids(value: &str) -> Option<(&str, &str)> {
    let (item, data) = value.split_once('/')?;
    let valid = |id: &str| id.len() == 40 && id.bytes().all(|c| c.is_ascii_hexdigit());
    (valid(item) && valid(data)).then_some((item, data))
}

fn fits_preview(w: u32, h: u32) -> bool {
    (1..=16384).contains(&w) && (1..=16384).contains(&h)
        && u64::from(w) * u64::from(h) <= 16 * 1024 * 1024
}

fn checked_image(root: &std::path::Path, ids: &str, w: u32, h: u32) -> Option<String> {
    if !fits_preview(w, h) {
        return None;
    }
    let (item, data) = image_ids(ids)?;
    let directory = root.join("data").join(item);
    if !directory.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let path = directory.join(data);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 24 * 1024 * 1024 {
        return None;
    }
    let mut header = [0; 24];
    std::fs::File::open(&path).ok()?.read_exact(&mut header).ok()?;
    if &header[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"
        || header[16..20] != w.to_be_bytes() || header[20..24] != h.to_be_bytes()
    {
        return None;
    }
    Some(path.to_str()?.to_owned())
}

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))
}

pub(crate) fn previews(images: &[(usize, u32, u32)]) -> Vec<(String, u32, u32)> {
    let Some(root) = data_home().map(|path| path.join("klipper")) else {
        return Vec::new();
    };
    let database = root.join("history3.sqlite");
    if images.is_empty() || !root.symlink_metadata().is_ok_and(|m| m.is_dir())
        || !root.join("data").symlink_metadata().is_ok_and(|m| m.is_dir())
        || !database.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Vec::new();
    }
    let Some(path) = database.to_str() else { return Vec::new() };
    let rows = crate::qt_panel::clipboard_image_ids(path, IMAGE_IDS);
    images.iter().filter_map(|&(index, w, h)| {
        let path = checked_image(&root, rows.get(index)?, w, h)?;
        Some((path, w, h))
    }).collect()
}

pub(crate) fn preview(text: &str) -> String {
    let mut chars = text.chars();
    let mut caption: String = chars
        .by_ref()
        .take(MAX_PREVIEW_CHARS)
        .map(|value| if value.is_control() { ' ' } else { value })
        .collect();
    if chars.next().is_some() {
        caption.push('…');
    }
    caption
}

// Keep one code point per source character so that matches can be mapped
// back to a bounded excerpt of the original text. Accept both Turkish and
// ASCII keyboards for the four common forms of I.
fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            'I' | 'İ' | 'ı' => 'i',
            c if c.is_whitespace() => ' ',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect()
}

pub(crate) fn search<'a>(
    entries: impl Iterator<Item = &'a String>,
    query: &str,
) -> Vec<(usize, String)> {
    let needle = fold(query);
    if needle.is_empty() || needle.chars().count() > 64 {
        return Vec::new();
    }
    entries.enumerate().filter_map(|(row, entry)| {
        let folded = fold(entry);
        let pos = folded.find(&needle)?;
        let start = folded[..pos].chars().count().saturating_sub(10);
        let caption = match entry.char_indices().nth(start) {
            Some((offset, _)) if offset > 0 => format!("…{}", preview(&entry[offset..])),
            _ => preview(entry),
        };
        Some((row, caption))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_expiry_is_opt_in_and_restarts_without_reading_content() {
        let mut timer = Expiry::default();
        let now = Instant::now();
        timer.restart(now);
        assert!(timer.deadline.is_none());
        for value in [0, 2, 30, 61, u32::MAX] {
            assert_eq!(Expiry::duration(value), None);
        }
        for value in [1, 5, 15, 60] {
            let delay = Duration::from_secs(u64::from(value) * 60);
            timer.delay = Expiry::duration(value);
            timer.restart(now);
            assert_eq!(timer.deadline, Some(now + delay));
            let change = now + Duration::from_secs(55);
            timer.restart(change);
            assert_eq!(timer.deadline, Some(change + delay));
            timer.delay = None;
            timer.restart(change);
            assert!(timer.deadline.is_none());
        }
    }

    #[test]
    fn keeps_exact_text_and_omits_image_labels_and_duplicate_entries() {
        assert_eq!(
            text_entries(
                [
                    "",
                    "  ",
                    "▨ 640x480",
                    "a\0b",
                    "Türkçe\ntext",
                    "Türkçe\ntext"
                ],
                MAX_ENTRIES,
                MAX_TOTAL_BYTES,
            ),
            ["Türkçe\ntext"]
        );
        assert_eq!(preview("Türkçe\ntext"), "Türkçe text");
    }

    #[test]
    fn limits_retained_bytes_and_shortens_previews_on_character_boundaries() {
        let very_long = "a".repeat(MAX_ENTRY_BYTES + 1);
        assert_eq!(
            text_entries([very_long.as_str(), "usable"], MAX_ENTRIES, MAX_TOTAL_BYTES),
            ["usable"]
        );
        let long = "ğ".repeat(MAX_PREVIEW_CHARS + 1);
        assert_eq!(
            preview(&long),
            format!("{}…", "ğ".repeat(MAX_PREVIEW_CHARS))
        );
    }

    #[test]
    fn searches_full_entries_without_changing_source_rows_or_text() {
        let entries = [
            "Unrelated".to_owned(),
            format!("{}İZMİR\nIŞIK", "😀".repeat(110)),
            "İzmir ışık".to_owned(),
            "başka".to_owned(),
        ];
        let matches = search(entries.iter(), "izmir ışık");
        assert_eq!(matches, [
            (1, format!("…{}İZMİR IŞIK", "😀".repeat(10))),
            (2, "İzmir ışık".to_owned()),
        ]);
        assert!(search(entries.iter(), "").is_empty());
        assert!(search(entries.iter(), &"😀".repeat(65)).is_empty());
        assert!(search(entries.iter(), "olmayan").is_empty());
    }

    #[test]
    fn limits_clipboard_images_to_advertised_safe_ids_and_sizes() {
        let id = "ab23".repeat(10);
        assert!(image_ids(&format!("{id}/{id}")).is_some());
        for bad in ["..", "/tmp/foo", "123", "aa/bb", &"z".repeat(40)] {
            assert!(image_ids(&format!("{id}/{bad}")).is_none());
            assert!(image_ids(&format!("{bad}/{id}")).is_none());
        }
        assert_eq!(image_size("▨ 3840x2160"), Some((3840, 2160)));
        assert_eq!(image_size("▨ 123 × 456"), Some((123, 456)));
        assert!(image_size("123x456").is_none());
        assert!(fits_preview(3840, 2160));
        assert!(!fits_preview(0, 480));
        assert!(!fits_preview(8192, 8192));
        assert!(!fits_preview(u32::MAX, u32::MAX));
    }

    #[test]
    fn caps_saved_pins_without_changing_their_order() {
        let pins = (0..30).map(|number| format!("pin {number}")).collect();
        let pinned = saved_pins(pins);
        assert_eq!(pinned.len(), MAX_PINS);
        assert_eq!(pinned.first().map(String::as_str), Some("pin 0"));
        assert_eq!(pinned.last().map(String::as_str), Some("pin 19"));
    }
}
