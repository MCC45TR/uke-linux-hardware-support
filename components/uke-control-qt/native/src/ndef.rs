// SPDX-License-Identifier: MIT

use crate::client::text;
use serde_json::json;
use std::ffi::c_char;

const MAX_ROWS: usize = 16;
const MAX_MESSAGE: usize = 16_384;
const MAX_PAYLOAD: usize = 4096;

fn payload_text(payload: &[u8]) -> Option<String> {
    let &flags = payload.first()?;
    let content = payload.get((usize::from(flags & 0x3f) + 1)..)?;
    if flags & 0x80 == 0 {
        return Some(String::from_utf8_lossy(content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content)).into_owned());
    }
    let content = content.strip_prefix(b"\xfe\xff").unwrap_or(content);
    let mut pairs = content.chunks_exact(2);
    let units = pairs.by_ref().map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect::<Vec<_>>();
    let mut decoded = String::from_utf16_lossy(&units);
    if !pairs.remainder().is_empty() {
        decoded.push('\u{fffd}');
    }
    Some(decoded)
}

#[no_mangle]
pub extern "C" fn uke_qt_ndef_read_limit(rows: usize, used: usize, size: usize) -> bool {
    rows >= MAX_ROWS || size > MAX_PAYLOAD || used.saturating_add(size) > MAX_MESSAGE
}

/// The NFC adapter owns the bounded payload and retains it for this call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_ndef_text(data: *const u8, size: usize) -> *mut c_char {
    if data.is_null() || size == 0 || size > MAX_PAYLOAD {
        return std::ptr::null_mut();
    }
    let payload = unsafe { std::slice::from_raw_parts(data, size) };
    payload_text(payload).map_or(std::ptr::null_mut(), |value| text(json!({"value": value}).to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ndef_utf8_and_big_endian_utf16_without_using_the_language_bytes() {
        assert_eq!(payload_text(b"\x02tr<etiket>\0").as_deref(), Some("<etiket>\0"));
        assert_eq!(payload_text(b"\x82tr\xfe\xff\x01\x31\xd8\x3d\xde\x03").as_deref(), Some("ı😃"));
        assert_eq!(payload_text(b"\x80\x00a\xff").as_deref(), Some("a�"));
        assert_eq!(payload_text(b"\x00").as_deref(), Some(""));
        assert_eq!(payload_text(b"\x03tr"), None);
    }

    #[test]
    fn applies_individual_row_and_message_limits_with_no_integer_wrap() {
        assert!(!uke_qt_ndef_read_limit(15, 12_288, 4096));
        assert!(uke_qt_ndef_read_limit(16, 0, 0));
        assert!(uke_qt_ndef_read_limit(0, 0, 4097));
        assert!(uke_qt_ndef_read_limit(0, 12_289, 4096));
        assert!(uke_qt_ndef_read_limit(0, usize::MAX, 1));
    }
}
