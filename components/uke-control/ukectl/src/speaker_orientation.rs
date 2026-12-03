// SPDX-License-Identifier: MIT

mod alsa;
mod session;

pub fn run() -> u8 { session::run() }

pub(super) fn target_card(driver: &[u8], name: &[u8]) -> bool {
    if name != b"POCO-Pad-X1" {
        return false;
    }
    if driver == b"sm7675" {
        return true;
    }
    if driver.len() > 15 {
        return false;
    }
    let Some(mut version) = driver.strip_prefix(b"uke") else { return false; };
    for &separator in b"__-u" {
        let Some(index) = version.iter().position(|byte| !byte.is_ascii_digit()) else { return false; };
        if index == 0 || version[index] != separator {
            return false;
        }
        version = &version[index + 1..];
    }
    version.is_empty()
}

pub(super) fn reference(bytes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut fields = text.split_ascii_whitespace();
    let number = fields.next()?;
    if fields.next().is_some() {
        return None;
    }
    let (negative, digits) = if let Some(digits) = number.strip_prefix('-') {
        (true, digits)
    } else {
        (false, number.strip_prefix('+').unwrap_or(number))
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let degrees: u32 = digits.parse().ok()?;
    if degrees > 270 || degrees % 90 != 0 || (negative && degrees != 0) {
        return None;
    }
    Some(degrees / 90)
}

#[derive(Clone, Debug, Default)]
pub(super) struct View {
    pub(super) name: String,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) transform: Option<u32>,
}

pub(super) fn desired<'a>(views: impl IntoIterator<Item = &'a View>, zero: u32) -> Option<u32> {
    if zero >= 4 {
        return None;
    }
    let mut matches = views.into_iter().filter_map(|view| {
        if view.name != "DSI-1" || view.width != 3200 || view.height != 2136 {
            return None;
        }
        view.transform.filter(|transform| *transform < 4)
    });
    let transform = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some((transform + zero) % 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_the_exact_audio_card_and_driver_version_schema() {
        for driver in [b"sm7675".as_slice(), b"uke7_3_6-46u", b"uke7_12_2-1u"] {
            assert!(target_card(driver, b"POCO-Pad-X1"));
            assert!(!target_card(driver, b"USB speakers"));
        }
        for driver in [b"sm7675x".as_slice(), b"uke7-3_6_46u", b"uke7_3_6-46",
            b"uke7_3_6-46ux", b"uke7_3_6-u", b"uke7_333_666-46u"]
        {
            assert!(!target_card(driver, b"POCO-Pad-X1"));
        }
    }

    #[test]
    fn selects_one_unmirrored_native_panel_and_preserves_the_reference_rotation() {
        let panel = View { name: "DSI-1".into(), width: 3200, height: 2136, transform: Some(1) };
        let external = View { name: "DP-1".into(), ..panel.clone() };
        let reflected = View { transform: Some(4), ..panel.clone() };
        let mode_changed = View { width: 1920, ..panel.clone() };
        assert_eq!(desired([&panel, &external, &reflected, &mode_changed], 3), Some(0));
        assert_eq!(desired([&panel, &panel], 0), None);
        assert_eq!(desired([&external, &reflected, &mode_changed], 0), None);
        assert_eq!(desired([&panel], 4), None);
        for (text, turn) in [(b"0\n".as_slice(), 0), (b" 90 ", 1), (b"+0180", 2), (b"270", 3), (b"-0", 0)] {
            assert_eq!(reference(text), Some(turn));
        }
        for text in [b"360".as_slice(), b"90 180", b"-90", b"", b"90\0", b"90deg"] {
            assert_eq!(reference(text), None);
        }
    }
}
