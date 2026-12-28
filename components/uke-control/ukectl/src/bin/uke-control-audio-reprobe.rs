// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

// Keep this login helper independent of the desktop and multimedia libraries.
#[path = "../board.rs"]
mod board;
#[path = "../process.rs"]
pub mod process;

const SOUND_CARD: &[u8] = b"alsa_card.platform-sound-uke";
const SAVED_PROFILE: &[u8] = b"alsa_card.platform-sound-uke=HiFi";
const DRIVER: &[u8] = b"\"uke_audio_card\"";
const MAX_PROFILE_BYTES: u64 = 64 * 1024;
const MAX_REPLY_BYTES: usize = 1024 * 1024;

fn owned_card_missing_hifi(cards: &[u8]) -> bool {
    let mut internal = false;
    let mut driver = false;
    let mut hifi = false;
    for line in cards.split(|&byte| byte == b'\n') {
        let mut fields = line.split(|byte| byte.is_ascii_whitespace()).filter(|word| !word.is_empty());
        match (fields.next(), fields.next(), fields.next()) {
            (Some(b"Name:"), name, extra) => {
                internal = name == Some(SOUND_CARD) && extra.is_none();
                driver = false;
                hifi = false;
            }
            (Some(b"alsa.driver_name"), separator, name) if internal => {
                if driver || separator != Some(b"=") || name != Some(DRIVER) || fields.next().is_some() {
                    return false;
                }
                driver = true;
            }
            (Some(b"HiFi:"), _, _) if internal => hifi = true,
            (Some(b"Active"), Some(b"Profile:"), profile) if internal => {
                return driver && profile == Some(b"off") && fields.next().is_none() && !hifi;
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
    let Ok(file) = File::options().read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_NOCTTY).open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_PROFILE_BYTES) {
        return false;
    }
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1).read_to_end(&mut bytes)
        .is_ok_and(|n| n <= MAX_PROFILE_BYTES as usize && saved_profile(&bytes))
}

fn saved_profile(bytes: &[u8]) -> bool {
    if bytes.contains(&0) {
        return false;
    }
    let mut entries = bytes.split(|&byte| byte == b'\n').filter(|line| {
        line.strip_prefix(SOUND_CARD).is_some_and(|suffix| suffix.starts_with(b"="))
    });
    entries.next() == Some(SAVED_PROFILE) && entries.next().is_none()
}

fn pactl(args: &[&str], deadline: Instant) -> Option<Vec<u8>> {
    let remaining = deadline.checked_duration_since(Instant::now())?;
    let (status, bytes) = process::capture_stdout_quiet(
        Command::new("/usr/bin/pactl").args(args), remaining, MAX_REPLY_BYTES,
    ).ok()?;
    status.success().then_some(bytes)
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
    // Leave time for the restart request within the eight-second unit timeout.
    let deadline = Instant::now() + Duration::from_secs(5);
    if !board::is_uke_at(Path::new("/proc/device-tree/compatible"), 4096)
        || !wireplumber_state().is_some_and(|path| saved_hifi(&path))
        || !safe_for_reprobe(|args| pactl(args, deadline))
    {
        return ExitCode::SUCCESS;
    }
    println!("Reprobing the internal sound card after an incomplete startup profile scan.");
    let error = Command::new("/usr/bin/systemctl").args(["--user", "--no-block", "try-restart", "wireplumber.service"])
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
    fn only_one_unambiguous_hifi_selection_allows_recovery() {
        assert!(saved_profile(SAVED_PROFILE));
        let data = b"[default-profile]\nother=off\nalsa_card.platform-sound-uke=HiFi\n";
        assert!(saved_profile(data));
        for tail in [
            b"\0".as_slice(), SAVED_PROFILE, b"alsa_card.platform-sound-uke=off",
        ] {
            assert!(!saved_profile(&[data.as_slice(), tail].concat()));
        }
        assert!(!saved_profile(b"alsa_card.platform-sound-uke=HiFi2"));
        assert!(!saved_profile(b"other=HiFi\n"));
    }

    #[test]
    fn rejects_oversized_and_indirect_state_before_using_a_valid_prefix() {
        use std::fs;
        use std::os::unix::fs::{symlink, DirBuilderExt};
        let dir = std::env::temp_dir().join(format!("uke-audio-test-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let path = dir.join("default-profile");
        let link = dir.join("link");
        let mut data = SAVED_PROFILE.to_vec();
        data.resize(MAX_PROFILE_BYTES as usize, b'\n');
        fs::write(&path, &data).unwrap();
        assert!(saved_hifi(&path));
        symlink(&path, &link).unwrap();
        assert!(!saved_hifi(&link));
        data.push(b'\n');
        fs::write(&path, data).unwrap();
        assert!(!saved_hifi(&path));
        assert!(!saved_hifi(&dir));
        assert!(!saved_hifi(Path::new("/dev/null")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn recognizes_only_the_internal_owned_card_with_no_hifi_profile() {
        assert!(owned_card_missing_hifi(MISSING));
        let text = std::str::from_utf8(MISSING).unwrap();
        for (from, to) in [("Profiles:", "Profiles:\n HiFi: HiFi"),
            ("uke_audio_card", "snd_soc_card"), ("Active Profile: off", "Active Profile: HiFi"),
            ("platform-sound-uke", "external-card"), ("Active Profile: off", ""),
            ("driver_name =", "driver_name ?"), ("Profile: off", "Profile: off invalid"),
            ("platform-sound-uke", "platform-sound-uke extra"),
            ("Properties:", "Properties:\n alsa.driver_name = \"uke_audio_card\""),
            ("driver_name =", "driver_name = spoof")] {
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
