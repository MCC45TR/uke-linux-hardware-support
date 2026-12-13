// SPDX-License-Identifier: MIT
//! One decoder per negotiated GStreamer stream. No URI or device access.
use openjoc_api::{OpenJocConfig, OpenJocPacket, OpenJocSession, RenderMode};
use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    ptr,
};

fn session() -> Option<OpenJocSession> {
    OpenJocSession::new(OpenJocConfig {
        render_mode: RenderMode::Stereo,
        ..Default::default()
    })
    .ok()
}

fn submit(s: &mut OpenJocSession, data: &[u8]) -> bool {
    if data.len() < 6
        || data.len() > 4096
        || data[..2] != [0x0b, 0x77]
        || data[2] & 0xf8 != 0
        || data[4] >> 4 != 3
        || data[5] >> 3 != 16
        || 2 * (1 + usize::from(u16::from_be_bytes([data[2], data[3]]) & 0x7ff)) != data.len()
    {
        return false;
    }
    s.push_packet(OpenJocPacket {
        data,
        pts_samples: None,
        discontinuity: false,
        preroll: false,
    })
    .is_ok()
}

fn receive(s: &mut OpenJocSession) -> Result<Option<Vec<f32>>, ()> {
    let Some(frame) = s.receive_frame() else {
        return Ok(None);
    };
    let mut samples = frame.interleaved_f32;
    if s.diagnostics()
        .oamd_total_object_count()
        .unwrap_or_default()
        == 0
        || frame.sample_rate != 48000
        || frame.channel_count != 2
        || !(1..=1536).contains(&frame.sample_count)
        || samples.len() != 2 * frame.sample_count
    {
        return Err(());
    }
    for value in &mut samples {
        if !value.is_finite() {
            return Err(());
        }
        *value = value.clamp(-1., 1.);
    }
    Ok(Some(samples))
}

// The C adapter serializes calls under GstAudioDecoder's stream lock. Its
// only callback outside that lock owns a separate, immutable PCM allocation.
#[no_mangle]
extern "C" fn uke_joc_new() -> *mut OpenJocSession {
    catch_unwind(|| session().map(|s| Box::into_raw(Box::new(s))))
        .ok()
        .flatten()
        .unwrap_or(ptr::null_mut())
}

#[no_mangle]
unsafe extern "C" fn uke_joc_free(s: *mut OpenJocSession) {
    // SAFETY: g_clear_pointer transfers the unique session exactly once.
    drop(unsafe { Box::from_raw(s) });
}

#[no_mangle]
unsafe extern "C" fn uke_joc_push(s: *mut OpenJocSession, p: *const u8, len: usize) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: called with a live session and a mapped frame or null for EOS.
        let s = unsafe { &mut *s };
        if p.is_null() {
            return len == 0 && s.drain().is_ok();
        }
        if !(6..=4096).contains(&len) {
            return false;
        }
        submit(s, unsafe { std::slice::from_raw_parts(p, len) })
    }))
    .unwrap_or(false)
}

#[repr(C)]
struct Pcm {
    data: *mut f32,
    bytes: usize,
    owner: *mut Vec<f32>,
}

#[no_mangle]
unsafe extern "C" fn uke_joc_pull(s: *mut OpenJocSession, dst: *mut Pcm) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: exclusive session and disjoint writable C output record.
        match receive(unsafe { &mut *s }) {
            Ok(Some(mut samples)) => {
                let frame = Pcm {
                    data: samples.as_mut_ptr(),
                    bytes: std::mem::size_of_val(samples.as_slice()),
                    owner: Box::into_raw(Box::new(samples)),
                };
                unsafe { dst.write(frame) };
                1
            }
            Ok(None) => 0,
            Err(()) => -1,
        }
    }))
    .unwrap_or(-1)
}

#[no_mangle]
unsafe extern "C" fn uke_joc_release(owner: *mut Vec<f32>) {
    // SAFETY: sole destroy callback for the wrapped GstMemory.
    drop(unsafe { Box::from_raw(owner) });
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &[u8] = include_bytes!("../../vendor/openjoc-api/tests/fixtures/timestamps.ec3");

    #[test]
    fn stream_boundaries() {
        for _ in 0..2 {
            let mut s = session().unwrap();
            for n in 0..4096 {
                assert!(!submit(&mut s, &FIXTURE[..n]));
            }
            let mut invalid = FIXTURE[..4096].to_vec();
            for (offset, mask) in [(0, 1), (2, 8), (4, 16), (5, 8)] {
                invalid[offset] ^= mask;
                assert!(!submit(&mut s, &invalid));
                invalid[offset] ^= mask;
            }
            let mut count = 0;
            const PREFIX: usize = 2 * openjoc_api::FINAL_LINKED_GAIN_LATENCY_SAMPLES;
            assert_eq!(PREFIX, 64);
            let mut blocks = 0;
            for au in FIXTURE.chunks_exact(4096) {
                assert!(submit(&mut s, au));
                while let Some(v) = receive(&mut s).unwrap() {
                    assert_eq!(v.len(), 3072);
                    count += v.len() - if blocks == 0 { PREFIX } else { 0 };
                    blocks += 1;
                }
            }
            s.drain().unwrap();
            while let Some(v) = receive(&mut s).unwrap() {
                assert_eq!(v.len(), if blocks == 6 { PREFIX } else { 3072 });
                count += v.len();
                blocks += 1;
            }
            assert_eq!(blocks, 7);
            assert_eq!(count, 6 * 1536 * 2);
            assert!(s.is_drained());
        }
    }
}
