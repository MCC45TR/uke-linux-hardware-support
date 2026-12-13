// SPDX-License-Identifier: MIT
use super::Result;
use openjoc_api::{BinauralConfig, OpenJocConfig, OpenJocPacket, OpenJocSession, RenderMode};
use std::io::{Read, Write};

fn session(headphones: bool) -> Result<OpenJocSession> {
    let config = if headphones {
        OpenJocConfig {
            render_mode: RenderMode::Binaural,
            binaural: Some(BinauralConfig::builtin_generic("7.1.4")),
            ..Default::default()
        }
    } else {
        OpenJocConfig {
            render_mode: RenderMode::Stereo,
            ..Default::default()
        }
    };
    OpenJocSession::new(config).map_err(|e| e.to_string())
}

// One independent, six-block 48 kHz E-AC-3 substream. Do not silently drop
// dependent channels or infer JOC support from a track tag or codec name.
fn packet<'a>(input: &mut impl Read, buf: &'a mut [u8; 4096]) -> Result<Option<OpenJocPacket<'a>>> {
    if input.read(&mut buf[..1]).map_err(|e| e.to_string())? == 0 {
        return Ok(None);
    }
    input
        .read_exact(&mut buf[1..6])
        .map_err(|_| "Truncated E-AC-3 header")?;
    let size = 2 * (1 + usize::from(u16::from_be_bytes([buf[2], buf[3]]) & 0x7ff));
    if buf[..2] != [0x0b, 0x77]
        || buf[2] & 0xf8 != 0
        || buf[4] >> 4 != 3
        || buf[5] >> 3 != 16
        || size < 6
    {
        return Err("Expected independent 48 kHz six-block E-AC-3".into());
    }
    input
        .read_exact(&mut buf[6..size])
        .map_err(|_| "Truncated E-AC-3 frame")?;
    Ok(Some(OpenJocPacket {
        data: &buf[..size],
        pts_samples: None,
        discontinuity: false,
        preroll: false,
    }))
}

pub(super) fn inspect(mut input: impl Read) -> Result<u16> {
    let mut decoder = session(false)?;
    let mut buf = [0; 4096];
    let mut audio = false;
    for _ in 0..8 {
        let Some(p) = packet(&mut input, &mut buf)? else {
            break;
        };
        decoder.push_packet(p).map_err(|e| e.to_string())?;
        while let Some(frame) = decoder.receive_frame() {
            audio |=
                frame.channel_count == 2 && frame.sample_rate == 48000 && frame.sample_count > 0;
        }
    }
    decoder
        .diagnostics()
        .oamd_total_object_count()
        .filter(|n| *n > 0 && audio)
        .ok_or_else(|| "No decodable JOC object metadata".into())
}

pub(super) fn render(mut input: impl Read, mut out: impl Write, headphones: bool) -> Result<()> {
    let mut decoder = session(headphones)?;
    let mut buf = [0; 4096];

    let mut started = false;
    loop {
        let p = packet(&mut input, &mut buf)?;
        let end = p.is_none();
        if let Some(p) = p {
            decoder.push_packet(p).map_err(|e| e.to_string())?;
        } else {
            decoder.drain().map_err(|e| e.to_string())?;
        }
        while let Some(mut frame) = decoder.receive_frame() {
            if decoder
                .diagnostics()
                .oamd_total_object_count()
                .unwrap_or_default()
                == 0
                || frame.channel_count != 2
                || frame.sample_rate != 48000
                || frame.interleaved_f32.len() != frame.sample_count * 2
            {
                return Err("Unexpected JOC output".into());
            }
            started = true;
            for sample in &mut frame.interleaved_f32 {
                if !sample.is_finite() {
                    return Err("Invalid JOC PCM".into());
                }
                *sample = sample.clamp(-1.0, 1.0);
            }
            let samples = frame.interleaved_f32.as_slice();
            #[cfg(target_endian = "little")]
            {
                // SAFETY: f32 has no padding. The immutable byte view only spans this
                // initialized slice and cannot outlive the frame during write_all.
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        samples.as_ptr().cast::<u8>(),
                        std::mem::size_of_val(samples),
                    )
                };
                out.write_all(bytes).map_err(|e| e.to_string())?;
            }
            #[cfg(target_endian = "big")]
            for sample in samples {
                out.write_all(&sample.to_le_bytes())
                    .map_err(|e| e.to_string())?;
            }
        }
        if end {
            break;
        }
    }
    if !started || !decoder.is_drained() {
        return Err("Incomplete JOC stream".into());
    }
    out.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_or_incomplete_frames() {
        for data in [
            &[11, 119, 7, 255, 63, 135][..],
            &[11, 119, 8, 3, 63, 135, 0, 0],
            &[11, 119, 0, 0, 63, 135],
            &[11, 119, 0, 2, 127, 135],
            &[11, 119, 0, 2, 63, 80],
            &[11],
        ] {
            assert!(packet(&mut &data[..], &mut [0; 4096]).is_err());
        }
        assert!(inspect(&[][..]).is_err());
    }
}
