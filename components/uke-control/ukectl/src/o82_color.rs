// SPDX-License-Identifier: MIT

mod bundle;
mod lcms;
mod legacy_json;
mod picture;
mod profile;
mod sixzone;
mod stock;
mod tables;

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::install_profile::stored::bounded_read;
use crate::sha256::sha256;

use bundle::Panel;
use legacy_json::Object;

const USAGE: &str = "usage: uke-o82-color-profile --prepare-kernel RELEASE | [--native-presets|--native-hdr] OEM_QDCM_JSON NEW_PRIVATE_OUTPUT";
pub(super) const INPUT_LIMIT: usize = 32 * 1024 * 1024;

enum Format {
    Icc,
    Hdr,
    Presets,
}

fn existing_input(path: &Path) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > INPUT_LIMIT as u64 {
        return Err(io::Error::other("Invalid OEM profile file"));
    }
    bounded_read(&file, INPUT_LIMIT as u64)
}

fn create_output(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW).open(path)?;
    if let Err(error) = file.write_all(data).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

fn convert(input: &Path, output: &Path, format: Format) -> io::Result<()> {
    let contents = existing_input(input)?;
    let digest = sha256(&contents).map_err(io::Error::other)?;
    let panel = [Panel::O82_36, Panel::O82_42].into_iter()
        .find(|panel| panel.input_hash() == digest).ok_or_else(|| io::Error::other("Unreviewed OEM profile hash"))?;
    let document = profile::parse(&contents).map_err(io::Error::other)?;
    let factory = profile::load_sdr(&document, panel.name()).map_err(io::Error::other)?;
    match format {
        Format::Icc => {
            create_output(output, &lcms::icc(&factory).map_err(io::Error::other)?)?;
            println!("Generated private {} P3 ICC mapping; optical calibration and HDR10/EDR acceptance remain unmeasured", panel.name());
        }
        Format::Hdr => {
            create_output(output, &bundle::hdr(&factory, panel).map_err(io::Error::other)?)?;
            println!("Generated private O82 HDR10/PQ and BT.2020 color data; driver and optical acceptance remain separate");
        }
        Format::Presets => {
            let legacy = Object::parse(&contents).map_err(io::Error::other)?;
            let native = bundle::presets(&document, &legacy, panel, panel.name()).map_err(io::Error::other)?;
            let (count, compiled) = bundle::preset_counts(&native);
            create_output(output, &native)?;
            println!("Generated private bundle: {count} presets, {compiled} compiled; remaining operations preserved with explicit refusal. Native driver/optical acceptance remains separate");
        }
    }
    Ok(())
}

fn self_test() -> io::Result<()> {
    let sample = [0.01, 0.25, 0.92];
    let factory = profile::Profile::synthetic_identity();
    if !factory.map(sample).into_iter().zip(sample).all(|(a, b)| (a - b).abs() < 1e-12) {
        return Err(io::Error::other("Synthetic identity transform differs"));
    }
    lcms::icc(&factory).map_err(io::Error::other)?;
    bundle::hdr(&factory, Panel::O82_42).map_err(io::Error::other)?;
    println!("O82 synthetic gamut, KWin LUT16 stage order and HDR10 firmware checks passed");
    Ok(())
}

pub fn run(args: &[OsString]) -> io::Result<()> {
    match args {
        [command] if command == "--self-test" => self_test(),
        [command, release] if command == "--prepare-kernel" => {
            let release = release.to_str().ok_or_else(|| io::Error::other(USAGE))?;
            stock::prepare(release)
        }
        [command, input, output] if command == "--native-hdr" => {
            convert(Path::new(input), Path::new(output), Format::Hdr)
        }
        [command, input, output] if command == "--native-presets" => {
            convert(Path::new(input), Path::new(output), Format::Presets)
        }
        [input, output] if !input.as_encoded_bytes().starts_with(b"--") => {
            convert(Path::new(input), Path::new(output), Format::Icc)
        }
        _ => Err(io::Error::other(USAGE)),
    }
}
