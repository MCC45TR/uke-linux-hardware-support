// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(crate) fn is_uke_at(path: &Path, limit: u64) -> bool {
    File::open(path).is_ok_and(|file| matches_uke(file, limit))
}

// Validate the entire DT string list before accepting any match. A read
// capped at the limit alone could end exactly at a valid separator.
fn matches_uke(input: impl Read, limit: u64) -> bool {
    let mut bytes = Vec::new();
    if input.take(limit + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > limit {
        return false;
    }
    let Some(list) = bytes.strip_suffix(&[0]) else { return false };
    let mut found = false;
    for name in list.split(|&byte| byte == 0) {
        if name.is_empty() {
            return false;
        }
        found |= name == b"xiaomi,uke";
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_complete_uke_names_only() {
        for bytes in [b"xiaomi,uke\0".as_slice(), b"xiaomi,uke\0qcom,sm7675\0", b"vendor,other\0xiaomi,uke\0"] {
            assert!(matches_uke(bytes, bytes.len() as u64));
            assert!(!matches_uke(bytes, bytes.len() as u64 - 1));
        }
        for bytes in [
            b"".as_slice(), b"\0", b"xiaomi,uke", b"xiaomi,uke-wn8030\0", b"notxiaomi,uke\0",
            b"xiaomi,uke\0qcom,sm7675", b"\0xiaomi,uke\0", b"xiaomi,uke\0\0", b"xiaomi,uke\0\0foo\0",
        ] {
            assert!(!matches_uke(bytes, 4096), "{bytes:?}");
        }
    }

    #[test]
    fn rejects_excess_bytes_and_read_errors_after_a_match() {
        let prefix = b"xiaomi,uke\0".as_slice();
        let limit = prefix.len() as u64;
        assert!(!matches_uke(prefix.chain(b"qcom,sm7675\0".as_slice()), limit));
        struct Failure;
        impl Read for Failure {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("short property"))
            }
        }
        assert!(!matches_uke(prefix.chain(Failure), 4096));
    }
}
