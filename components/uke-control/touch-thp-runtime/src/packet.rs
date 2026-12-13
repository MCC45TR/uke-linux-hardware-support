// SPDX-License-Identifier: GPL-2.0-or-later
// Packet layout and watchdog behavior from Uke's retained touch-thp-packet.hpp.

use std::io;

pub const FRAME_SIZE: usize = 5432;
pub const NODE_COUNT: usize = 60 * 40;
const HEADER: usize = 256;
const PAYLOAD_WORDS: u32 = 0x4bf;

pub struct Frame {
    pub matrix: [i32; NODE_COUNT],
    // The same counter can accompany different scans.
    pub counter: u16,
    pub scan_mode: u8,
}

#[derive(Default)]
pub struct Watchdog {
    consecutive: u8,
}

impl Watchdog {
    pub fn observe(&mut self, data: &[u8]) -> io::Result<Option<u8>> {
        let data = exact_packet(data)?;
        if data[..6].iter().all(|&byte| matches!(byte, 0xfd | 0xfe)) {
            self.consecutive += 1;
            if self.consecutive > 10 {
                self.consecutive = 0;
                return Ok(Some(data[0]));
            }
        } else {
            self.consecutive = 0;
        }
        Ok(None)
    }
}

pub fn display_y(coordinate: i32, height: i32) -> io::Result<i32> {
    if (0..height).contains(&coordinate) {
        return Ok(height - 1 - coordinate);
    }
    Err(io::Error::new(io::ErrorKind::InvalidData, "Touch Y outside OEM bounds"))
}

fn exact_packet(data: &[u8]) -> io::Result<&[u8; FRAME_SIZE]> {
    data.try_into().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Truncated THP packet"))
}

fn le16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn le32(data: &[u8], offset: usize) -> u32 {
    u32::from(le16(data, offset)) | (u32::from(le16(data, offset + 2)) << 16)
}

pub fn decode(data: &[u8]) -> io::Result<Option<Frame>> {
    let header = &exact_packet(data)?[HEADER..];
    let checksum = le16(header, 4);
    if header[..2] != [0xa5, 0x61]
        || le32(header, 8) != PAYLOAD_WORDS
        || le32(header, 16) != !PAYLOAD_WORDS
        || le16(header, 12) != !checksum
        || header[48..50] != [60, 40]
        || header[56] != 3
        || !matches!(header[24], 2 | 4)
    {
        return Ok(None);
    }
    let sum = (20..20 + PAYLOAD_WORDS as usize * 4)
        .step_by(2)
        .fold(checksum, |sum, offset| sum.wrapping_add(le16(header, offset)));
    if sum != 0 {
        return Ok(None);
    }
    let matrix = std::array::from_fn(|node| i32::from(le16(header, 64 + node * 2) as i16));
    Ok(Some(Frame {
        matrix,
        counter: le16(header, 2),
        scan_mode: header[24],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_word(header: &mut [u8], offset: usize, value: u16) {
        header[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn packet(first: i16, last: i16, scan_mode: u8) -> [u8; FRAME_SIZE] {
        let mut frame = [0; FRAME_SIZE];
        let header = &mut frame[HEADER..];
        header[..2].copy_from_slice(&[0xa5, 0x61]);
        set_word(header, 2, 42);
        header[8..12].copy_from_slice(&PAYLOAD_WORDS.to_le_bytes());
        header[16..20].copy_from_slice(&(!PAYLOAD_WORDS).to_le_bytes());
        header[24] = scan_mode;
        header[48..50].copy_from_slice(&[60, 40]);
        header[56] = 3;
        set_word(header, 64, first as u16);
        set_word(header, 64 + 2 * (NODE_COUNT - 1), last as u16);
        let checksum = (20..20 + PAYLOAD_WORDS as usize * 4)
            .step_by(2)
            .fold(0u16, |sum, offset| sum.wrapping_sub(le16(header, offset)));
        set_word(header, 4, checksum);
        set_word(header, 12, !checksum);
        frame
    }

    #[test]
    fn validates_checksums_and_preserves_signed_samples_with_repeated_counters() {
        let mut bytes = packet(i16::MIN, i16::MAX, 2);
        let first = decode(&bytes).unwrap().unwrap();
        assert_eq!((first.matrix[0], first.matrix[NODE_COUNT - 1]), (-32768, 32767));
        assert_eq!(first.scan_mode, 2);
        let second = decode(&packet(71, -29, 4)).unwrap().unwrap();
        assert_eq!(second.counter, first.counter);
        assert_ne!(second.matrix, first.matrix);
        assert_eq!(second.scan_mode, 4);
        assert!(decode(&packet(71, -29, 3)).unwrap().is_none());
        assert!(decode(&bytes[..FRAME_SIZE - 1]).is_err());
        bytes[HEADER + 64] ^= 1;
        assert!(decode(&bytes).unwrap().is_none());
        assert_eq!(display_y(0, 21360).unwrap(), 21359);
        assert_eq!(display_y(21359, 21360).unwrap(), 0);
        assert!(display_y(21360, 21360).is_err());
    }

    #[test]
    fn watchdog_counts_only_consecutive_complete_six_byte_signatures() {
        let mut watchdog = Watchdog::default();
        let mut bytes = [0xfd; FRAME_SIZE];
        for _ in 0..10 {
            assert_eq!(watchdog.observe(&bytes).unwrap(), None);
        }
        assert!(watchdog.observe(&bytes[..5]).is_err());
        bytes[5] = 0xfe;
        assert_eq!(watchdog.observe(&bytes).unwrap(), Some(0xfd));
        for _ in 0..10 {
            assert_eq!(watchdog.observe(&bytes).unwrap(), None);
        }
        bytes[5] = 0;
        assert_eq!(watchdog.observe(&bytes).unwrap(), None);
        bytes[5] = 0xfe;
        assert_eq!(watchdog.observe(&bytes).unwrap(), None);
    }
}
