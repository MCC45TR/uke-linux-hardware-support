// SPDX-License-Identifier: MIT

use std::io;

#[cfg(feature = "pogo-auth-runtime")]
mod bridge;
mod protocol;
mod runtime;

mod tee;

#[cfg(feature = "pogo-auth-runtime")]
mod entry;
#[cfg(feature = "pogo-auth-runtime")]
pub use entry::run_cli;

fn compatible(bytes: &[u8], expected: &[u8]) -> io::Result<bool> {
    let values = bytes.strip_suffix(&[0]).ok_or_else(|| io::Error::other("Unterminated board property"))?;
    Ok(values.split(|byte| *byte == 0).any(|value| value == expected))
}

#[cfg(test)]
mod tests {
    use super::compatible;

    #[test]
    fn validates_the_entire_compatible_property_before_accepting_a_match() {
        let board = b"xiaomi,uke\0qcom,sm7675\0";
        assert!(compatible(board, b"xiaomi,uke").unwrap());
        assert!(compatible(board, b"qcom,sm7675").unwrap());
        assert!(!compatible(board, b"xiaomi,uke-wn8030").unwrap());
        assert!(!compatible(b"xiaomi,uke-wn8030\0", b"xiaomi,uke").unwrap());
        for malformed in [
            &b"xiaomi,uke"[..],
            b"xiaomi,uke\0qcom,sm7675",
            b"xiaomi,uke\0qcom,sm7675\0truncated",
            b"xiaomi,uke-wn8030\0truncated",
        ] {
            for expected in [&b"xiaomi,uke"[..], b"qcom,sm7675", b"xiaomi,uke-wn8030"] {
                assert!(compatible(malformed, expected).is_err(), "{malformed:?}");
            }
        }
    }
}
