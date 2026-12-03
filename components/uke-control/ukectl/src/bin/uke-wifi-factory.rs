// SPDX-License-Identifier: MIT

use std::ffi::{CString, OsString};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{FromRawFd, IntoRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[path = "../factory_persist.rs"]
mod factory_persist;

use factory_persist::{open_child, open_directory, open_factory, AdmissionError};

const RECORD_LIMIT: usize = 1024;
const CONFIG_DIR: &str = "/run/NetworkManager/conf.d";
const CONFIG_NAME: &str = "60-uke-factory-wifi.conf";
const TEMPORARY: &str = ".uke-factory-wifi.XXXXXX";

fn factory_mac(text: &[u8]) -> Result<[u8; 6], &'static str> {
    if text.len() > RECORD_LIMIT {
        return Err("Factory WLAN record is too large");
    }
    let mut value = None;
    for line in text.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(address) = line.strip_prefix(b"wlan0=") {
            if value.replace(address).is_some() {
                return Err("Duplicate factory WLAN address");
            }
        }
    }
    let value = value.filter(|address| address.len() == 12)
        .ok_or("Missing or invalid factory WLAN address")?;
    let mut bytes = [0; 6];
    for (byte, digits) in bytes.iter_mut().zip(value.chunks_exact(2)) {
        const INVALID: &str = "Invalid factory WLAN hexadecimal digit";
        let hi = char::from(digits[0]).to_digit(16).ok_or(INVALID)? as u8;
        let lo = char::from(digits[1]).to_digit(16).ok_or(INVALID)? as u8;
        *byte = (hi << 4) | lo;
    }
    if bytes == [0; 6] || bytes[0] & 1 != 0 {
        return Err("Factory WLAN address is not unicast");
    }
    Ok(bytes)
}

fn factory_record(root: &File, expected_device: u64) -> Result<Vec<u8>, &'static str> {
    let directory = open_child(root, c"wlan", libc::O_DIRECTORY)
        .map_err(|_| "Factory WLAN directory is unavailable")?;
    let input = open_child(&directory, c"wlan_mac.bin", libc::O_NONBLOCK)
        .map_err(|_| "Factory WLAN record is unavailable")?;
    const DEVICE: &str = "Factory WLAN record is not a regular file on persist";
    let record = input.metadata().map_err(|_| DEVICE)?;
    if directory.metadata().map_err(|_| DEVICE)?.dev() != expected_device
        || record.dev() != expected_device || !record.is_file()
    {
        return Err(DEVICE);
    }
    if !(1..=RECORD_LIMIT as u64).contains(&record.len()) {
        return Err("Invalid factory WLAN record size");
    }
    let mut bytes = Vec::with_capacity(record.len() as usize);
    input.take(RECORD_LIMIT as u64 + 1).read_to_end(&mut bytes)
        .map_err(|_| "Factory WLAN record read failed")?;
    if bytes.len() as u64 != record.len() {
        return Err("Factory WLAN record size changed");
    }
    Ok(bytes)
}

fn prepare_config(directory: &Path) -> Result<(File, PathBuf), &'static str> {
    const CREATE: &str = "Cannot create private NetworkManager configuration";
    let template = CString::new(directory.join(TEMPORARY).as_os_str().as_bytes()).map_err(|_| CREATE)?;
    let mut name = template.into_bytes_with_nul();
    // mkostemp reserves the file exclusively with mode 0600 and fills its name.
    let fd = unsafe { libc::mkostemp(name.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(CREATE);
    }
    name.pop();
    let path = PathBuf::from(OsString::from_vec(name));
    Ok((unsafe { File::from_raw_fd(fd) }, path))
}

fn publish(directory: &Path, [a, b, c, d, e, f]: [u8; 6]) -> Result<(), &'static str> {
    let parent = open_directory(directory).map_err(|_| "Cannot open NetworkManager configuration directory")?;
    let config = format!("[connection-uke-factory-wifi]\nmatch-device=driver:ath11k\n\
                         wifi.cloned-mac-address={a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}\n");
    let (mut output, temporary) = prepare_config(directory)?;
    let saved = output.write_all(config.as_bytes()).and_then(|()| output.sync_all());
    // The descriptor is released once, and a close error prevents publication.
    let closed = unsafe { libc::close(output.into_raw_fd()) };
    let result = saved.and_then(|()| {
        if closed != 0 {
            return Err(io::Error::last_os_error());
        }
        fs::rename(&temporary, directory.join(CONFIG_NAME))
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("Cannot publish factory NetworkManager configuration");
    }
    parent.sync_all().map_err(|_| "Cannot sync NetworkManager configuration directory")
}

fn provision() -> Result<(), &'static str> {
    let (root, device) = open_factory().map_err(|error| match error {
        AdmissionError::Open => "Factory persist directory is unavailable",
        AdmissionError::Device => "Factory persist is not the physical persist partition",
        AdmissionError::Flags => "Factory persist must be mounted read-only, nodev, nosuid and noexec",
    })?;
    let mac = factory_mac(&factory_record(&root, device)?)?;
    publish(Path::new(CONFIG_DIR), mac)
}

fn main() -> ExitCode {
    match provision() {
        Ok(()) => {
            println!("Factory WLAN address admitted from read-only persist");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Factory WLAN provisioning failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let template = std::env::temp_dir().join("uke-wifi-test.XXXXXX");
            let mut name = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
            // mkdtemp fills the six final bytes and creates the test directory privately.
            assert!(!unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) }.is_null());
            name.pop();
            Self(PathBuf::from(OsString::from_vec(name)))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const TEXT: &[u8] = b"wlan0=021122aAbBcC\n";
    const MAC: [u8; 6] = [2, 0x11, 0x22, 0xaa, 0xbb, 0xcc];

    #[test]
    fn accepts_exact_single_unicast_wlan0_record() {
        assert_eq!(factory_mac(TEXT), Ok(MAC));
        assert_eq!(factory_mac(b"wlan1=001122334456\r\nwlan0=021122aAbBcC\r\n"), Ok(MAC));
        assert_eq!(factory_mac(b"other=\xff\nwlan0=021122aAbBcC"), Ok(MAC));
        for invalid in [b"".as_slice(), b"wlan0=000000000000", b"wlan0=FFFFFFFFFFFF",
            b"wlan0=011122334455", b"wlan0=00112233445", b"wlan0=00112233445G",
            b"wlan0=001122334455\nwlan0=001122334456", b"wlan0=\nwlan0=001122334455",
            b"wlan0=001122334455;evil", b"wlan0=001122334455\0"] {
            assert!(factory_mac(invalid).is_err());
        }
        let mut oversized = TEXT.to_vec();
        oversized.resize(RECORD_LIMIT + 1, b'#');
        assert!(factory_mac(&oversized).is_err());
    }

    #[test]
    fn reads_only_admitted_descriptor_relative_wlan_records() {
        let fixture = Fixture::new();
        let root = open_directory(&fixture.0).unwrap();
        let device = root.metadata().unwrap().dev();
        let outside = fixture.0.join("synthetic-record");
        fs::write(&outside, TEXT).unwrap();
        let wlan = fixture.0.join("wlan");
        fs::create_dir(&wlan).unwrap();
        let record = wlan.join("wlan_mac.bin");
        fs::write(&record, TEXT).unwrap();
        assert_eq!(factory_record(&root, device).unwrap(), TEXT);
        assert!(factory_record(&root, device ^ 1).is_err());
        let mut bytes = TEXT.to_vec();
        bytes.resize(RECORD_LIMIT, b'#');
        fs::write(&record, &bytes).unwrap();
        assert_eq!(factory_record(&root, device).unwrap().len(), RECORD_LIMIT);
        bytes.push(b'#');
        fs::write(&record, bytes).unwrap();
        assert!(factory_record(&root, device).is_err());
        fs::write(&record, b"").unwrap();
        assert!(factory_record(&root, device).is_err());
        fs::remove_file(&record).unwrap();
        fs::create_dir(&record).unwrap();
        assert!(factory_record(&root, device).is_err());
        fs::remove_dir(&record).unwrap();
        let fifo = CString::new(record.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert!(factory_record(&root, device).is_err());
        fs::remove_file(&record).unwrap();
        symlink(&outside, &record).unwrap();
        assert!(factory_record(&root, device).is_err());
        fs::remove_file(&record).unwrap();
        fs::remove_dir(&wlan).unwrap();
        assert!(factory_record(&root, device).is_err());
        symlink(&fixture.0, &wlan).unwrap();
        assert!(factory_record(&root, device).is_err());
        assert_eq!(fs::read(outside).unwrap(), TEXT);
    }

    #[test]
    fn publishes_private_complete_config_and_removes_failed_temporary_file() {
        let fixture = Fixture::new();
        let config = fixture.0.join(CONFIG_NAME);
        let elsewhere = fixture.0.join("other");
        fs::write(&elsewhere, b"another file").unwrap();
        symlink(&elsewhere, &config).unwrap();
        publish(&fixture.0, MAC).unwrap();
        assert_eq!(fs::read(&config).unwrap(), b"[connection-uke-factory-wifi]\nmatch-device=driver:ath11k\nwifi.cloned-mac-address=02:11:22:AA:BB:CC\n");
        assert_eq!(fs::symlink_metadata(&config).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read(&elsewhere).unwrap(), b"another file");
        fs::remove_file(&config).unwrap();
        fs::create_dir(&config).unwrap();
        assert!(publish(&fixture.0, MAC).is_err());
        assert!(config.is_dir());
        assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 2);
    }
}
