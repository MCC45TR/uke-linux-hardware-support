// SPDX-License-Identifier: MIT
// Retained O82 HSIC and memory color conversion and private payload layout.

use serde_json::Value;

use super::profile::{boolean, enabled, field, number};

type Result<T> = std::result::Result<T, &'static str>;
const HSIC_SIZE: usize = 24;
const MEMORY_SIZE: usize = 112;

#[link(name = "m")]
unsafe extern "C" {
    fn fegetround() -> libc::c_int;
}

fn nearest() -> Result<()> {
    // Fedora's supported AArch64 and x86_64 environments use zero for FE_TONEAREST.
    if unsafe { fegetround() } == 0 { Ok(()) } else { Err("Color conversion requires nearest-even rounding") }
}

pub(super) fn put_word(output: &mut [u8], offset: usize, value: u32) {
    output[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn signed(object: &Value, name: &str) -> Result<i32> {
    let value = number(field(object, name)?)?;
    if value == value.floor() && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value) {
        Ok(value as i32)
    } else {
        Err("Invalid signed picture field")
    }
}

fn unsigned(object: &Value, name: &str) -> Result<u32> {
    let value = number(field(object, name)?)?;
    if value == value.floor() && (0.0..=f64::from(u32::MAX)).contains(&value) {
        Ok(value as u32)
    } else {
        Err("Invalid unsigned picture field")
    }
}

fn scalar(object: &Value, name: &str) -> Result<f32> {
    let value = number(field(object, name)?)?;
    if value.abs() <= f64::from(f32::MAX) { Ok(value as f32) } else { Err("Invalid picture scalar") }
}

pub(super) fn hsic(picture: &Value) -> Result<[u8; HSIC_SIZE]> {
    nearest()?;
    let hue = signed(picture, "hue")?;
    let saturation = scalar(picture, "sat")?;
    let value = scalar(picture, "val")?;
    let contrast = scalar(picture, "cont")?;
    let threshold = scalar(picture, "satThresh")?;
    let active = hue != 0 || [saturation, value, contrast, threshold].into_iter().any(|value| value != 0.0);
    let adjustment = |value: f32, bound: f32| {
        let product = value.clamp(-bound, bound) * 65.0f32;
        ((product / bound) as i32 as u32) & 255
    };
    let mut output = [0; HSIC_SIZE];
    let words = [
        if active { 15 } else { 0 },
        (hue.clamp(-180, 180) * 768 / 180) as u32 & 4095,
        adjustment(saturation, 1.0) | ((threshold.clamp(0.0, 1.0) * 255.0) as u32 & 255) << 8,
        adjustment(value, 255.0),
        adjustment(contrast, 1.0),
    ];
    for (index, word) in words.into_iter().enumerate() {
        put_word(&mut output, index * 4, word);
    }
    Ok(output)
}

fn edge(object: &Value, skin: bool) -> Result<u32> {
    let value = |name| match field(object, name)?.as_str() {
        Some("SLOPE") => Ok(1),
        Some("STEP") => Ok(0),
        _ => Err("Invalid memory edge"),
    };
    let left = value("trapezoidEdgeLeft")?;
    let right = value("trapezoidEdgeRight")?;
    // OEM SetConfig checks both keys, then repeats the left value for skin saturation.
    Ok(left | (if skin { left } else { right }) << 1)
}

fn percent(value: f32) -> u32 {
    let product = value.clamp(0.0, 100.0) * 255.0f32;
    (product / 100.0f32) as u32
}

fn color_adjustment(value: f32, hue_extent: u32) -> u32 {
    let bounded = value.clamp(-100.0, 100.0);
    let normalized = (bounded + 100.0f32) / 100.0f32 - 1.0f32;
    let scaled = (normalized * 262_144.0f32) / hue_extent as f32;
    // The OEM adds +0.5 before truncating for both signs.
    (((scaled + 0.5).trunc() as i32).clamp(-32_768, 32_767) as u32) & 65_535
}

fn region_words(region: &Value, skin: bool) -> Result<[u32; 8]> {
    let hue = field(region, "hue")?;
    let sat = field(region, "sat")?;
    let val = field(region, "val")?;
    let adjustment = signed(hue, "adj")?;
    // The OEM parser reads an unsigned field and reinterprets its 32 bits as i32.
    let extent = unsigned(hue, "mid")? as i32;
    let minimum = signed(hue, "min")?;
    let maximum = signed(hue, "max")?;
    let sat_adjustment = scalar(sat, "adj")?;
    let val_adjustment = scalar(val, "adj")?;
    let sat_extent = unsigned(sat, "mid")?;
    let val_extent = unsigned(val, "mid")?;
    let sat_min = scalar(sat, "min")?;
    let sat_max = scalar(sat, "max")?;
    let val_min = scalar(val, "min")?;
    let val_max = scalar(val, "max")?;
    let sat_hold = edge(sat, skin)?;
    let val_hold = edge(val, false)?;
    if !enabled(region)? { return Ok([0; 8]); }

    let hue_extent = ((extent.clamp(0, 360) * 1536 / 360) as u32).max(8);
    let saturation = percent(sat_extent as f32).max(8);
    let value = percent(val_extent as f32).max(8);
    let code = adjustment.clamp(-180, 180) * 1536 / 360;
    let ratio = (f64::from(code) / f64::from(hue_extent)) as f32;
    let ratio = ((ratio * 256.0f32).round() as i32).clamp(-32_768, 32_767) as u32;
    let angle = |value: i32| (if value < 0 { value + 360 } else { value }).clamp(0, 360) as u32 * 1536 / 360;
    let reciprocal = |value: u32| ((65_536.0 / f64::from(value) + 0.5) as u32).min(32_767);
    let hold = |value: u32| 3u32.saturating_sub(value);
    let blend = (2_147_483_648.0f32 / (hue_extent * saturation * value) as f32) as u32;
    Ok([
        hue_extent & 0x7ff | (ratio & 65_535) << 16,
        color_adjustment(sat_adjustment, hue_extent) | color_adjustment(val_adjustment, hue_extent) << 16,
        reciprocal(saturation) | reciprocal(value) << 16,
        blend,
        hold(sat_hold) | hold(val_hold) << 2,
        angle(minimum) | angle(maximum) << 16,
        percent(sat_min) | percent(sat_max) << 8 | saturation << 16,
        percent(val_min) | percent(val_max) << 8 | value << 16,
    ])
}

pub(super) fn memory(picture: &Value) -> Result<[u8; MEMORY_SIZE]> {
    nearest()?;
    let mut output = [0; MEMORY_SIZE];
    let mut protection = 0;
    let mut mask = 0;
    for (index, name) in ["MemColSkin", "MemColSky", "MemColFol"].into_iter().enumerate() {
        let region = field(picture, name)?;
        for (bit, name) in ["hue", "sat", "val"].into_iter().enumerate() {
            protection |= u32::from(boolean(field(field(region, name)?, "protect")?)?) << bit;
        }
        protection |= u32::from(boolean(field(region, "protectContrast")?)?) << 3;
        protection |= u32::from(boolean(field(region, "protectVsSixZone")?)?) << 4;
        protection |= u32::from(!boolean(field(region, "blendingEnable")?)?) << 5;
        // A disabled region is validated, contributes protection and emits zero words.
        let words = region_words(region, index == 0)?;
        if enabled(region)? { mask |= 1 << index; }
        for (word, value) in words.into_iter().enumerate() {
            put_word(&mut output, 16 + index * 32 + word * 4, value);
        }
    }
    for (offset, value) in [(0, mask), (4, protection), (8, 1)] {
        put_word(&mut output, offset, value);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn words(bytes: &[u8]) -> Vec<u32> {
        bytes.chunks_exact(4).map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap())).collect()
    }

    #[test]
    fn preserves_hsic_signed_codes_and_truncates_the_threshold() {
        let picture = |hue, sat, value, contrast, threshold| json!({
            "hue":hue, "sat":sat, "val":value, "cont":contrast, "satThresh":threshold,
        });
        assert_eq!(words(&hsic(&picture(0, 0.0, 0.0, 0.0, 0.0)).unwrap()), [0; 6]);
        assert_eq!(words(&hsic(&picture(180, 1.0, 255.0, 1.0, 1.0)).unwrap()),
            [15, 0x300, 0xff41, 0x41, 0x41, 0]);
        assert_eq!(words(&hsic(&picture(-180, -1.0, -255.0, -1.0, 0.0)).unwrap()),
            [15, 0xd00, 0xbf, 0xbf, 0xbf, 0]);
        assert_eq!(words(&hsic(&picture(42, 0.5, 127.5, -0.5, 0.5)).unwrap()),
            [15, 0xb3, 0x7f20, 0x20, 0xe0, 0]);
    }

    #[test]
    fn preserves_skin_edge_behavior_and_protection_from_disabled_regions() {
        let mut skin = json!({
            "enable": true, "protectContrast":false, "protectVsSixZone":false, "blendingEnable":true,
            "hue":{"adj":0,"mid":0,"min":0,"max":360,"protect":false},
            "sat":{"adj":0,"mid":0,"min":0,"max":100,"protect":false,"trapezoidEdgeLeft":"STEP","trapezoidEdgeRight":"SLOPE"},
            "val":{"adj":0,"mid":0,"min":0,"max":100,"protect":false,"trapezoidEdgeLeft":"STEP","trapezoidEdgeRight":"SLOPE"}
        });
        let sky = skin.clone();
        let mut foliage = skin.clone();
        foliage["enable"] = json!(false);
        foliage["hue"]["protect"] = json!(true);
        foliage["blendingEnable"] = json!(false);
        let bundle = |skin: &Value| json!({"MemColSkin":skin,"MemColSky":sky,"MemColFol":foliage});
        let output = words(&memory(&bundle(&skin)).unwrap());
        assert_eq!(output[..4], [3, 0x21, 1, 0]);
        assert_eq!(output[4..12], [8, 0, 0x2000_2000, 0x40_0000, 7, 0x0600_0000, 0x8ff00, 0x8ff00]);
        assert_eq!(output[16], 5);
        assert_eq!(output[20..], [0; 8]);
        skin["sat"]["trapezoidEdgeRight"] = json!("invalid");
        assert!(memory(&bundle(&skin)).is_err());
    }
}
