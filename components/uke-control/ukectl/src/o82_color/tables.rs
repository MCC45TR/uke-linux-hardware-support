// SPDX-License-Identifier: MIT

use super::lcms::{Bt2020Transform, Primaries};
use super::profile::{Profile, gamut_knot, grid, lookup};

type Result<T> = std::result::Result<T, &'static str>;

pub(super) const PEAK_NITS: u32 = 420;
pub(super) const BLACK_10000: u32 = 3230;
const TRANSFER_SAMPLES: usize = 257;
const GAMUT_SAMPLES: usize = 4913;
const GAMMA_SAMPLES: usize = 1024;

fn pq_nits(code: f64) -> f64 {
    let m1 = 2610.0 / 16384.0;
    let m2 = 2523.0 / 32.0;
    let c1 = 3424.0 / 4096.0;
    let c2 = 2413.0 / 128.0;
    let c3 = 2392.0 / 128.0;
    let power = code.clamp(0.0, 1.0).powf(1.0 / m2);
    10_000.0 * ((power - c1).max(0.0) / (c2 - c3 * power)).powf(1.0 / m1)
}

fn sample(output: &mut Vec<u8>, value: f64, maximum: u16) -> Result<()> {
    if !value.is_finite() {
        return Err("Non-finite native table sample");
    }
    let quantized = (value.clamp(0.0, 1.0) * f64::from(maximum)).round() as u16;
    output.extend_from_slice(&quantized.to_le_bytes());
    Ok(())
}

/// Legacy HDR has PQ before gamma 2.2 and carries only the BT.2020 cube.
/// Version 5 presets carry gamma 2.2 before PQ and both wire-gamut cubes.
pub(super) fn encode(factory: &Profile, primaries: Primaries, legacy_hdr: bool) -> Result<Vec<u8>> {
    let cubes = if legacy_hdr { 1 } else { 2 };
    let mut output = Vec::with_capacity(
        (2 * TRANSFER_SAMPLES + cubes * GAMUT_SAMPLES + GAMMA_SAMPLES) * 6,
    );
    for pq in [legacy_hdr, !legacy_hdr] {
        for index in 0..TRANSFER_SAMPLES {
            let code = index as f64 / 256.0;
            let linear = if pq { pq_nits(code) / f64::from(PEAK_NITS) } else { code.powf(2.2) };
            for _ in 0..3 {
                sample(&mut output, linear, 4095)?;
            }
        }
    }
    let transform = Bt2020Transform::new(primaries)?;
    for wide in [false, true].into_iter().skip(usize::from(legacy_hdr)) {
        for point in grid() {
            let input = point.map(gamut_knot);
            let result = if wide { transform.convert(input) } else { input };
            let linear = std::array::from_fn(|channel| {
                let value = result[channel].clamp(0.0, 1.0);
                let encoded = if value <= 0.003_130_8 {
                    value * 12.92
                } else {
                    1.055 * value.powf(1.0 / 2.4) - 0.055
                };
                lookup(&factory.igc[channel], encoded)
            });
            for value in factory.gamut_map(linear) {
                sample(&mut output, value, 4095)?;
            }
        }
    }
    for index in 0..GAMMA_SAMPLES {
        for channel in &factory.gc {
            sample(&mut output, channel[index], 1023)?;
        }
    }
    Ok(output)
}
