// SPDX-License-Identifier: GPL-2.0-only
// Ported from Uke's uke-speaker-calibration.hpp. Keep the stock CH index.

use std::ops::Deref;

const INVALID: &str = "invalid or inconsistent speaker calibration";

pub(crate) type Result<T> = std::result::Result<T, &'static str>;

pub(crate) fn require(valid: bool) -> Result<()> {
    valid.then_some(()).ok_or(INVALID)
}

pub(crate) struct PrivateBytes<const N: usize>(pub(crate) [u8; N]);

impl<const N: usize> Default for PrivateBytes<N> {
    fn default() -> Self { Self([0; N]) }
}

impl<const N: usize> Deref for PrivateBytes<N> {
    type Target = [u8; N];
    fn deref(&self) -> &Self::Target { &self.0 }
}

impl<const N: usize> Drop for PrivateBytes<N> {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0); }
        }
    }
}

#[derive(Default)]
pub(crate) struct Calibration {
    positions: [u32; 4],
    resistance_q12: [u32; 4],
}

impl Drop for Calibration {
    fn drop(&mut self) {
        for word in self.positions.iter_mut().chain(&mut self.resistance_q12) {
            unsafe { std::ptr::write_volatile(word, 0); }
        }
    }
}

fn trim_space(text: &str) -> &str { text.trim_start_matches([' ', '\t']) }

fn integer(text: &str) -> Result<(i32, &str)> {
    let sign = usize::from(text.starts_with('-'));
    let count = text.as_bytes()[sign..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    require(count != 0)?;
    let (prefix, rest) = text.split_at(sign + count);
    Ok((prefix.parse().map_err(|_| INVALID)?, rest))
}

fn position(label: &str) -> Result<u32> {
    match label {
        "BR" => Ok(1), "TR" => Ok(2), "BL" => Ok(4), "TL" => Ok(8),
        _ => Err("unrecognized speaker calibration position"),
    }
}

fn confirm_decimal(text: &str, raw: i32) -> Result<()> {
    require((1..32).contains(&text.len()))?;
    let fraction = text.split_once('.').map_or(0, |(_, right)| right.len());
    require(fraction <= 9 && text.bytes().all(|byte| byte == b'.' || byte.is_ascii_digit()))?;
    let ohms = text.parse::<f64>().map_err(|_| INVALID)?;
    let tolerance = 0.5 * 10f64.powi(-(fraction as i32));
    require(ohms.is_finite() && ohms > 0.0 && (ohms - f64::from(raw) / 4096.0).abs() <= tolerance + 1e-12)
}

impl Calibration {
    pub(crate) fn parse(binary: &[u8], text: &[u8]) -> Result<Self> {
        require(binary.len() == 16 && (1..=2048).contains(&text.len()))?;
        let text = std::str::from_utf8(text).map_err(|_| INVALID)?;
        let mut calibration = Self::default();
        let (mut channels, mut positions) = (0u32, 0u32);
        for line in text.split_terminator('\n') {
            let line = trim_space(line.strip_suffix('\r').unwrap_or(line));
            let (index, line) = integer(line.strip_prefix("CH[").ok_or(INVALID)?)?;
            require((0..4).contains(&index) && channels & (1 << index) == 0)?;
            let line = line.strip_prefix(']').ok_or(INVALID)?;
            require(line.starts_with([' ', '\t']))?;
            let line = trim_space(line);
            let label = line.get(..2).ok_or(INVALID)?;
            let line = &line[2..];
            require(line.starts_with([' ', '\t']))?;
            let position = position(label)?;
            let (raw, line) = integer(trim_space(line))?;
            require(raw > 0)?;
            let (decimal, tail) = trim_space(line).strip_prefix('(').and_then(|line| line.split_once(')')).ok_or(INVALID)?;
            confirm_decimal(decimal, raw)?;
            require(trim_space(tail).is_empty())?;
            let index = index as usize;
            let offset = index * 4;
            let word = u32::from_le_bytes(binary[offset..offset + 4].try_into().unwrap());
            require(word == raw as u32 && positions & position == 0)?;
            positions |= position;
            channels |= 1 << index;
            calibration.positions[index] = position;
            calibration.resistance_q12[index] = word;
        }
        require(channels == 15 && positions == 15)?;
        Ok(calibration)
    }

    pub(crate) fn encode(&self, payload: &mut PrivateBytes<112>) {
        payload.0.fill(0);
        for (index, (&position, &resistance)) in self.positions.iter().zip(&self.resistance_q12).enumerate() {
            let label_offset = 4 * index;
            let resistance_offset = 16 + 24 * index;
            payload.0[label_offset..label_offset + 4].copy_from_slice(&position.to_le_bytes());
            payload.0[resistance_offset..resistance_offset + 4].copy_from_slice(&resistance.to_le_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "CH[2] TL 12288 (3.000)\nCH[0] BR 4096 (1.000)\nCH[3] BL 16384 (4.000)\nCH[1] TR 8192 (2.000)\n";

    #[test]
    fn keeps_synthetic_calibration_by_channel_and_encodes_the_kernel_payload() {
        let binary: Vec<_> = [4096u32, 8192, 12288, 16384].into_iter().flat_map(u32::to_le_bytes).collect();
        let verified = Calibration::parse(&binary, TEXT.as_bytes()).unwrap();
        let mut payload = PrivateBytes([0xff; 112]);
        verified.encode(&mut payload);
        assert_eq!(&payload[..16], &[1, 0, 0, 0, 2, 0, 0, 0, 8, 0, 0, 0, 4, 0, 0, 0]);
        for (index, bytes) in payload[16..].chunks_exact(24).enumerate() {
            assert_eq!(&bytes[..4], &binary[index * 4..index * 4 + 4]);
            assert!(bytes[4..].iter().all(|byte| *byte == 0));
        }
        assert!(Calibration::parse(&binary, TEXT.replace('\n', "\r\n").as_bytes()).is_ok());
    }

    #[test]
    fn rejects_duplicate_trailing_mismatched_or_non_fixed_calibration() {
        let binary: Vec<_> = [4096u32, 8192, 12288, 16384].into_iter().flat_map(u32::to_le_bytes).collect();
        assert!(Calibration::parse(&binary[..15], TEXT.as_bytes()).is_err());
        assert!(Calibration::parse(&binary, format!("{TEXT}\n").as_bytes()).is_err());
        for invalid in ["CH[0] BR 4097 (1.000)", "CH[0] BR 4096 (2.000)", "CH[0] BR +4096 (1.000)", "CH[4] BR 4096 (1.000)",
            "CH[0] XX 4096 (1.000)", "CH[0] BR 4096 (nan)", "CH[0] BR 4096 (1e0)", "CH[0] BR 4096 (+1.000)",
            "CH[0] BR 4096 (1.000) trailing", "CH[0] TR 4096 (1.000)", "CH[2] BR 4096 (1.000)"]
        {
            let changed = TEXT.replace("CH[0] BR 4096 (1.000)", invalid);
            assert!(Calibration::parse(&binary, changed.as_bytes()).is_err(), "{invalid}");
        }
    }
}
