// SPDX-License-Identifier: GPL-2.0-or-later
// O82 configuration admission and separated mapping from touch-thp-geometry.hpp.

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

const CONFIG_SIZE: usize = 36_228;
const CONFIG_DIGEST: [u8; 32] = [
    0xc0, 0x2d, 0x19, 0x56, 0xda, 0x37, 0x14, 0xbb, 0xd9, 0xa1, 0x9f, 0x14, 0xca, 0x81, 0x47, 0x31,
    0xcf, 0xfd, 0x4e, 0x24, 0x42, 0x67, 0x7a, 0x83, 0xd5, 0xe0, 0x71, 0xea, 0x54, 0x7a, 0x06, 0x16,
];

#[link(name = "crypto")]
extern "C" {
    fn SHA256(data: *const u8, size: usize, digest: *mut u8) -> *mut u8;
}

#[derive(Clone, Debug)]
pub struct Geometry {
    pub rows: [i32; 40],
    pub columns: [i32; 60],
    pub width: i32,
    pub height: i32,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn mapping<'a>(data: &'a [u8], key: &[u8]) -> io::Result<impl Iterator<Item = &'a [u8]>> {
    let start = data
        .windows(key.len())
        .position(|value| value == key)
        .ok_or_else(|| invalid("OEM mapping missing"))?
        + key.len();
    let tail = &data[start..];
    let end = tail
        .iter()
        .take(20_001)
        .position(|&byte| byte == b'}')
        .ok_or_else(|| invalid("OEM mapping length invalid"))?;
    Ok(tail[..end]
        .split(|&byte| byte.is_ascii_whitespace() || matches!(byte, b',' | b'\\'))
        .filter(|value| !value.is_empty()))
}

fn parse_mapping<const N: usize>(data: &[u8], key: &[u8], limit: i32, along_rows: bool) -> io::Result<[i32; N]> {
    let mut values = mapping(data, key)?;
    let mut result = [0; N];
    for node in 0..2400 {
        let value = values
            .next()
            .and_then(|value| std::str::from_utf8(value).ok())
            .and_then(|value| value.parse().ok())
            .filter(|value| (1..limit).contains(value))
            .ok_or_else(|| invalid("OEM mapping value invalid"))?;
        let row = node / 60;
        let column = node % 60;
        let (offset, first) = if along_rows { (row, column == 0) } else { (column, row == 0) };
        if first {
            result[offset] = value;
        } else if result[offset] != value {
            return Err(invalid(if along_rows {
                "Nonseparable row mapping"
            } else {
                "Nonseparable column mapping"
            }));
        }
    }
    if values.next().is_some() {
        return Err(invalid("Unexpected mapping tail"));
    }
    if !result.is_sorted() {
        return Err(invalid("Unordered OEM mapping"));
    }
    Ok(result)
}

pub fn read(path: &Path) -> io::Result<Geometry> {
    let mut data = Vec::with_capacity(CONFIG_SIZE + 1);
    if File::open(path)
        .and_then(|file| file.take((CONFIG_SIZE + 1) as u64).read_to_end(&mut data))
        .ok() != Some(CONFIG_SIZE)
    {
        return Err(invalid("Unqualified O82 configuration size"));
    }
    let mut digest = [0; 32];
    if unsafe { SHA256(data.as_ptr(), data.len(), digest.as_mut_ptr()) }.is_null() {
        return Err(invalid("Configuration digest unavailable"));
    }
    if digest != CONFIG_DIGEST {
        return Err(invalid("O82 configuration digest mismatch"));
    }
    Ok(Geometry {
        rows: parse_mapping(&data, b"default_mapping_x={", 2136, true)?,
        columns: parse_mapping(&data, b"default_mapping_y={", 3200, false)?,
        width: 32_000,
        height: 21_360,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(key: &str, sample: impl Fn(usize, usize) -> usize, tail: &str) -> String {
        use std::fmt::Write;

        let mut mapping = key.to_owned();
        for row in 0..40 {
            for col in 0..60 {
                write!(mapping, "{}, ", sample(row, col)).unwrap();
            }
            mapping.push('\\');
            mapping.push('\n');
        }
        mapping.push_str(tail);
        mapping.push('}');
        mapping
    }

    #[test]
    fn requires_complete_separable_sorted_mappings_on_both_axes() {
        let rows = synthetic("default_mapping_x={", |row, _| row + 1, "");
        let columns = synthetic("default_mapping_y={", |_, col| (col + 1) * 10, "");
        assert_eq!(
            parse_mapping::<40>(rows.as_bytes(), b"default_mapping_x={", 2136, true).unwrap(),
            std::array::from_fn::<_, 40, _>(|i| i as i32 + 1)
        );
        assert_eq!(
            parse_mapping::<60>(columns.as_bytes(), b"default_mapping_y={", 3200, false).unwrap(),
            std::array::from_fn::<_, 60, _>(|i| (i as i32 + 1) * 10)
        );
        for data in [
            synthetic("x={", |row, col| row + col + 1, ""),
            synthetic("x={", |row, _| 41 - row, ""),
            synthetic("x={", |row, _| row + 1, "12"),
            synthetic("x={", |_, _| 2136, ""),
        ] {
            assert!(parse_mapping::<40>(data.as_bytes(), b"x={", 2136, true).is_err());
        }
    }
}
