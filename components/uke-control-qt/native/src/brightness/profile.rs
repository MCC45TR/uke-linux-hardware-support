// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: The LineageOS Project
// OEM numerical data: Xiaomi sm8635-common Apache-2.0 overlay at
// 8bd8e52a0245178256b70d5f8f093a0620ca8ce7, config.xml blob
// 7d07f3da845e46211b1201aa1fa993aa2020e873.
// Monotone interpolation follows Android Spline.java (Android 16),
// Copyright 2013 The Android Open Source Project.

const OEM_LUX_NITS: [(f64, f64); 108] = [
    (0.0, 3.5),
    (1.0, 4.5),
    (2.0, 6.0),
    (4.0, 15.0),
    (6.0, 21.0),
    (8.0, 27.0),
    (10.0, 36.0),
    (15.0, 52.0),
    (20.0, 71.0),
    (25.0, 87.0),
    (30.0, 97.0),
    (35.0, 98.0),
    (40.0, 98.0),
    (45.0, 98.0),
    (50.0, 99.0),
    (55.0, 99.0),
    (60.0, 100.0),
    (65.0, 100.0),
    (70.0, 100.0),
    (75.0, 101.0),
    (80.0, 101.0),
    (85.0, 102.0),
    (90.0, 103.0),
    (95.0, 103.0),
    (100.0, 103.0),
    (120.0, 106.0),
    (140.0, 108.0),
    (160.0, 110.0),
    (180.0, 112.0),
    (200.0, 114.0),
    (220.0, 116.0),
    (240.0, 118.0),
    (260.0, 119.0),
    (280.0, 122.0),
    (300.0, 123.0),
    (320.0, 125.0),
    (340.0, 128.0),
    (360.0, 130.0),
    (380.0, 131.0),
    (400.0, 134.0),
    (420.0, 136.0),
    (440.0, 137.0),
    (460.0, 140.0),
    (480.0, 142.0),
    (500.0, 144.0),
    (700.0, 169.0),
    (900.0, 196.0),
    (1100.0, 222.0),
    (1300.0, 248.0),
    (1500.0, 270.0),
    (1700.0, 300.0),
    (1900.0, 320.0),
    (2000.0, 335.0),
    (2500.0, 400.0),
    (3000.0, 412.5),
    (3500.0, 425.0),
    (4000.0, 437.5),
    (4500.0, 450.0),
    (5000.0, 462.5),
    (5500.0, 475.0),
    (6000.0, 487.5),
    (6500.0, 500.0),
    (7000.0, 512.5),
    (7500.0, 525.0),
    (8000.0, 537.5),
    (8500.0, 550.0),
    (9000.0, 562.5),
    (9500.0, 575.0),
    (10000.0, 587.5),
    (10500.0, 600.0),
    (11000.0, 612.5),
    (11500.0, 625.0),
    (12000.0, 637.5),
    (12500.0, 650.0),
    (13000.0, 662.5),
    (13500.0, 675.0),
    (14000.0, 687.5),
    (14500.0, 700.0),
    (15000.0, 702.2),
    (16000.0, 706.6),
    (17000.0, 711.0),
    (18000.0, 715.4),
    (19000.0, 719.8),
    (20000.0, 724.2),
    (21000.0, 728.6),
    (22000.0, 733.0),
    (23000.0, 737.4),
    (24000.0, 741.8),
    (25000.0, 746.2),
    (26000.0, 750.5),
    (27000.0, 755.0),
    (28000.0, 759.3),
    (29000.0, 763.7),
    (30000.0, 768.1),
    (35000.0, 790.1),
    (40000.0, 800.0),
    (45000.0, 800.0),
    (50000.0, 800.0),
    (55000.0, 800.0),
    (60000.0, 800.0),
    (65000.0, 800.0),
    (70000.0, 800.0),
    (75000.0, 800.0),
    (80000.0, 800.0),
    (85000.0, 800.0),
    (90000.0, 800.0),
    (95000.0, 800.0),
    (100000.0, 800.0),
];

const NORMAL_MAX: f64 = 2047.0;
const NORMAL_MIN: f64 = 21.0;

fn interpolate(a: f64, b: f64, fraction: f64) -> f64 {
    if fraction == 1.0 { b } else { (a + fraction * (b - a)).min(a.max(b)) }
}

fn slopes() -> [f64; OEM_LUX_NITS.len()] {
    let mut secants = [0.0; OEM_LUX_NITS.len() - 1];
    for (secant, pair) in secants.iter_mut().zip(OEM_LUX_NITS.windows(2)) {
        let [(a, y), (b, z)] = [pair[0], pair[1]];
        *secant = (z - y) / (b - a);
    }
    let mut slopes = [0.0; OEM_LUX_NITS.len()];
    slopes[0] = secants[0];
    slopes[secants.len()] = secants[secants.len() - 1];
    for (index, pair) in secants.windows(2).enumerate() { slopes[index + 1] = (pair[0] + pair[1]) / 2.0; }
    for (index, secant) in secants.into_iter().enumerate() {
        if secant == 0.0 {
            slopes[index..=index + 1].fill(0.0);
        } else {
            let length = (slopes[index] / secant).hypot(slopes[index + 1] / secant);
            if length > 3.0 {
                slopes[index] *= 3.0 / length;
                slopes[index + 1] *= 3.0 / length;
            }
        }
    }
    slopes
}

fn sample(slopes: &[f64], index: usize, lux: f64, luminance_gain: f64) -> f64 {
    let (x, y) = OEM_LUX_NITS[index];
    let (next_x, next_y) = OEM_LUX_NITS[index + 1];
    let step = next_x - x;
    let t = (lux - x) / step;
    let nits = ((y * (1.0 + 2.0 * t) + step * slopes[index] * t) * (1.0 - t) * (1.0 - t)
        + (next_y * (3.0 - 2.0 * t) + step * slopes[index + 1] * (t - 1.0)) * t * t).clamp(y, next_y) * luminance_gain;
    // The published normal/HBM boundary is 600 nit. Preserve the native normal range.
    let android = if nits <= 2.0 { 0.001709819 }
        else if nits >= 800.0 { 1.0 }
        else if nits > 600.0 { interpolate(0.49975574, 1.0, (nits - 600.0) / 200.0) }
        else { interpolate(0.001709819, 0.49975574, (nits - 2.0) / 598.0) };
    (android * 4095.0 / NORMAL_MAX).clamp(NORMAL_MIN / NORMAL_MAX, 1.0)
}

// Uke Control 3.91.0's normal-range spline, sampled once at the current
// ambient light level instead of approximating a full KWin import file.
pub(super) fn target(mode: u32, lux: f64, maximum: i32) -> Option<i32> {
    let gain = match mode {
        0 => 0.8,
        1 => 1.0,
        2 => 1.2,
        _ => return None,
    };
    if !lux.is_finite() || lux < 0.0 || maximum < 1 { return None; }
    let lux = lux.min(OEM_LUX_NITS.last()?.0);
    let index = OEM_LUX_NITS.partition_point(|&(x, _)| x < lux).saturating_sub(1);
    let value = sample(&slopes(), index, lux, gain);
    Some((value * f64::from(maximum)).round().max(1.0) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_normal_range_and_orders_the_three_presets() {
        for lux in [0.0, 1.0, 8.5, 10.0, 100.0, 900.0, 100_000.0, 110_000.0] {
            let [dim, normal, bright] = [0, 1, 2].map(|mode| target(mode, lux, 2047).unwrap());
            assert!(21 <= dim && dim <= normal && normal <= bright && bright <= 2047);
            if (8.0..=900.0).contains(&lux) { assert!(dim < normal && normal < bright); }
        }
        assert_eq!(target(1, 10.0, 2047), Some(123));
        assert_eq!(target(1, 0.0, 2047), Some(21));
        assert_eq!(target(2, 100_000.0, 2047), Some(2047));
        for lux in [f64::NAN, f64::INFINITY, -1.0] { assert_eq!(target(1, lux, 2047), None); }
        assert_eq!(target(3, 10.0, 2047), None);
        assert_eq!(target(1, 10.0, 0), None);
    }
}
