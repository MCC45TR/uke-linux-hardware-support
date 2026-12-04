// SPDX-License-Identifier: MIT
// O82 SixZone 2.0 coefficient conversion and little-endian private payload.

use serde_json::Value;

use super::picture::put_word;
use super::profile::{enabled, field, number};

type Result<T> = std::result::Result<T, &'static str>;
const SAMPLES: usize = 384;
const HEADER: usize = 32;
const SIZE: usize = HEADER + SAMPLES * 10;

fn curve(value: &Value) -> Result<Vec<u16>> {
    let samples = value.as_array().filter(|samples| samples.len() == SAMPLES)
        .ok_or("Invalid SixZone curve length")?;
    samples.iter().map(|sample| {
        let value = number(sample)?;
        if !(0.0..=4095.0).contains(&value) || value != value.floor() {
            return Err("Invalid SixZone sample");
        }
        Ok(value as u16)
    }).collect()
}

fn percent(object: &Value, name: &str) -> Result<u32> {
    let value = number(field(object, name)?)?;
    if !(0.0..=100.0).contains(&value) || value != value.floor() {
        return Err("Invalid SixZone threshold");
    }
    Ok(value as u32)
}

fn range(object: &Value) -> Result<[u32; 2]> {
    let minimum = percent(object, "min")?;
    let maximum = percent(object, "max")?;
    if minimum > maximum {
        return Err("Inverted SixZone threshold");
    }
    Ok([minimum, maximum])
}

fn hold(object: &Value, offset: u32) -> Result<u8> {
    let step = |name| match field(object, name)?.as_str() {
        Some("STEP") => Ok(1),
        Some("SLOPE") => Ok(0),
        _ => Err("Invalid SixZone edge"),
    };
    let left = step("trapezoidEdgeLeft")?;
    let right = step("trapezoidEdgeRight")?;
    Ok(if offset == 0 { 3 } else { left | right << 1 })
}

fn present<'a>(object: &'a Value, name: &str) -> Option<&'a Value> {
    object.get(name).filter(|value| !value.is_null())
}

pub(super) fn convert(picture: &Value) -> Result<Option<Vec<u8>>> {
    let sixzone = field(picture, "SixZone")?;
    if !enabled(sixzone)? {
        return Ok(None);
    }
    let hue = curve(field(sixzone, "hueCurve")?)?;
    let saturation = curve(field(sixzone, "satCurve")?)?;
    let value = curve(field(sixzone, "valCurve")?)?;
    let middle = present(sixzone, "satCurveMid").map(curve).transpose()?;
    let high = present(sixzone, "satCurveHigh").map(curve).transpose()?;
    let middle = middle.as_ref().unwrap_or(&saturation);
    let high = high.as_ref().unwrap_or(&saturation);

    let thresholds = field(picture, "SixZoneThresholds")?;
    let sat = field(thresholds, "sat")?;
    let val = field(thresholds, "val")?;
    let [sat_min, sat_max] = range(sat)?;
    let [val_min, val_max] = range(val)?;
    let bands = match ["satLow", "satMid", "satHigh"].map(|name| present(sat, name)) {
        [None, None, None] => [[0; 2]; 3],
        [Some(low), Some(mid), Some(high)] => [range(low)?, range(mid)?, range(high)?],
        _ => return Err("Incomplete SixZone saturation bands"),
    };
    let [low, mid, high_band] = bands;
    if low[1] > mid[0] || mid[1] > high_band[0] {
        return Err("Overlapping SixZone saturation bands");
    }
    let sv = match present(sat, "svEnable") {
        None => false,
        Some(value) => value.as_bool().ok_or("Invalid SixZone SV flag")?,
    };

    let q = |value| value * 255 / 100;
    let inverse = |value: u32| if value == 0 { 0 } else { (65_536 / value).min(32_767) };
    let sat_offset = q(percent(sat, "offset")?);
    let val_offset = q(percent(val, "offset")?);
    let lower_gap = mid[0] - low[1];
    let upper_gap = high_band[0] - mid[1];
    let lower_center = low[1] + lower_gap / 2;
    let upper_center = mid[1] + upper_gap / 2;
    let mut output = vec![0; SIZE];
    for (offset, word) in [
        (0, if sv { 15 } else { 7 }),
        (4, q(sat_min) | q(val_min) << 8 | q(val_max) << 16 | q(sat_max) << 24),
        (8, sat_offset | val_offset << 8),
        (12, inverse(sat_offset) | inverse(val_offset) << 16),
        (16, q(lower_center) | q(upper_center) << 8 | q(lower_gap) << 16 | q(upper_gap) << 24),
        (20, inverse(q(lower_gap)) | inverse(q(upper_gap)) << 16),
        (28, SAMPLES as u32),
    ] {
        put_word(&mut output, offset, word);
    }
    output[24] = hold(sat, sat_offset)?;
    output[25] = hold(val, val_offset)?;
    for (index, tuple) in output[HEADER..].chunks_exact_mut(10).enumerate() {
        let samples = [hue[index], saturation[index], middle[index], high[index], value[index]];
        for (sample, word) in samples.into_iter().zip(tuple.chunks_exact_mut(2)) {
            word.copy_from_slice(&sample.to_le_bytes());
        }
    }
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> Value {
        let samples = |slope, offset| (0..SAMPLES).map(|i| (i * slope + offset) % 4096).collect::<Vec<_>>();
        json!({
            "SixZone": {
                "enable": true, "hueCurve": samples(7, 3), "satCurve": samples(13, 29),
                "valCurve": samples(19, 47), "satCurveMid": samples(23, 71), "satCurveHigh": samples(31, 97)
            },
            "SixZoneThresholds": {
                "sat": {
                    "min": 10, "max": 90, "offset": 5, "trapezoidEdgeLeft": "STEP",
                    "trapezoidEdgeRight": "SLOPE", "svEnable": true,
                    "satLow": {"min": 0, "max": 10}, "satMid": {"min": 31, "max": 50},
                    "satHigh": {"min": 73, "max": 100}
                },
                "val": {
                    "min": 20, "max": 80, "offset": 9, "trapezoidEdgeLeft": "SLOPE",
                    "trapezoidEdgeRight": "STEP"
                }
            }
        })
    }

    #[test]
    fn matches_sixzone_reference_words_and_sample_order() {
        let output = convert(&fixture()).unwrap().unwrap();
        let words: Vec<_> = output[..HEADER].chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap())).collect();
        assert_eq!(words, [15, 0xe5cc_3319, 0x160c, 0x0ba2_1555, 0x3a35_9b33, 0x0469_04d4, 0x0201, 384]);
        for (i, tuple) in output[HEADER..].chunks_exact(10).enumerate() {
            let actual: Vec<_> = tuple.chunks_exact(2)
                .map(|sample| usize::from(u16::from_le_bytes(sample.try_into().unwrap()))).collect();
            assert_eq!(actual, [(7*i+3)%4096, (13*i+29)%4096, (23*i+71)%4096, (31*i+97)%4096, (19*i+47)%4096]);
        }
    }

    #[test]
    fn retains_legacy_fallbacks_and_refuses_partial_bands() {
        let mut picture = fixture();
        picture["SixZone"]["satCurveMid"] = Value::Null;
        picture["SixZone"]["satCurveHigh"] = Value::Null;
        let sat = picture["SixZoneThresholds"]["sat"].as_object_mut().unwrap();
        let band = sat.remove("satLow").unwrap();
        assert!(convert(&picture).is_err());
        let sat = picture["SixZoneThresholds"]["sat"].as_object_mut().unwrap();
        sat.remove("satMid");
        sat.remove("satHigh");
        sat.remove("svEnable");
        sat.insert("offset".into(), json!(0));
        let output = convert(&picture).unwrap().unwrap();
        assert_eq!(output[0], 7);
        assert_eq!(output[16..25], [0, 0, 0, 0, 0, 0, 0, 0, 3]);
        assert_eq!(output[34..40], [29, 0, 29, 0, 29, 0]);
        picture["SixZoneThresholds"]["sat"]["satLow"] = band;
        picture["SixZone"]["enable"] = json!(false);
        assert_eq!(convert(&picture).unwrap(), None);
    }
}
