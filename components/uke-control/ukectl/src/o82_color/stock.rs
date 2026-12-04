// SPDX-License-Identifier: MIT
// Prepare only the approved fitted O82 profile for a non-running kernel.

use std::ffi::{CStr, CString};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use serde_json::Value;

use crate::install_profile::stored::{Directory, bounded_read};
use crate::kernel_update::{device::running_release, package::normal_publication, transaction::release_token};
use crate::managed_firmware::{read_fitted_odm, unstable_release};
use crate::sha256::sha256;

use super::INPUT_LIMIT;
use super::bundle::{self, Panel};
use super::legacy_json::Object;
use super::profile;

fn require(condition: bool, message: &'static str) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| io::Error::other(message))
}

fn release_name(release: &str, running: &str) -> io::Result<()> {
    require(
        release_token(release) && (unstable_release(release) || normal_publication(release)) && release != running,
        "A non-running canonical unstable kernel release is required",
    )
}

fn candidate(data: &Value, release: &str) -> io::Result<()> {
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    let integer = |key: &str| data.get(key).and_then(Value::as_u64);
    let flag = |key: &str| data.get(key).and_then(Value::as_bool);
    require(
        text("kernel_release") == Some(release)
            && text("package_family") == Some("senemos-uke-linux-kernel-mainline-unstable")
            && text("o82_color_initial_preset") == Some("")
            && integer("o82_memory_layer") == Some(1)
            && integer("o82_private_color_bundle_version") == Some(5)
            && integer("o82_lutbus_max_bytes") == Some(41_488)
            && flag("o82_memory_software_support") == Some(true)
            && flag("o82_memory_protection_software_support") == Some(true)
            && flag("o82_explicit_neutral_memory") == Some(true)
            && flag("o82_color_dma_enabled") == Some(false)
            && flag("native_hdr_advertised") == Some(false),
        "Candidate lacks the qualified inactive memory/v5 contract",
    )?;
    require(data.get("source_check_view_only").is_none_or(|value| value.as_bool() == Some(false)),
        "Source-check views cannot receive firmware")
}

fn contains(data: &[u8], name: &[u8]) -> io::Result<bool> {
    for entry in data.split_inclusive(|&byte| byte == 0) {
        let entry = entry.strip_suffix(b"\0").ok_or_else(|| io::Error::other("Unterminated DT compatible field"))?;
        if entry == name {
            return Ok(true);
        }
    }
    Ok(false)
}

fn dt(path: &Path) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    bounded_read(&file, 1024)
}

fn board_panel() -> io::Result<Panel> {
    require(unsafe { libc::geteuid() } == 0, "Administrator authentication is required for local profile preparation")?;
    let root = Path::new("/sys/firmware/devicetree/base");
    let board = dt(&root.join("compatible"))?;
    require(contains(&board, b"xiaomi,uke")? && contains(&board, b"qcom,sm7675")?,
        "Exact Uke/SM7675 identity required")?;
    let data = dt(&root.join("soc/display-subsystem@ae00000/dsi@ae94000/panel@0/compatible"))?;
    match (contains(&data, b"xiaomi,o82-36-02-0a")?, contains(&data, b"xiaomi,o82-42-02-0b")?) {
        (true, false) => Ok(Panel::O82_36),
        (false, true) => Ok(Panel::O82_42),
        _ => Err(io::Error::other("One exact fitted O82 supplier is required")),
    }
}

fn acquire(panel: Panel) -> io::Result<Vec<u8>> {
    let directory = Path::new("/usr/lib/firmware/qcom/uke/display");
    let name = match panel {
        Panel::O82_36 => c"o82-36.json",
        Panel::O82_42 => c"o82-42.json",
    };
    let path = directory.join(name.to_str().expect("ASCII filename"));
    let data = match fs::symlink_metadata(path) {
        Ok(_) => {
            let source = Directory::open(directory, false)?.file(name, libc::O_RDONLY)?;
            bounded_read(&source, INPUT_LIMIT as u64)?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let command = format!("cat /etc/display/qdcm_calib_data_{}.json", panel.name());
            read_fitted_odm(&command, INPUT_LIMIT)?
        }
        Err(error) => return Err(error),
    };
    let hash = sha256(&data).map_err(io::Error::other)?;
    require(hash == panel.input_hash(), "Unreviewed stock O82 profile")?;
    Ok(data)
}

fn publish(target: &Directory, filename: &CStr, bytes: &[u8]) -> io::Result<()> {
    let matches = |file: File| -> io::Result<()> {
        let mode = file.metadata()?.mode();
        require(mode & 0o7777 == 0o600 && bounded_read(&file, bytes.len() as u64)? == bytes,
            "Existing private profile differs or has unsafe permissions")
    };
    if let Some(existing) = target.optional_file(filename, libc::O_RDONLY)? {
        return matches(existing);
    }
    let raw = unsafe { libc::openat(target.raw_fd(), c".".as_ptr(),
        libc::O_TMPFILE | libc::O_RDWR | libc::O_CLOEXEC, 0o600 as libc::mode_t) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut pending = unsafe { File::from_raw_fd(raw) };
    pending.set_permissions(Permissions::from_mode(0o600))?;
    pending.write_all(bytes)?;
    pending.sync_all()?;
    pending.seek(SeekFrom::Start(0))?;
    require(bounded_read(&pending, bytes.len() as u64)? == bytes, "Private profile staging readback differs")?;
    let descriptor = CString::new(format!("/proc/self/fd/{}", pending.as_raw_fd())).map_err(io::Error::other)?;
    if unsafe { libc::linkat(libc::AT_FDCWD, descriptor.as_ptr(), target.raw_fd(),
        filename.as_ptr(), libc::AT_SYMLINK_FOLLOW) } != 0
    {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists {
            return Err(error);
        }
    }
    target.sync()?;
    matches(target.file(filename, libc::O_RDONLY)?)
}

pub(super) fn prepare(release: &str) -> io::Result<()> {
    let running = running_release().map_err(io::Error::other)?;
    release_name(release, &running)?;
    let panel = board_panel()?;
    Directory::open(&Path::new("/usr/lib/modules").join(release), false)?;
    let metadata = Directory::open(&Path::new("/usr/share/senemos/uke").join(release), false)?;
    let composition = metadata.file(c"source-composition.json", libc::O_RDONLY)?;
    let composition = bounded_read(&composition, INPUT_LIMIT as u64)?;
    let composition = profile::parse(&composition).map_err(io::Error::other)?;
    candidate(&composition, release)?;
    let data = acquire(panel)?;
    let doc = profile::parse(&data).map_err(io::Error::other)?;
    let original = Object::parse(&data).map_err(io::Error::other)?;
    let compiled = bundle::presets(&doc, &original, panel, panel.name()).map_err(io::Error::other)?;
    let target = Path::new("/usr/lib/firmware").join(release).join("qcom/sm7675/uke");
    let filename = match panel {
        Panel::O82_36 => c"o82-36-color-v5.bin",
        Panel::O82_42 => c"o82-42-color-v5.bin",
    };
    publish(&Directory::open(&target, true)?, filename, &compiled)?;
    println!("Prepared private fitted-panel v5 data for {release}; stock stayed read-only and initial selection is unchanged");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_candidate_withheld_advertising_and_full_source_requirements() {
        let target = "7.3.6-49-unstable";
        let mut document = serde_json::json!({
            "kernel_release": target,
            "package_family": "senemos-uke-linux-kernel-mainline-unstable",
            "o82_color_initial_preset": "",
            "o82_memory_layer": 1,
            "o82_private_color_bundle_version": 5,
            "o82_lutbus_max_bytes": 41488,
            "o82_memory_software_support": true,
            "o82_memory_protection_software_support": true,
            "o82_explicit_neutral_memory": true,
            "o82_color_dma_enabled": false,
            "native_hdr_advertised": false
        });
        assert!(candidate(&document, target).is_ok());
        assert!(release_name(target, "7.3.6-48-unstable").is_ok());
        assert!(release_name("7.4.11-senemos", "7.3.6-48-unstable").is_ok());
        assert!(release_name("7.3.6-049-unstable", "").is_err());
        assert!(release_name(target, target).is_err());
        assert!(contains(b"xiaomi,uke\0qcom,sm7675\0", b"qcom,sm7675").unwrap());
        assert!(contains(b"xiaomi,uke", b"xiaomi,uke").is_err());
        document["source_check_view_only"] = serde_json::json!(true);
        assert!(candidate(&document, target).is_err());
        document["source_check_view_only"] = serde_json::json!(false);
        document["native_hdr_advertised"] = serde_json::json!(true);
        assert!(candidate(&document, target).is_err());
    }
}
