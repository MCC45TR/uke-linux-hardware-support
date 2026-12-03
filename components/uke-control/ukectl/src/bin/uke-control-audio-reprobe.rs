// SPDX-License-Identifier: MIT

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const SOUND_CARD: &[u8] = b"alsa_card.platform-sound-uke";
const SAVED_PROFILE: &[u8] = b"alsa_card.platform-sound-uke=HiFi";
const DRIVER: &[u8] = b"\"uke_audio_card\"";

fn owned_card_missing_hifi(cards: &[u8]) -> bool {
    let mut internal = false;
    let mut driver = false;
    let mut hifi = false;
    for line in cards.split(|&byte| byte == b'\n') {
        let mut fields = line.split(|byte| byte.is_ascii_whitespace()).filter(|word| !word.is_empty());
        match (fields.next(), fields.next(), fields.next()) {
            (Some(b"Name:"), name, _) => {
                internal = name == Some(SOUND_CARD);
                driver = false;
                hifi = false;
            }
            (Some(b"alsa.driver_name"), _, Some(value)) if internal && value == DRIVER => driver = true,
            (Some(b"HiFi:"), _, _) if internal => hifi = true,
            (Some(b"Active"), Some(b"Profile:"), profile) if internal => {
                return driver && profile == Some(b"off") && !hifi;
            }
            _ => (),
        }
    }
    false
}

fn wireplumber_state() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(state.join("wireplumber/default-profile"))
}

fn saved_hifi(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    BufReader::new(file).split(b'\n').map_while(Result::ok).any(|line| line == SAVED_PROFILE)
}

fn pactl(args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("pactl").args(args).env("LC_ALL", "C").output().ok()?;
    output.status.success().then_some(output.stdout)
}

fn without_trailing_lines(bytes: &[u8]) -> &[u8] {
    let Some(end) = bytes.iter().rposition(|&byte| byte != b'\n') else {
        return &[];
    };
    &bytes[..=end]
}

fn safe_for_reprobe(mut read: impl FnMut(&[&str]) -> Option<Vec<u8>>) -> bool {
    read(&["list", "cards"]).is_some_and(|cards| owned_card_missing_hifi(&cards))
        && read(&["get-default-sink"]).is_some_and(|sink| without_trailing_lines(&sink) == b"auto_null")
        && read(&["list", "short", "sink-inputs"]).is_some_and(|streams| without_trailing_lines(&streams).is_empty())
        && read(&["list", "short", "source-outputs"]).is_some_and(|streams| without_trailing_lines(&streams).is_empty())
}

fn main() -> ExitCode {
    let uke = fs::read("/proc/device-tree/compatible").is_ok_and(|data| {
        data.split(|&byte| byte == 0).any(|part| part == b"xiaomi,uke")
    });
    if !uke || !wireplumber_state().is_some_and(|path| saved_hifi(&path)) || !safe_for_reprobe(pactl) {
        return ExitCode::SUCCESS;
    }
    println!("Reprobing the internal sound card after an incomplete startup profile scan.");
    let error = Command::new("systemctl").args(["--user", "--no-block", "try-restart", "wireplumber.service"])
        .env("LC_ALL", "C").exec();
    eprintln!("Cannot request WirePlumber reprobe: {error}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    const MISSING: &[u8] = b"Card #21\n Name: alsa_card.platform-sound-uke\n Properties:\n \
        alsa.driver_name = \"uke_audio_card\"\n Profiles:\n off: Off\n pro-audio: Pro Audio\n Active Profile: off\n";

    #[test]
    fn recognizes_only_the_internal_owned_card_with_no_hifi_profile() {
        assert!(owned_card_missing_hifi(MISSING));
        let text = std::str::from_utf8(MISSING).unwrap();
        for (from, to) in [("Profiles:", "Profiles:\n HiFi: HiFi"),
            ("uke_audio_card", "snd_soc_card"), ("Active Profile: off", "Active Profile: HiFi"),
            ("platform-sound-uke", "external-card"), ("Active Profile: off", "")] {
            assert!(!owned_card_missing_hifi(text.replace(from, to).as_bytes()));
        }
        let other = b" Name: external\n Profiles:\n HiFi: HiFi\n Active Profile: HiFi\n";
        assert!(owned_card_missing_hifi(&[other.as_slice(), MISSING].concat()));
    }

    #[test]
    fn requires_successful_idle_playback_capture_and_default_sink_queries() {
        let checks: &[&[&str]] = &[&["list", "cards"], &["get-default-sink"],
            &["list", "short", "sink-inputs"], &["list", "short", "source-outputs"]];
        let outputs = [MISSING, b"auto_null\n", b"\n", b""].map(|bytes| Some(bytes.to_vec()));
        let accepts = |replies: [Option<Vec<u8>>; 4]| {
            let mut calls = checks.iter().zip(replies);
            safe_for_reprobe(|args| {
                let (expected, reply) = calls.next().unwrap();
                assert_eq!(args, *expected);
                reply
            })
        };
        assert!(accepts(outputs.clone()));
        for index in 0..outputs.len() {
            let mut replies = outputs.clone();
            replies[index] = None;
            assert!(!accepts(replies));
        }
        for (index, active) in [(1, b"alsa_output.hifi\n".as_slice()), (2, b"playing\n"), (3, b"recording\n")] {
            let mut replies = outputs.clone();
            replies[index] = Some(active.to_vec());
            assert!(!accepts(replies));
        }
    }
}
