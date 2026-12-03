// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsString};
use std::fs::{self, File};
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const LEGACY: &[u8] = b"novatek,NVT-ts-spi";
const CAPTURE: &[u8] = b"novatek,nt36532-uke-thp";
const NATIVE: &[u8] = b"novatek,nt36532-uke-touch";

fn compatibility(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(4097).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 4096 && bytes.last() == Some(&0)).then_some(bytes)
}

fn contains_compatibility(bytes: &[u8], expected: &[u8]) -> bool {
    bytes.split(|byte| *byte == 0).any(|item| item == expected)
}

fn valid_release(release: &str) -> bool {
    release.starts_with("7.") && release.len() < 128 && !release.contains("..")
        && release.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
}

fn selected_path(root: &Path, release: &str) -> Result<Option<PathBuf>, &'static str> {
    let board = compatibility(&root.join("sys/firmware/devicetree/base/compatible"));
    if !board.is_some_and(|bytes| {
        contains_compatibility(&bytes, b"xiaomi,uke") && contains_compatibility(&bytes, b"qcom,sm7675")
    }) {
        return Err("Touch launch requires exact Uke / SM7675 identity");
    }
    const AMBIGUOUS: &str = "A unique reviewed Uke touch transport is required";
    let mut transport = None;
    for entry in fs::read_dir(root.join("sys/bus/spi/devices")).map_err(|_| AMBIGUOUS)? {
        let path = entry.map_err(|_| AMBIGUOUS)?.path().join("of_node/compatible");
        let Some(bytes) = compatibility(&path) else { continue; };
        for candidate in [LEGACY, CAPTURE, NATIVE] {
            if contains_compatibility(&bytes, candidate) && transport.replace(candidate).is_some() {
                return Err(AMBIGUOUS);
            }
        }
    }
    let transport = transport.ok_or(AMBIGUOUS)?;
    if transport == NATIVE {
        return Ok(None);
    }
    if transport == CAPTURE {
        if !valid_release(release) {
            return Err("Invalid running Uke kernel release");
        }
        return Ok(Some(root.join("usr/lib/modules").join(release).join("uke/uke-touch-capture")));
    }
    Ok(Some(root.join("usr/libexec/senemos-uke/uke-touch-thp")))
}

fn trusted_executable(path: &Path, owner: libc::uid_t) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_file() && metadata.uid() == owner && metadata.mode() & 0o022 == 0
            && metadata.mode() & 0o100 != 0
    })
}

fn touch_client(root: &Path, release: &str) -> Result<Option<PathBuf>, &'static str> {
    let selected = selected_path(root, release)?;
    if selected.as_ref().is_some_and(|path| !trusted_executable(path, 0)) {
        return Err("Matched touch client is missing or untrusted");
    }
    Ok(selected)
}

fn run(arguments: &[OsString]) -> Result<u8, &'static str> {
    let [mode] = arguments else { return Err("Usage: root uke-touchscreen --daemon|--userspace-needed"); };
    if unsafe { libc::geteuid() } != 0 || (mode != "--daemon" && mode != "--userspace-needed") {
        return Err("Usage: root uke-touchscreen --daemon|--userspace-needed");
    }
    let mut kernel = MaybeUninit::<libc::utsname>::zeroed();
    if unsafe { libc::uname(kernel.as_mut_ptr()) } != 0 {
        return Err("Running kernel release unavailable");
    }
    let kernel = unsafe { kernel.assume_init() };
    let release = unsafe { CStr::from_ptr(kernel.release.as_ptr()) }.to_str()
        .map_err(|_| "Running kernel release unavailable")?;
    let client = touch_client(Path::new("/"), release)?;
    if mode == "--userspace-needed" {
        return Ok(u8::from(client.is_none()));
    }
    if let Some(client) = client {
        let _error = Command::new(client).arg("--daemon").exec();
        return Err("Cannot execute the matched touch client");
    }
    Ok(0)
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    match run(&arguments) {
        Ok(status) => ExitCode::from(status),
        Err(message) => { eprintln!("{message}"); ExitCode::FAILURE }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{symlink, PermissionsExt};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let mut path = *b"/tmp/uke-touch-selector.XXXXXX\0";
            assert!(!unsafe { libc::mkdtemp(path.as_mut_ptr().cast()) }.is_null());
            let path = CStr::from_bytes_with_nul(&path).unwrap().to_bytes();
            Self(std::ffi::OsStr::from_bytes(path).into())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn put(path: &Path, data: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    #[test]
    fn dispatches_only_the_reviewed_transport_and_never_falls_back_from_kernel_capture() {
        let fixture = Scratch::new();
        let root = &fixture.0;
        let board = root.join("sys/firmware/devicetree/base/compatible");
        let leaf = root.join("sys/bus/spi/devices/spi0.0/of_node/compatible");
        let other = root.join("sys/bus/spi/devices/spi0.1/of_node/compatible");
        let legacy = root.join("usr/libexec/senemos-uke/uke-touch-thp");
        let capture = root.join("usr/lib/modules/7.2.12-18/uke/uke-touch-capture");
        assert!(selected_path(root, "7.2.12-18").is_err());
        put(&board, b"xiaomi,uke\0qcom,sm7675\0");
        put(&leaf, b"novatek,NVT-ts-spi\0");
        assert_eq!(selected_path(root, "7.2.12-14").unwrap(), Some(legacy.clone()));
        assert!(touch_client(root, "7.2.12-14").is_err());
        put(&legacy, b"fixture");
        fs::set_permissions(&legacy, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(touch_client(root, "7.2.12-14").is_ok(), unsafe { libc::geteuid() } == 0);
        put(&leaf, b"novatek,nt36532-uke-thp\0");
        assert_eq!(selected_path(root, "7.2.12-18").unwrap(), Some(capture.clone()));
        assert!(touch_client(root, "7.2.12-18").is_err());
        for release in ["", "../legacy", "7.2.12/18", "7...18", "foreign"] {
            assert!(selected_path(root, release).is_err());
        }
        put(&other, b"novatek,NVT-ts-spi\0");
        assert!(selected_path(root, "7.2.12-18").is_err());
        fs::remove_file(&other).unwrap();
        put(&leaf, b"novatek,nt36532-uke-touch\0");
        assert_eq!(touch_client(root, "7.3.0-17").unwrap(), None);
        put(&leaf, b"novatek,nt36532-uke-touch");
        assert!(selected_path(root, "7.3.0-17").is_err());
        put(&leaf, b"novatek,nt36532-uke-touch\0novatek,nt36532-uke-thp\0");
        assert!(selected_path(root, "7.3.0-17").is_err());
    }

    #[test]
    fn rejects_wrong_owner_write_modes_and_symlink_clients() {
        let fixture = Scratch::new();
        let file = fixture.0.join("client");
        let link = fixture.0.join("symlink");
        let owner = unsafe { libc::geteuid() };
        put(&file, b"fixture");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(trusted_executable(&file, owner));
        assert!(!trusted_executable(&file, owner.wrapping_add(1)));
        symlink(&file, &link).unwrap();
        assert!(!trusted_executable(&link, owner));
        for mode in [0o777, 0o775, 0o644] {
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
            assert!(!trusted_executable(&file, owner));
        }
    }
}
