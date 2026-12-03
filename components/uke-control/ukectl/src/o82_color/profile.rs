// SPDX-License-Identifier: MIT
// Preserve the retained O82 OEM SDR pipeline and its nonuniform gamut grid.

use serde_json::Value;

use super::legacy_json::Object;

type Result<T> = std::result::Result<T, &'static str>;
pub(super) type Rgb = [f64; 3];
const GRID: usize = 17;
const GAMUT_ENTRIES: usize = GRID * GRID * GRID;

pub(super) fn field<'a>(object: &'a Value, name: &str) -> Result<&'a Value> {
    object.get(name).ok_or("Missing profile field")
}

pub(super) fn boolean(value: &Value) -> Result<bool> {
    match value {
        Value::Bool(value) => Ok(*value),
        Value::Number(value) if value.as_i64() == Some(0) => Ok(false),
        Value::Number(value) if value.as_i64() == Some(1) => Ok(true),
        _ => Err("Invalid profile boolean field"),
    }
}

pub(super) fn enabled(object: &Value) -> Result<bool> {
    boolean(field(object, "enable")?)
}

pub(super) fn number(value: &Value) -> Result<f64> {
    value.as_f64().filter(|value| value.is_finite()).ok_or("Invalid numeric profile value")
}

fn depth(value: &Value, remaining: usize) -> bool {
    match value {
        Value::Array(items) => remaining > 0 && items.iter().all(|value| depth(value, remaining - 1)),
        Value::Object(items) => remaining > 0 && items.values().all(|value| depth(value, remaining - 1)),
        _ => true,
    }
}

pub(super) fn parse(bytes: &[u8]) -> Result<Value> {
    let parsed: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid profile JSON")?;
    if !parsed.is_object() || !depth(&parsed, 32) {
        return Err("Invalid profile JSON");
    }
    Ok(parsed)
}

fn nibble(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err("Invalid hex payload"),
    }
}

pub(super) fn decode(object: &Value, name: &str) -> Result<Value> {
    Ok(decode_with_metadata(object, name)?.0)
}

pub(super) fn decode_with_metadata(object: &Value, name: &str) -> Result<(Value, Vec<u8>)> {
    let hex = field(object, name)?.as_str().ok_or("Non-string profile payload")?.as_bytes();
    if hex.is_empty() || hex.len() > 2 * 1024 * 1024 || hex.len() % 2 != 0 {
        return Err("Invalid hex payload length");
    }
    let raw: Vec<_> = hex.chunks_exact(2).map(|pair| Ok(nibble(pair[0])? * 16 + nibble(pair[1])?))
        .collect::<Result<_>>()?;
    let mut selected: Option<Vec<u8>> = None;
    for offset in [None, Some(0), Some(1)] {
        let mut candidate = raw.clone();
        if let Some(offset) = offset {
            for pair in candidate[offset..].chunks_exact_mut(2) {
                pair.swap(0, 1);
            }
        }
        if let Ok(parsed) = Object::parse(&candidate) {
            let compact = parsed.compact(&[])?;
            if selected.as_ref().is_some_and(|earlier| *earlier != compact) {
                return Err("Ambiguous payload encoding");
            }
            selected = Some(compact);
        }
    }
    let metadata = selected.ok_or("Unrecognized payload encoding")?;
    Ok((parse(&metadata)?, metadata))
}

fn curve(object: &Value, name: &str, count: usize, maximum: f64) -> Result<Vec<f64>> {
    let rows = field(object, name)?.as_array().filter(|rows| rows.len() == count).ok_or("Invalid curve length")?;
    let mut result = Vec::with_capacity(count);
    for row in rows {
        let value = number(row)?;
        if !(0.0..=maximum).contains(&value) || value != value.floor() {
            return Err("Invalid curve value");
        }
        let value = value / maximum;
        if result.last().is_some_and(|last| value < *last) {
            return Err("Non-monotonic curve");
        }
        result.push(value);
    }
    Ok(result)
}

fn cube(object: &Value, maximum: u32) -> Result<Vec<Rgb>> {
    let rows = field(object, "mapFine")?.as_array().filter(|rows| rows.len() == GAMUT_ENTRIES)
        .ok_or("Invalid gamut table length")?;
    rows.iter().map(|row| {
        let mut channels = row.as_str().ok_or("Invalid gamut entry")?.split(',');
        let mut values = [0.0; 3];
        for entry in &mut values {
            let value = channels.next().filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
                .ok_or("Invalid gamut separator")?;
            let value = value.parse::<u32>().ok().filter(|&value| value <= maximum).ok_or("Invalid gamut value")?;
            *entry = f64::from(value) / f64::from(maximum);
        }
        if channels.next().is_some() { return Err("Trailing gamut data"); }
        Ok(values)
    }).collect()
}

pub(super) fn lookup(table: &[f64], value: f64) -> f64 {
    let at = value.clamp(0.0, 1.0) * (table.len() - 1) as f64;
    let lower = at as usize;
    let fraction = at - lower as f64;
    table[lower] * (1.0 - fraction) + table[(lower + 1).min(table.len() - 1)] * fraction
}

pub(super) fn gamut_knot(at: usize) -> f64 {
    (at * 256).min(4095) as f64 / 4095.0
}

pub(super) fn grid() -> impl Iterator<Item = [usize; 3]> {
    (0..GAMUT_ENTRIES).map(|at| [at % GRID, (at / GRID) % GRID, at / (GRID * GRID)])
}

pub(super) struct Profile {
    pub(super) igc: [Vec<f64>; 3],
    pub(super) gc: [Vec<f64>; 3],
    gamut: Vec<Rgb>,
}

impl Profile {
    pub(super) fn synthetic_identity() -> Self {
        Self {
            igc: std::array::from_fn(|_| (0..257).map(|index| f64::from(index) / 256.0).collect()),
            gc: std::array::from_fn(|_| (0..1024).map(|index| f64::from(index) / 1023.0).collect()),
            gamut: grid().map(|point| point.map(gamut_knot)).collect(),
        }
    }

    pub(super) fn gamut_map(&self, rgb: Rgb) -> Rgb {
        let mut lower = [0; 3];
        let mut fraction = [0.0; 3];
        for (channel, value) in rgb.into_iter().enumerate() {
            // OEM samples are 0, 256, ..., 3840, 4095 with red fastest.
            let code = value.clamp(0.0, 1.0) * 4095.0;
            lower[channel] = ((code as usize) / 256).min(15);
            let width = if lower[channel] == 15 { 255.0 } else { 256.0 };
            fraction[channel] = (code - (lower[channel] * 256) as f64) / width;
        }
        let mut result = [0.0; 3];
        for corner in 0..8 {
            let mut index = 0;
            let mut stride = 1;
            let mut weight = 1.0;
            for channel in 0..3 {
                let upper = (corner >> channel) & 1;
                index += (lower[channel] + upper) * stride;
                stride *= GRID;
                weight *= if upper == 1 { fraction[channel] } else { 1.0 - fraction[channel] };
            }
            for (value, sample) in result.iter_mut().zip(self.gamut[index]) {
                *value += weight * sample;
            }
        }
        result
    }

    pub(super) fn map(&self, rgb: Rgb) -> Rgb {
        let rgb = std::array::from_fn(|channel| lookup(&self.igc[channel], rgb[channel]));
        let mapped = self.gamut_map(rgb);
        std::array::from_fn(|channel| lookup(&self.gc[channel], mapped[channel]))
    }
}

pub(super) fn load_pipeline(igc: &Value, gc: &Value, gamut: &Value) -> Result<Profile> {
    if !enabled(igc)? || !enabled(gc)? { return Err("Inactive IGC or output gamma"); }
    if number(field(gc, "bitsRounding")?)? != 10.0 { return Err("Unsupported output precision"); }
    let mut inverse = [const { Vec::new() }; 3];
    let mut gamma = [const { Vec::new() }; 3];
    for (channel, name) in ["lutR", "lutG", "lutB"].into_iter().enumerate() {
        inverse[channel] = curve(igc, name, 257, 4095.0)?;
        if inverse[channel].last() != Some(&1.0) { return Err("Unexpected IGC endpoint"); }
        gamma[channel] = curve(gc, name, 1024, 1023.0)?;
    }
    let gamut = if enabled(gamut)? { cube(gamut, 4095)? }
        else { grid().map(|point| point.map(gamut_knot)).collect() };
    Ok(Profile { igc: inverse, gc: gamma, gamut })
}

pub(super) fn load_sdr(document: &Value, panel: &str) -> Result<Profile> {
    let modes = field(document, panel)?;
    let standard = field(modes, "standard_P3")?;
    let applies = field(standard, "Applicability")?;
    if field(standard, "DynamicRange")?.as_str() != Some("SDR")
        || field(applies, "ColorPrimaries")?.as_str() != Some("P3")
        || field(applies, "GammaTransfer")?.as_str() != Some("sRGB")
    {
        return Err("Unsupported profile applicability");
    }
    let igc = decode(standard, "PostBlendIGC")?;
    let gc = decode(standard, "PostBlendGC")?;
    let gamut = decode(standard, "PostBlendGamut")?;
    if !enabled(&igc)? || !enabled(&gc)? || !enabled(&gamut)? { return Err("Inactive color pipeline"); }
    if boolean(field(&igc, "ditherEnable")?)? || number(field(&gc, "bitsRounding")?)? != 10.0 {
        return Err("Unsupported dither or precision");
    }
    for name in ["PostBlendPCC", "PostBlendDE", "PostBlendDither"] {
        if enabled(&decode(standard, name)?)? { return Err("Unsupported active color operation"); }
    }
    let pa = decode(standard, "PostBlendPa")?;
    for name in ["cont", "hue", "sat", "satThresh", "val"] {
        if number(field(&pa, name)?)? != 0.0 { return Err("Unsupported picture adjustment"); }
    }
    for name in ["SixZone", "MemColFol", "MemColSkin", "MemColSky"] {
        if enabled(field(&pa, name)?)? { return Err("Unsupported picture adjustment block"); }
    }
    let native = decode(field(modes, "expert_native")?, "PostBlendGamut")?;
    if enabled(&native)? { return Err("Unexpected native gamut state"); }
    let identity = cube(&native, 4096)?;
    if !grid().zip(&identity).all(|(point, actual)| point.map(|at| at as f64 / 16.0) == *actual) {
        return Err("Unrecognized gamut axis order");
    }
    load_pipeline(&igc, &gc, &gamut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_the_original_and_both_pairwise_payload_encodings() {
        let raw = br#"{"enable":1,"curve":[0,1,2]}"#;
        for offset in [None, Some(0), Some(1)] {
            let mut payload = raw.to_vec();
            if let Some(offset) = offset {
                for pair in payload[offset..].chunks_exact_mut(2) { pair.swap(0, 1); }
            }
            let hex = payload.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
            assert_eq!(decode(&json!({"payload":hex}), "payload").unwrap(), parse(raw).unwrap());
        }
        assert!(decode(&json!({"payload":"ffae"}), "payload").is_err());
        assert!(decode(&json!({"payload":"7B7D0"}), "payload").is_err());
        assert!(decode(&json!({"payload":"7B7DXY"}), "payload").is_err());
        assert!(parse(br#"{} []"#).is_err());
    }

    #[test]
    fn interpolates_the_final_255_code_cell_and_keeps_red_fastest() {
        let profile = Profile::synthetic_identity();
        for sample in [[0.1, 0.5, 0.9], [3843.0 / 4095.0, 0.005, 0.99], [1.0, 0.0, 0.75]] {
            for (actual, expected) in profile.map(sample).into_iter().zip(sample) {
                assert!((actual - expected).abs() < 1e-12);
            }
        }
        assert_eq!(grid().nth(17), Some([0, 1, 0]));
        assert!(curve(&json!({"lut":[0,2,1]}), "lut", 3, 2.0).is_err());
        assert!(curve(&json!({"lut":[0,1.5,2]}), "lut", 3, 2.0).is_err());
    }
}
