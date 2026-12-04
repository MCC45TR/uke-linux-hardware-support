// SPDX-License-Identifier: MIT
// Read-only provider and Type-C attachment admission for the USB gadget.

use std::fs;
use std::path::{Path, PathBuf};

use crate::sysfs::Sysfs;

use super::contract::{attached_device, name, port, state_line};

#[derive(Debug)]
pub(super) struct Provider {
    pub(super) udc: String,
    controller: PathBuf,
    mode: String,
    complete: bool,
}

impl Provider {
    pub(super) fn same_controller(&self, other: &Self) -> bool {
        self.udc == other.udc && self.controller == other.controller
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Refusal {
    PolicyDisabled,
    DebugUnauthorized,
    UdcUnavailable,
    ProfileMismatch,
    DataRoleUnverified,
    NoPartner,
    AttachmentUnverified,
    AmbiguousPort,
}

impl Refusal {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::PolicyDisabled => "POLICY_DISABLED",
            Self::DebugUnauthorized => "DEBUG_NOT_AUTHORIZED",
            Self::UdcUnavailable => "UDC_UNAVAILABLE",
            Self::ProfileMismatch => "PROFILE_PROVIDER_MISMATCH",
            Self::DataRoleUnverified => "DATA_ROLE_UNVERIFIED",
            Self::NoPartner => "NO_PC_PARTNER",
            Self::AttachmentUnverified => "PC_ATTACHMENT_UNVERIFIED",
            Self::AmbiguousPort => "PORT_ASSOCIATION_AMBIGUOUS",
        }
    }
}

pub(super) fn full_typec(sysfs: &Sysfs) -> bool {
    let path = sysfs.root().join("sys/firmware/devicetree/base/chosen/senemos,usb-profile");
    sysfs.attribute(&path).is_ok_and(|value| value.as_deref() == Some("typec-v1"))
}

pub(super) fn provider(sysfs: &Sysfs) -> Result<Provider, Refusal> {
    let root = sysfs.root();
    let entries = sysfs.entries(&root.join("sys/class/udc")).map_err(|_| Refusal::UdcUnavailable)?;
    let [entry] = entries.as_slice() else { return Err(Refusal::UdcUnavailable) };
    let udc = name(entry).ok_or(Refusal::UdcUnavailable)?;
    let resolved = sysfs.resolve(entry).ok_or(Refusal::UdcUnavailable)?;
    let devices = root.join("sys/devices");
    for controller in resolved.ancestors().take_while(|path| *path != devices && path.starts_with(&devices)) {
        let path = controller.join("of_node/compatible");
        let Some(bytes) = sysfs.attribute_bytes(&path).map_err(|_| Refusal::UdcUnavailable)? else { continue };
        let firmware_name = |id: &[u8]| bytes.split(|&byte| byte == 0).any(|name| name == id);
        let complete = firmware_name(b"qcom,sm7675-dwc3-typec");
        if complete || firmware_name(b"qcom,sm7675-dwc3") {
            let mode = sysfs.attribute(&controller.join("of_node/dr_mode")).map_err(|_| Refusal::UdcUnavailable)?
                .ok_or(Refusal::UdcUnavailable)?;
            return Ok(Provider { udc: udc.to_owned(), controller: controller.to_owned(), mode, complete });
        }
    }
    Err(Refusal::UdcUnavailable)
}

fn sharing(sysfs: &Sysfs) -> PathBuf {
    sysfs.root().join("etc/senemos/usb-sharing")
}

fn is_policy(path: &Path, expected: &str) -> bool {
    fs::read_to_string(path).is_ok_and(|text| state_line(&text) == expected)
}

fn debug_authorized(sysfs: &Sysfs, manual: bool, boot_status: impl FnOnce(&[&str]) -> bool) -> bool {
    let root = sysfs.root();
    if root.join("run/senemos-uke/usb-gadget-inhibit").exists() {
        return false;
    }
    if full_typec(sysfs) {
        (manual || is_policy(&sharing(sysfs), "auto-debug")) && boot_status(&["--identity"])
    } else {
        let cmdline = fs::read_to_string(root.join("proc/cmdline")).unwrap_or_default();
        cmdline.split(' ').any(|token| state_line(token) == "senemos.debug=cdc-acm")
            && boot_status(&["--cdc", "--wait", "15"])
    }
}

pub(super) fn legacy(sysfs: &Sysfs, boot_status: impl FnOnce(&[&str]) -> bool) -> Result<Provider, Refusal> {
    if !debug_authorized(sysfs, false, boot_status) {
        return Err(Refusal::DebugUnauthorized);
    }
    let path = sharing(sysfs);
    if path.exists() && !is_policy(&path, "legacy-debug") {
        return Err(Refusal::PolicyDisabled);
    }
    let provider = provider(sysfs)?;
    if provider.mode != "peripheral" {
        return Err(Refusal::ProfileMismatch);
    }
    Ok(provider)
}

fn assigned_role(sysfs: &Sysfs, controller: &Path) -> Result<(), Refusal> {
    let class = sysfs.root().join("sys/class/usb_role");
    let class = sysfs.entries(&class).map_err(|_| Refusal::DataRoleUnverified)?;
    let suffix = format!("{}:", controller.to_string_lossy());
    let mut matches = 0;
    for item in class {
        let Some(resolved) = sysfs.resolve(&item) else { continue };
        if !(resolved.parent().is_some_and(|path| path.starts_with(controller))
            || resolved.to_string_lossy().starts_with(&suffix))
        {
            continue;
        }
        let role = sysfs.attribute(&item.join("role")).map_err(|_| Refusal::DataRoleUnverified)?;
        if role.as_deref() != Some("device") {
            return Err(Refusal::DataRoleUnverified);
        }
        matches += 1;
    }
    if matches == 1 { Ok(()) } else { Err(Refusal::DataRoleUnverified) }
}

pub(super) fn ready(sysfs: &Sysfs, manual: bool, boot_status: impl FnOnce(&[&str]) -> bool) -> Result<Provider, Refusal> {
    if !manual && !is_policy(&sharing(sysfs), "auto-debug") {
        return Err(Refusal::PolicyDisabled);
    }
    if !debug_authorized(sysfs, manual, boot_status) {
        return Err(Refusal::DebugUnauthorized);
    }
    attached(sysfs)
}

pub(super) fn native_device_ready(sysfs: &Sysfs) -> Result<Provider, Refusal> {
    let path = sysfs.root().join("sys/firmware/devicetree/base/compatible");
    let compatible = sysfs.attribute_bytes(&path).map_err(|_| Refusal::ProfileMismatch)?
        .ok_or(Refusal::ProfileMismatch)?;
    if !compatible.split(|byte| *byte == 0).any(|id| id == b"xiaomi,uke") || !full_typec(sysfs) {
        return Err(Refusal::ProfileMismatch);
    }
    attached(sysfs)
}

fn attached(sysfs: &Sysfs) -> Result<Provider, Refusal> {
    let provider = provider(sysfs)?;
    if full_typec(sysfs) && (!provider.complete || provider.mode != "otg") {
        return Err(Refusal::ProfileMismatch);
    }
    if !matches!(provider.mode.as_str(), "peripheral" | "otg") {
        return Err(Refusal::DataRoleUnverified);
    }
    assigned_role(sysfs, &provider.controller)?;
    let mut ports = sysfs.entries(&sysfs.root().join("sys/class/typec")).map_err(|_| Refusal::AmbiguousPort)?;
    ports.retain(|path| name(path).is_some_and(port) && path.is_dir());
    let port = match ports.as_slice() {
        [port] => port,
        [] => return Err(Refusal::AttachmentUnverified),
        _ => return Err(Refusal::AmbiguousPort),
    };
    let partner = port.with_file_name(format!("{}-partner", name(port).ok_or(Refusal::AmbiguousPort)?));
    let attached = partner.is_dir() && sysfs.resolve(&partner).is_some()
        && sysfs.attribute(&port.join("data_role")).is_ok_and(|value| value.as_deref().is_some_and(attached_device));
    if !attached {
        return Err(Refusal::NoPartner);
    }
    Ok(provider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::os::unix::ffi::OsStringExt;
            let mut template = std::env::temp_dir().join("uke-usb-graph.XXXXXXXX").into_os_string().into_vec();
            template.push(0);
            assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
            template.pop();
            Self(PathBuf::from(std::ffi::OsString::from_vec(template)))
        }

        fn file(&self, name: &str, contents: impl AsRef<[u8]>) {
            let name = self.0.join(name);
            fs::create_dir_all(name.parent().unwrap()).unwrap();
            fs::write(name, contents).unwrap();
        }

        fn link(&self, source: &str, target: &str) {
            let target = self.0.join(target);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            symlink(self.0.join(source), target).unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn exact_provider_correlated_role_and_partner_are_all_required() {
        let fixture = Fixture::new();
        fixture.file("sys/firmware/devicetree/base/chosen/senemos,usb-profile", b"typec-v1\0");
        fixture.file("sys/devices/dwc3/of_node/compatible", b"qcom,sm7675-dwc3-typec\0");
        fixture.file("sys/devices/dwc3/of_node/dr_mode", b"otg\0");
        fixture.file("sys/devices/dwc3/udc/test-controller/function", "");
        fixture.file("sys/devices/dwc3/roles/role0/role", "device\n");
        fixture.file("sys/class/typec/port0/data_role", "host [device]\n");
        fixture.link("sys/devices/dwc3/udc/test-controller", "sys/class/udc/test-controller");
        fixture.link("sys/devices/dwc3/roles/role0", "sys/class/usb_role/role0");
        let sysfs = Sysfs::new(&fixture.0).unwrap();
        let identity = |args: &[&str]| args == ["--identity"];
        assert_eq!(ready(&sysfs, false, identity).unwrap_err(), Refusal::PolicyDisabled);
        assert_eq!(ready(&sysfs, true, identity).unwrap_err(), Refusal::NoPartner);
        fs::create_dir(fixture.0.join("sys/class/typec/port0-partner")).unwrap();
        assert_eq!(ready(&sysfs, true, identity).unwrap().udc, "test-controller");
        fixture.file("sys/devices/dwc3/roles/role0/role", "host\n");
        assert_eq!(ready(&sysfs, true, identity).unwrap_err(), Refusal::DataRoleUnverified);
        fixture.file("run/senemos-uke/usb-gadget-inhibit", "");
        assert_eq!(ready(&sysfs, true, |_| panic!("inhibited boot query")).unwrap_err(), Refusal::DebugUnauthorized);
    }

    #[test]
    fn legacy_serial_requires_explicit_cdc_boot_and_fixed_peripheral_provider() {
        let fixture = Fixture::new();
        fixture.file("proc/cmdline", "quiet senemos.debug=cdc-acm\n");
        fixture.file("sys/devices/dwc3/of_node/compatible", b"qcom,sm7675-dwc3\0");
        fixture.file("sys/devices/dwc3/of_node/dr_mode", b"peripheral\0");
        fixture.file("sys/devices/dwc3/udc/test-controller/function", "");
        fixture.link("sys/devices/dwc3/udc/test-controller", "sys/class/udc/test-controller");
        let sysfs = Sysfs::new(&fixture.0).unwrap();
        let identity = |args: &[&str]| args == ["--cdc", "--wait", "15"];
        assert_eq!(legacy(&sysfs, identity).unwrap().udc, "test-controller");
        fixture.file("etc/senemos/usb-sharing", "off");
        assert_eq!(legacy(&sysfs, identity).unwrap_err(), Refusal::PolicyDisabled);
        fixture.file("etc/senemos/usb-sharing", "legacy-debug\n");
        fixture.file("sys/devices/dwc3/of_node/dr_mode", b"otg\0");
        assert_eq!(legacy(&sysfs, identity).unwrap_err(), Refusal::ProfileMismatch);
    }
}
