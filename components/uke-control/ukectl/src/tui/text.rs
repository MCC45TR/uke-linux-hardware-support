// SPDX-License-Identifier: MIT

use std::fmt::Write as _;
use std::str;

extern "C" {
    fn wcwidth(character: libc::wchar_t) -> libc::c_int;
}

pub fn command_arguments(arguments: &[String]) -> String {
    arguments.iter().map(|argument| format!("'{}'", argument.replace('\'', "'\\''")))
        .collect::<Vec<_>>().join(" ")
}

pub fn sanitize(mut bytes: &[u8]) -> String {
    fn append(output: &mut String, value: &str) {
        for character in value.chars() {
            match character {
                '\n' => output.push(character),
                '\t' => output.push_str("    "),
                '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' |
                '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => {
                    let _ = write!(output, "\\u{:04x}", character as u32);
                }
                _ => output.push(character),
            }
        }
    }

    let mut output = String::with_capacity(bytes.len());
    loop {
        match str::from_utf8(bytes) {
            Ok(value) => {
                append(&mut output, value);
                return output;
            }
            Err(error) => {
                let end = error.valid_up_to();
                if let Ok(valid) = str::from_utf8(&bytes[..end]) {
                    append(&mut output, valid);
                }
                output.push('\u{fffd}');
                bytes = &bytes[end + 1..];
            }
        }
    }
}

fn width(character: char) -> usize {
    // wcwidth reads the active locale and accepts the Linux wchar_t value.
    unsafe { wcwidth(character as libc::wchar_t) }.max(0) as usize
}

pub fn cells(value: &str) -> usize {
    value.chars().map(width).sum()
}

pub fn clipped(value: &str, maximum: usize) -> String {
    let mut cells = 0;
    value.chars().take_while(|&character| {
        cells += width(character);
        character != '\n' && cells <= maximum
    }).collect()
}

pub fn wrap(value: &[u8], maximum: usize, bound: usize) -> Vec<String> {
    let maximum = maximum.max(1);
    let text: Vec<_> = sanitize(value).chars().collect();
    let mut lines = Vec::new();
    let mut start = 0;
    while start < text.len() && lines.len() < bound {
        let mut end = start;
        let mut space = None;
        let mut cells = 0;
        while end < text.len() && text[end] != '\n' {
            cells += width(text[end]);
            if cells > maximum {
                break;
            }
            if text[end] == ' ' {
                space = Some(end);
            }
            end += 1;
        }
        if end == start && text[end] != '\n' {
            lines.push("?".into());
            start += 1;
            continue;
        }
        if end < text.len() && text[end] != '\n' {
            if let Some(last) = space.filter(|&last| last > start) {
                end = last;
            }
        }
        lines.push(text[start..end].iter().collect());
        start = end;
        if text.get(start) == Some(&'\n') {
            start += 1;
        } else {
            while text.get(start) == Some(&' ') {
                start += 1;
            }
        }
    }
    if start < text.len() {
        lines.push("[Display limit / Görüntüleme sınırı]".into());
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
