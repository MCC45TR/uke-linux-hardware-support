// SPDX-License-Identifier: GPL-2.0-only
// Userspace framing for Uke's uke-fs19xx-protocol.h.

use crate::acdb::Parameters;
use crate::calibration::{Calibration, PrivateBytes, Result};

pub(crate) const REJECTED: &str = "speaker runtime operation rejected";
pub(crate) const FRAME_SIZE: usize = 512;
const DATA_SIZE: usize = FRAME_SIZE - 32;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum State { Empty, Staging, Ready, Prepared, Running, Fault }

impl State {
    pub(crate) fn from_raw(raw: u32) -> Result<Self> {
        [Self::Empty, Self::Staging, Self::Ready, Self::Prepared, Self::Running, Self::Fault]
            .get(raw as usize).copied().ok_or(REJECTED)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty", Self::Staging => "staging", Self::Ready => "ready",
            Self::Prepared => "prepared", Self::Running => "running", Self::Fault => "fault",
        }
    }

    pub(crate) fn provisioned(self) -> bool { matches!(self, Self::Ready | Self::Prepared | Self::Running) }
}

#[derive(Clone, Copy)]
#[repr(u32)]
enum Operation { Begin = 1, Parameter, Calibration, Commit, Clear }

fn send(
    write: &mut impl FnMut(&[u8; FRAME_SIZE]) -> Result<()>,
    frame: &mut PrivateBytes<FRAME_SIZE>,
    operation: Operation,
    transaction: u32,
    address: [u32; 3],
    payload: &[u8],
) -> Result<()> {
    if payload.len() > DATA_SIZE { return Err(REJECTED); }
    frame.0.fill(0);
    let [slot, total, offset] = address;
    let header = [1, operation as u32, transaction, slot, total, offset, payload.len() as u32, 0];
    for (word, bytes) in header.into_iter().zip(frame.0[..32].chunks_exact_mut(4)) {
        bytes.copy_from_slice(&word.to_le_bytes());
    }
    frame.0[32..32 + payload.len()].copy_from_slice(payload);
    write(&frame.0)
}

pub(crate) fn load(
    mut write: impl FnMut(&[u8; FRAME_SIZE]) -> Result<()>,
    calibration: &Calibration,
    parameters: &Parameters,
    transaction: u32,
) -> Result<()> {
    if transaction == 0 { return Err(REJECTED); }
    let mut frame = PrivateBytes::default();
    let result = (|| -> Result<()> {
        send(&mut write, &mut frame, Operation::Begin, transaction, [0; 3], &[])?;
        for (slot, data) in parameters.iter().enumerate() {
            for (chunk, payload) in data.chunks(DATA_SIZE).enumerate() {
                let address = [slot as u32, data.len() as u32, (chunk * DATA_SIZE) as u32];
                send(&mut write, &mut frame, Operation::Parameter, transaction, address, payload)?;
            }
        }
        {
            let mut payload = PrivateBytes::<112>::default();
            calibration.encode(&mut payload);
            send(&mut write, &mut frame, Operation::Calibration, transaction, [0, 112, 0], &payload[..])?;
        }
        send(&mut write, &mut frame, Operation::Commit, transaction, [0; 3], &[])
    })();
    if result.is_err() {
        let _ = send(&mut write, &mut frame, Operation::Clear, transaction, [0; 3], &[]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_zero_padded_frames_in_stock_order_and_clears_after_a_fault() {
        let binary: Vec<_> = [4096u32, 8192, 12288, 16384].into_iter().flat_map(u32::to_le_bytes).collect();
        let text = b"CH[0] TL 4096 (1.0)\nCH[1] TR 8192 (2.0)\nCH[2] BL 12288 (3.0)\nCH[3] BR 16384 (4.0)\n";
        let calibration = Calibration::parse(&binary, text).unwrap();
        let params = [vec![1; 5360], vec![0; 8], vec![0; 8], vec![1, 0, 0, 0], vec![1, 0, 0, 0]];
        let mut frames = Vec::new();
        load(|frame| { frames.push(*frame); Ok(()) }, &calibration, &params, 17).unwrap();
        let word = |frame: &[u8], index: usize| u32::from_le_bytes(frame[4 * index..4 * (index + 1)].try_into().unwrap());
        assert_eq!(frames.len(), 19);
        assert_eq!(word(&frames[0], 1), Operation::Begin as u32);
        assert_eq!((word(&frames[12], 3), word(&frames[12], 4), word(&frames[12], 5), word(&frames[12], 6)), (0, 5360, 5280, 80));
        assert_eq!((word(&frames[17], 1), word(&frames[17], 6)), (Operation::Calibration as u32, 112));
        assert_eq!(word(&frames[18], 1), Operation::Commit as u32);
        for frame in &frames {
            assert_eq!((word(frame, 0), word(frame, 2), word(frame, 7)), (1, 17, 0));
            assert!(frame[32 + word(frame, 6) as usize..].iter().all(|byte| *byte == 0));
        }
        let mut ops = Vec::new();
        let result = load(|frame| {
            ops.push(word(frame, 1));
            if ops.len() == 2 { Err("fixture failure") } else { Ok(()) }
        }, &calibration, &params, 17);
        assert_eq!(result, Err("fixture failure"));
        assert_eq!(ops, [1, 2, 5]);
    }
}
