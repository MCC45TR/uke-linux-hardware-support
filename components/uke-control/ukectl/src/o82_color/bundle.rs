// SPDX-License-Identifier: MIT
// Retained panel-bound O82 HDR10 and version 5 native preset formats.

use std::ffi::{c_uint, c_ulong};

use serde_json::Value;

use super::lcms::Primaries;
use super::legacy_json::Object;
use super::picture::{hsic, memory, put_word};
use super::profile::{Profile, boolean, decode, decode_with_metadata, enabled, field, load_pipeline, number};
use super::{sixzone, tables};
use crate::sha256::sha256;

type Result<T> = std::result::Result<T, &'static str>;

const HDR_HEADER: usize = 64;
const HEADER: usize = 96;
const RECORD: usize = 160;
const MAX_PRESETS: usize = 64;
const LIMIT: usize = 8 * 1024 * 1024;
const METADATA_LIMIT: usize = 2 * 1024 * 1024;

const IGC: u32 = 1;
const GAMUT: u32 = 2;
const GC: u32 = 4;
const HSIC: u32 = 8;
const SIXZONE: u32 = 16;
const MEMORY: u32 = 32;
const HDR: u32 = 64;
const DITHER: u32 = 128;
const BLOCK_HDR: u32 = 8;

#[link(name = "z")]
unsafe extern "C" {
    fn crc32(crc: c_ulong, bytes: *const u8, length: c_uint) -> c_ulong;
}

fn checksum(data: &[u8]) -> u32 {
    // Both on-disk formats bound the data to eight MiB.
    unsafe { crc32(0, data.as_ptr(), data.len() as c_uint) as u32 }
}

#[derive(Clone, Copy)]
pub(super) enum Panel {
    O82_36 = 0x36,
    O82_42 = 0x42,
}

impl Panel {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::O82_36 => "xiaomi_o82_36_02_0a_vid_mode_dualdsi_dsc_panel",
            Self::O82_42 => "xiaomi_o82_42_02_0b_vid_mode_dualdsi_dsc_panel",
        }
    }

    pub(super) fn input_hash(self) -> &'static str {
        match self {
            Self::O82_36 => "bd88eb94134e5f62c05eebaa0a9e4b5267968363f72f440018b98a15d1bd9122",
            Self::O82_42 => "2b6442ce0e8fef6d1b008cdeca3838450282868d385f6e3056c0a4ce2b8949d8",
        }
    }
}

fn put_hash(output: &mut [u8], offset: usize, hash: &str) -> Result<()> {
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid source hash");
    }
    for (index, byte) in output[offset..offset + 32].iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hash[index * 2..index * 2 + 2], 16).map_err(|_| "Invalid source hash")?;
    }
    Ok(())
}

pub(super) fn hdr(factory: &Profile, panel: Panel) -> Result<Vec<u8>> {
    let payload = tables::encode(factory, Primaries::DisplayP3, true)?;
    let mut output = vec![0; HDR_HEADER];
    output[..8].copy_from_slice(b"O82HDR10");
    for (offset, word) in [
        (8, 1), (12, panel as u32), (16, (HDR_HEADER + payload.len()) as u32),
        (20, checksum(&payload)), (24, tables::PEAK_NITS), (28, tables::BLACK_10000),
    ] {
        put_word(&mut output, offset, word);
    }
    put_hash(&mut output, 32, panel.input_hash())?;
    output.extend_from_slice(&payload);
    Ok(output)
}

fn append(output: &mut Vec<u8>, record: usize, offset: usize, bytes: &[u8]) -> Result<()> {
    if bytes.len() > LIMIT - output.len() {
        return Err("Native preset bundle is too large");
    }
    let position = output.len();
    put_word(output, record + offset, position as u32);
    put_word(output, record + offset + 4, bytes.len() as u32);
    output.extend_from_slice(bytes);
    Ok(())
}

const OPTIONAL_OPERATIONS: [&str; 5] = [
    "PostBlendPCC", "PostBlendDE", "PostBlendDither", "PostBlendPaDither", "PostBlendGameBlob",
];

struct Preset {
    primaries: Primaries,
    hdr: bool,
    flags: u32,
    dither: Option<u32>,
    tables: Option<Vec<u8>>,
    sixzone: Option<Vec<u8>>,
    hsic: [u8; 24],
    memory: [u8; 112],
    metadata: Vec<u8>,
}

impl Preset {
    fn read(mode: &Value) -> Result<Self> {
        let operations = mode.as_object().ok_or("Non-object preset")?;
        if operations.keys().any(|key| {
            key.starts_with("PostBlend") && !OPTIONAL_OPERATIONS.contains(&key.as_str())
                && !matches!(key.as_str(), "PostBlendIGC" | "PostBlendGC" | "PostBlendGamut" | "PostBlendPa" | "PostBlendHdrBlob")
        }) {
            return Err("Unrecognized preset operation");
        }
        let applies = field(mode, "Applicability")?;
        let primaries = match field(applies, "ColorPrimaries")?.as_str() {
            Some("P3") => Primaries::DisplayP3,
            Some("sRGB") => Primaries::Srgb,
            _ => return Err("Unsupported preset input gamut"),
        };
        let hdr = match field(mode, "DynamicRange")?.as_str() {
            Some("HDR") => true,
            Some("SDR") => false,
            _ => return Err("Unsupported preset dynamic range"),
        };
        if field(applies, "GammaTransfer")?.as_str() != Some("sRGB") {
            return Err("Unsupported preset input transfer");
        }
        let igc = decode(mode, "PostBlendIGC")?;
        let gc = decode(mode, "PostBlendGC")?;
        let gamut = decode(mode, "PostBlendGamut")?;
        let (picture, picture_bytes) = decode_with_metadata(mode, "PostBlendPa")?;
        let factory = load_pipeline(&igc, &gc, &gamut)?;
        let mut flags = IGC | GC;
        if enabled(&gamut)? {
            flags |= GAMUT;
        }
        let dither = if boolean(field(&igc, "ditherEnable")?)? {
            let strength = number(field(&igc, "ditherStrength")?)?;
            if !(0.0..=15.0).contains(&strength) || strength != strength.floor() {
                return Err("Invalid IGC dither strength");
            }
            flags |= DITHER;
            Some(strength as u32)
        } else {
            None
        };
        for operation in OPTIONAL_OPERATIONS {
            if operations.contains_key(operation) && enabled(&decode(mode, operation)?)? {
                return Err("Unsupported active preset operation");
            }
        }
        let hsic = hsic(&picture)?;
        let memory = memory(&picture)?;
        let sixzone = sixzone::convert(&picture)?;
        if hsic[0] != 0 {
            flags |= HSIC;
        }
        if (memory[0] | memory[4]) != 0 {
            flags |= MEMORY;
        }
        if sixzone.is_some() {
            flags |= SIXZONE;
        }
        let mut metadata = br#"{"PostBlendPa":"#.to_vec();
        metadata.extend_from_slice(&picture_bytes);
        let tables = if operations.contains_key("PostBlendHdrBlob") {
            let (blob, blob_bytes) = decode_with_metadata(mode, "PostBlendHdrBlob")?;
            if field(&blob, "blob")?.as_str().is_none_or(str::is_empty) {
                return Err("Empty HDR preset data");
            }
            flags |= HDR;
            metadata.extend_from_slice(br#","PostBlendHdrBlob":"#);
            metadata.extend_from_slice(&blob_bytes);
            None
        } else {
            if hdr {
                return Err("HDR preset lacks its HDR operation");
            }
            Some(tables::encode(&factory, primaries, false)?)
        };
        metadata.push(b'}');
        if metadata.len() > METADATA_LIMIT {
            return Err("Invalid preserved preset data length");
        }
        Ok(Self { primaries, hdr, flags, dither, tables, sixzone, hsic, memory, metadata })
    }

    fn append(self, output: &mut Vec<u8>, record: usize) -> Result<()> {
        let gamut_id = match self.primaries {
            Primaries::Srgb => 0,
            Primaries::DisplayP3 => 1,
        };
        put_word(output, record + 64, gamut_id);
        put_word(output, record + 68, u32::from(self.hdr));
        put_word(output, record + 72, self.flags);
        if let Some(strength) = self.dither {
            put_word(output, record + 128, 1);
            put_word(output, record + 132, strength);
        }
        if let Some(tables) = self.tables {
            append(output, record, 80, &tables)?;
            if let Some(sixzone) = self.sixzone {
                append(output, record, 136, &sixzone)?;
            }
            append(output, record, 144, &self.hsic)?;
            append(output, record, 152, &self.memory)?;
        } else {
            put_word(output, record + 76, BLOCK_HDR);
        }
        append(output, record, 88, &self.metadata)
    }
}

pub(super) fn presets(document: &Value, original: &Object, panel: Panel, key: &str) -> Result<Vec<u8>> {
    let modes = field(document, key)?.as_object().ok_or("Invalid preset collection")?;
    let mut names: Vec<_> = modes.keys().collect();
    if names.is_empty() || names.len() > MAX_PRESETS {
        return Err("Invalid preset count");
    }
    names.sort_unstable();
    let end = HEADER + names.len() * RECORD;
    let mut output = vec![0; end];
    output[..8].copy_from_slice(b"O82COLR5");
    for (offset, word) in [
        (8, 5), (12, panel as u32), (24, names.len() as u32), (28, RECORD as u32),
        (64, tables::PEAK_NITS), (68, tables::BLACK_10000), (72, end as u32),
    ] {
        put_word(&mut output, offset, word);
    }
    put_hash(&mut output, 32, panel.input_hash())?;
    for (index, name) in names.into_iter().enumerate() {
        if !(1..64).contains(&name.len()) || name.starts_with(' ') || name.ends_with(' ')
            || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b' '))
        {
            return Err("Invalid preset name");
        }
        let record = HEADER + index * RECORD;
        output[record..record + name.len()].copy_from_slice(name.as_bytes());
        let mode = original.compact(&[key, name])?;
        let digest = sha256(&mode).map_err(|_| "Cannot hash preset metadata")?;
        put_hash(&mut output, record + 96, &digest)?;
        let parsed = modes.get(name.as_str()).ok_or("Missing preset")?;
        Preset::read(parsed)?.append(&mut output, record)?;
    }
    let length = output.len() as u32;
    let crc = checksum(&output[24..]);
    put_word(&mut output, 16, length);
    put_word(&mut output, 20, crc);
    Ok(output)
}

pub(super) fn preset_counts(data: &[u8]) -> (usize, usize) {
    let total = (data[HEADER..].len() / RECORD).min(usize::from(data[24]));
    let compiled = data[HEADER..].chunks_exact(RECORD).take(total).filter(|record| record[76] == 0).count();
    (total, compiled)
}
