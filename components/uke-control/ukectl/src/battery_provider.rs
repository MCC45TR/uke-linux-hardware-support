// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};

pub(crate) fn verified_provider(supply: &Path, sysfs: &Path) -> Option<PathBuf> {
    let expected = sysfs.join("bus/auxiliary/drivers/qcom_battmgr.pmic_glink_power_supply").canonicalize().ok()?;
    let device = supply.join("device").canonicalize().ok()?;
    for node in device.ancestors().take(5).filter(|node| node.parent().is_some()) {
        if node.join("driver").canonicalize().is_ok_and(|driver| driver == expected) {
            return Some(node.to_path_buf());
        }
    }
    None
}
