// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};

use super::sample::CHANNEL_NAMES;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct Setting(pub(super) String, pub(super) String, pub(super) String);

pub(super) fn setting_path(path: &str) -> bool {
    if matches!(path, "buffer/enable" | "buffer/length" | "buffer/watermark" | "current_timestamp_clock") {
        return true;
    }
    path.strip_prefix("scan_elements/").and_then(|name| name.strip_suffix("_en"))
        .is_some_and(|name| CHANNEL_NAMES.contains(&name))
}

fn setting_value(path: &str, before: &str, after: &str) -> bool {
    let plain = |text: &str| !text.is_empty() && text.len() <= 64 && !text.contains(['\r', '\n', '\0']);
    if !plain(before) || !plain(after) { return false; }
    match path {
        "current_timestamp_clock" => after == "boottime" && matches!(before,
            "monotonic" | "monotonic_raw" | "realtime" | "boottime" | "realtime_coarse" | "monotonic_coarse" | "tai"),
        "buffer/length" | "buffer/watermark" => {
            let expected = if path == "buffer/length" { "4" } else { "1" };
            after == expected && before.bytes().all(|byte| byte.is_ascii_digit())
                && before.parse::<u64>().is_ok_and(|number| number != 0)
        }
        _ => matches!(before, "0" | "1") && after == "1",
    }
}

pub(super) fn valid(settings: &[Setting]) -> bool {
    if !(1..=11).contains(&settings.len()) { return false; }
    let Some(Setting(path, before, after)) = settings.last() else { return false; };
    if path != "buffer/enable" || before != "0" || after != "1" { return false; }
    settings.iter().enumerate().all(|(index, Setting(path, before, after))| {
        setting_path(path) && setting_value(path, before, after)
            && !settings[..index].iter().any(|previous| previous.0 == *path)
    })
}

/// The caller holds the matched IIO device for the full transaction.
pub(super) trait Store {
    fn read(&mut self, path: &str) -> Option<String>;
    fn write(&mut self, path: &str, text: &str) -> bool;
    fn save(&mut self, settings: &[Setting]) -> bool;
    fn clear(&mut self) -> bool;
}

pub(super) fn restore(store: &mut impl Store, settings: &[Setting]) -> bool {
    if !valid(settings) || !settings.iter().all(|Setting(path, before, after)| {
        store.read(path).is_some_and(|value| value == *before || value == *after)
    }) {
        return false;
    }
    // The buffer is disabled first. A foreign change vetoes writes to that device.
    for Setting(path, before, after) in settings.iter().rev() {
        match store.read(path).as_deref() {
            Some(value) if value == before => (),
            Some(value) if value == after
                && store.write(path, before) && store.read(path).as_deref() == Some(before) => (),
            _ => return false,
        }
    }
    store.clear()
}

pub(super) fn configure(store: &mut impl Store, settings: &[Setting]) -> bool {
    if !valid(settings) || !settings.iter().all(|Setting(path, before, _)| {
        store.read(path).as_deref() == Some(before)
    }) || !store.save(settings) {
        return false;
    }
    for Setting(path, before, after) in settings {
        if store.read(path).as_deref() != Some(before) || !store.write(path, after)
            || store.read(path).as_deref() != Some(after)
        {
            restore(store, settings);
            return false;
        }
    }
    true
}
