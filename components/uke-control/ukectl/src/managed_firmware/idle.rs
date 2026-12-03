// SPDX-License-Identifier: MIT
// Preserve the running-kernel consumer checks in Uke's idle-current.hpp.

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use super::storage::{present, require};

pub(super) fn sysfile(path: &Path, maximum: usize) -> io::Result<Vec<u8>> {
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    let status = unsafe { libc::fstatfs(file.as_raw_fd(), stat.as_mut_ptr()) };
    require(status == 0 && unsafe { stat.assume_init() }.f_type == libc::SYSFS_MAGIC as libc::c_long, "Kernel-owned sysfs descriptor required")?;
    let mut bytes = vec![0; maximum];
    let count = file.read(&mut bytes).map_err(|_| io::Error::other("Unexpected sysfs identity length"))?;
    require(count > 0 && count < maximum, "Unexpected sysfs identity length")?;
    bytes.truncate(count);
    Ok(bytes)
}

pub(super) fn require_idle(sys: &Path, dev: &Path, read: impl Fn(&Path) -> io::Result<Vec<u8>>) -> io::Result<()> {
    let cdsp_node = sys.join("firmware/devicetree/base/soc/remoteproc-cdsp@32300000");
    let pogo_node = sys.join("firmware/devicetree/base/soc/qcom,qupv3_0_geni_se@ac0000/i2c@a8c000/nanosic@4c");
    let expected_driver = sys.join("bus/platform/drivers/qcom_cliffs_cdsp_pas");
    let mut cdsp = false;
    for entry in fs::read_dir(sys.join("class/remoteproc"))? {
        let path = entry?.path();
        if !path.join("device/of_node").canonicalize().is_ok_and(|node| node == cdsp_node) { continue; }
        require(!cdsp, "Duplicate CDSP consumer identity")?;
        cdsp = true;
        require(path.join("device/driver").canonicalize()? == expected_driver, "Unexpected CDSP driver")?;
        require(read(&path.join("state"))? == b"offline\n", "CDSP must be offline before additive firmware preparation")?;
    }
    require(cdsp, "The exact offline native CDSP consumer is required")?;
    let mut pogo = false;
    for entry in fs::read_dir(sys.join("bus/i2c/devices"))? {
        let path = entry?.path();
        if !path.join("of_node").canonicalize().is_ok_and(|node| node == pogo_node) { continue; }
        require(!pogo, "Duplicate pogo consumer identity")?;
        pogo = true;
        require(!present(&path.join("driver"))?, "Pogo must be unbound before additive firmware preparation")?;
    }
    require(pogo, "The exact unbound Uke pogo consumer is required")?;
    require(!present(&dev.join("fastrpc-cdsp"))? && !present(&dev.join("fastrpc-cdsp-secure"))?,
        "An active FastRPC CDSP endpoint prevents current-kernel preparation")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    #[test]
    fn requires_exact_offline_cdsp_and_unbound_pogo_without_a_fastrpc_endpoint() {
        struct Scratch(PathBuf);
        impl Drop for Scratch { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let mut template = *b"/tmp/uke-firmware-idle.XXXXXX\0";
        assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
        let root = Scratch(CStr::from_bytes_with_nul(&template).unwrap().to_str().unwrap().into());
        let sys = root.0.join("sys");
        let dev = root.0.join("dev");
        let cdsp = sys.join("class/remoteproc/remoteproc0/device");
        let pogo = sys.join("bus/i2c/devices/0-004c");
        let cdsp_node = sys.join("firmware/devicetree/base/soc/remoteproc-cdsp@32300000");
        let pogo_node = sys.join("firmware/devicetree/base/soc/qcom,qupv3_0_geni_se@ac0000/i2c@a8c000/nanosic@4c");
        let driver = sys.join("bus/platform/drivers/qcom_cliffs_cdsp_pas");
        for dir in [&dev, &cdsp, &pogo, &cdsp_node, &pogo_node, &driver] { fs::create_dir_all(dir).unwrap(); }
        symlink(&cdsp_node, cdsp.join("of_node")).unwrap();
        symlink(&driver, cdsp.join("driver")).unwrap();
        symlink(&pogo_node, pogo.join("of_node")).unwrap();
        let inactive = |_: &Path| Ok(b"offline\n".to_vec());
        assert!(require_idle(&sys, &dev, inactive).is_ok());
        assert!(require_idle(&sys, &dev, |_| Ok(b"running\n".to_vec())).is_err());
        let endpoint = dev.join("fastrpc-cdsp-secure");
        fs::write(&endpoint, []).unwrap();
        assert!(require_idle(&sys, &dev, inactive).is_err());
        fs::remove_file(endpoint).unwrap();
        symlink(&driver, pogo.join("driver")).unwrap();
        assert!(require_idle(&sys, &dev, inactive).is_err());
    }
}
