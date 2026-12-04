// SPDX-License-Identifier: MIT

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::ExitCode;

fn trigger(args: &[OsString], sys: &Path, uuid: &Path) -> io::Result<u8> {
    let [control] = args else { return Ok(64) };
    let Some(index) = control.as_bytes().strip_prefix(b"controlC") else { return Ok(64) };
    if index.is_empty() || !index.iter().all(u8::is_ascii_digit) {
        return Ok(64);
    }

    let mut card_name = OsString::from("card");
    card_name.push(OsStr::from_bytes(index));
    let card = sys.join("devices/platform/sound-uke/sound").join(card_name);
    if fs::canonicalize(sys.join("class/sound").join(control)).ok().as_ref() != Some(&card.join(control)) {
        return Ok(0);
    }
    // A queued discovery job can outlive its ALSA card.
    let id = match fs::read(card.join("id")) {
        Ok(id) => id,
        Err(_) => return Ok(0),
    };
    let end = id.iter().rposition(|&byte| byte != b'\n').map_or(0, |last| last + 1);
    if &id[..end] != b"POCOPadX1" {
        return Ok(0);
    }

    let mut event = b"change ".to_vec();
    BufReader::new(File::open(uuid)?).read_until(b'\n', &mut event)?;
    if event.pop() != Some(b'\n') {
        return Err(io::Error::other("Speaker discovery UUID is incomplete"));
    }
    event.extend_from_slice(b" UkeSpeakerReady=1\n");
    OpenOptions::new().write(true).truncate(true).open(card.join("uevent"))?.write_all(&event)?;
    Ok(0)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match trigger(&args, Path::new("/sys"), Path::new("/proc/sys/kernel/random/uuid")) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("uke-speaker-discovery: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn sends_one_event_only_for_the_original_alsa_card() {
        let path = std::env::temp_dir().join(format!("uke-speaker-discovery-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let root = Fixture(path);
        let sys = root.0.join("sys");
        let card = sys.join("devices/platform/sound-uke/sound/card7");
        let control = sys.join("class/sound/controlC7");
        let event = card.join("uevent");
        let uuid = root.0.join("uuid");
        fs::create_dir_all(card.join("controlC7")).unwrap();
        fs::create_dir_all(control.parent().unwrap()).unwrap();
        symlink(card.join("controlC7"), &control).unwrap();
        fs::write(card.join("id"), "POCOPadX1\n\n").unwrap();
        fs::write(&event, []).unwrap();
        let invoke = |value: &str| trigger(&[value.into()], &sys, &uuid);

        fs::write(&uuid, "38fa92fb-9b72-4424-bc17-501d6dcd376f").unwrap();
        assert!(invoke("controlC7").is_err());
        assert!(fs::read(&event).unwrap().is_empty());
        fs::write(&uuid, "38fa92fb-9b72-4424-bc17-501d6dcd376f\nunused\n").unwrap();
        assert_eq!(invoke("controlC7").unwrap(), 0);
        assert_eq!(fs::read_to_string(&event).unwrap(), "change 38fa92fb-9b72-4424-bc17-501d6dcd376f UkeSpeakerReady=1\n");

        fs::write(&event, []).unwrap();
        assert_eq!(invoke("controlC8").unwrap(), 0);
        assert_eq!(invoke("controlC7/uevent").unwrap(), 64);
        assert_eq!(invoke("controlC７").unwrap(), 64);
        assert_eq!(trigger(&[], &sys, &uuid).unwrap(), 64);
        fs::write(card.join("id"), "External\n").unwrap();
        assert_eq!(invoke("controlC7").unwrap(), 0);
        fs::write(card.join("id"), "POCOPadX1\n").unwrap();
        fs::remove_file(&control).unwrap();
        symlink(&card, &control).unwrap();
        assert_eq!(invoke("controlC7").unwrap(), 0);
        assert!(fs::read(&event).unwrap().is_empty());
    }
}
