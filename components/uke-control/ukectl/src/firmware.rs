// SPDX-License-Identifier: MIT

use crate::sysfs::Sysfs;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

pub fn snapshot(root: &Path) -> Result<Value, String> {
    let tree = Sysfs::new(root)?;
    let started = super::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000_000;
    let instances = tree.objects(
        "sys/bus/platform/drivers/arm-scmi",
        &["protocol_version", "firmware_version", "vendor_id", "sub_vendor_id", "implemented_protocols"],
        |path| tree.resolve(&path.join("protocol_version")).is_some(),
    )?;
    let consumers = tree.objects("sys/bus/scmi_protocol/devices", &["protocol_id"], |_| true)?;
    let processors = tree.objects(
        "sys/class/remoteproc",
        &["name", "state", "firmware", "recovery", "coredump"],
        |_| true,
    )?;
    let result = json!({
        "schema": "org.uke.control.firmware.v1",
        "live": tree.root() == Path::new("/"),
        "coherence": "sequential_sysfs_reads",
        "scmi_discovery": "probe_cached",
        "firmware_rpcs_performed": false,
        "feature_support_inferred": false,
        "scmi_instances": instances,
        "scmi_consumers": consumers,
        "remote_processors": processors,
        "started_monotonic_ms": started,
        "finished_monotonic_ms": super::monotonic_ns(libc::CLOCK_MONOTONIC)? / 1_000_000,
    });
    if result.to_string().len() > 1 << 20 {
        return Err("Firmware snapshot exceeds 1 MiB".into());
    }
    Ok(result)
}

#[repr(C)]
#[derive(Default)]
struct FastRpcCapability {
    unused: u32,
    attribute_id: u32,
    capability: u32,
    reserved: [u32; 4],
}

// FASTRPC_IOCTL_GET_DSP_INFO, _IOWR('R', 13, struct fastrpc_ioctl_capability).
const FASTRPC_GET_DSP_INFO: libc::c_ulong = 0xc01c_520d;

pub fn cdsp_probe() -> Result<Value, String> {
    // geteuid has no pointer arguments and cannot fail on Linux.
    if unsafe { libc::geteuid() } != 0 {
        return Err("CDSP FastRPC diagnostics require root".into());
    }
    let tree = Sysfs::new(Path::new("/"))?;
    let mut cdsp = None;
    for path in tree.entries(Path::new("/sys/class/remoteproc"))? {
        if tree.attribute(&path.join("name"))?.as_deref() == Some("cdsp") {
            if cdsp.replace(path).is_some() {
                return Err("Multiple CDSP remote processors".into());
            }
        }
    }
    let cdsp = cdsp.ok_or("The Uke CDSP provider is unavailable")?;
    if tree.driver(&cdsp).as_deref() != Some("qcom_cliffs_cdsp_pas")
        || tree.attribute(&cdsp.join("firmware"))?.as_deref() != Some("qcom/uke/cdsp/cdsp.mdt")
    {
        return Err("The Uke CDSP provider is unavailable".into());
    }
    if tree.attribute(&cdsp.join("state"))?.as_deref() != Some("running") {
        return Err("The Uke CDSP is offline".into());
    }
    let device = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW)
        .open("/dev/fastrpc-cdsp").map_err(|error| format!("Open CDSP FastRPC device: {error}"))?;
    const IDENTITY: &str = "The CDSP FastRPC device does not match sysfs";
    let info = device.metadata().map_err(|_| IDENTITY)?;
    let number = info.rdev();
    let number = format!("{}:{}", libc::major(number), libc::minor(number));
    if !info.file_type().is_char_device()
        || tree.attribute(Path::new("/sys/class/misc/fastrpc-cdsp/dev"))?.as_deref() != Some(number.as_str())
    {
        return Err(IDENTITY.into());
    }
    // The established diagnostic uses attribute zero on the admitted CDSP fd.
    let mut request = FastRpcCapability::default();
    let result = unsafe { libc::ioctl(device.as_raw_fd(), FASTRPC_GET_DSP_INFO, &mut request) };
    if result != 0 {
        let error = if result < 0 { io::Error::last_os_error() } else { io::Error::from_raw_os_error(libc::EIO) };
        return Err(format!("Query CDSP FastRPC capabilities: {error}"));
    }
    if request.capability != 0 || tree.attribute(&cdsp.join("state"))?.as_deref() != Some("running") {
        return Err("The CDSP capability reply or lifecycle changed".into());
    }
    Ok(json!({
        "domain": "cdsp",
        "capability_query_completed": true,
        "reply_may_be_cached": true,
        "compute_verified": false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::CString, fs, os::unix::ffi::OsStrExt, os::unix::fs::symlink};

    #[test]
    fn cached_firmware_inventory_respects_containment_and_attribute_bounds() {
        let root = std::env::temp_dir().join(format!("ukectl-firmware-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let scmi = root.join("sys/bus/platform/drivers/arm-scmi/test");
        let class = root.join("sys/class/remoteproc");
        let proc = class.join("remoteproc0");
        fs::create_dir_all(&scmi).unwrap();
        fs::create_dir_all(&proc).unwrap();
        fs::write(scmi.join("protocol_version"), b"2.0\n").unwrap();
        fs::write(proc.join("name"), b"adsp\0\n").unwrap();
        fs::write(proc.join("serial"), b"DO_NOT_COLLECT").unwrap();
        let fifo = proc.join("recovery");
        let fifo = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // Exercise the file-type refusal without opening the synthetic FIFO.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        symlink("/sys", class.join("escape")).unwrap();
        let result = snapshot(&root).unwrap();
        assert_eq!(result["live"], false);
        assert_eq!(result["firmware_rpcs_performed"], false);
        assert_eq!(result["scmi_instances"][0]["protocol_version"], "2.0");
        assert_eq!(result["remote_processors"].as_array().unwrap().len(), 1);
        assert_eq!(result["remote_processors"][0]["device_name"], "adsp");
        assert!(result["remote_processors"][0]["state"].is_null());
        assert!(result["remote_processors"][0]["recovery"].is_null());
        assert!(!result.to_string().contains("DO_NOT_COLLECT"));
        fs::write(scmi.join("implemented_protocols"), vec![b'x'; 4097]).unwrap();
        assert!(snapshot(&root).unwrap_err().contains("exceeds 4096 bytes"));
        fs::remove_dir_all(root).unwrap();
    }
}
