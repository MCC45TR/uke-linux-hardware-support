// SPDX-License-Identifier: MIT
// The opt-in, link-local USB recovery profile.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::sysfs::Sysfs;

use super::admission::{self, Provider};
use super::contract::{
    FIREWALL_RULE, Profile, RECOVERY_MAC, RECOVERY_POLICY, RECOVERY_UUID, RECOVERY_ZONE,
    firewall_view, iface, network_profile, state_line,
};
use super::gadget::{Gadget, content};
use super::tool;

const FIREWALL_OVERRIDE: &str = "/etc/firewalld/zones/uke-recovery.xml";
const CONNECTION_FIELDS: &str = "connection.zone,connection.autoconnect,802-3-ethernet.mac-address,ipv4.method,ipv4.addresses,ipv4.never-default,ipv4.gateway,ipv6.method";
const UNIT: &str = "uke-usb-recovery.service";

fn require(condition: bool, message: &'static str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| message.into())
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn policy(path: &Path, requested: &str) -> bool {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path);
    let Ok(file) = file else { return false };
    if !file.metadata().is_ok_and(|file| file.is_file() && file.uid() == 0
        && file.mode() & 0o7777 == 0o600 && file.nlink() == 1)
    {
        return false;
    }
    let mut content = String::new();
    file.take(64).read_to_string(&mut content).is_ok() && state_line(&content) == requested
}

fn saved_network() -> Result<(), String> {
    let fields = tool::output("nmcli", ["--wait", "3", "--escape", "no", "-g", CONNECTION_FIELDS,
        "connection", "show", "uuid", RECOVERY_UUID], 4, 4096)?;
    require(network_profile(&fields), "configured USB recovery connection differs")
}

fn firewall() -> Result<(), String> {
    require(!exists(Path::new(FIREWALL_OVERRIDE)), "custom USB recovery firewall zone requires review")?;
    tool::run("firewall-cmd", &["--quiet", "--zone=uke-recovery", "--query-rich-rule", FIREWALL_RULE], 4)
}

fn reload_firewall() -> Result<(), String> {
    require(!exists(Path::new(FIREWALL_OVERRIDE)), "custom USB recovery firewall zone requires review")?;
    let zones = tool::output("firewall-cmd", ["--get-zones"], 4, 4096)?;
    require(!zones.split_ascii_whitespace().any(|zone| zone == RECOVERY_ZONE), "existing USB recovery firewall zone differs")?;
    for (kind, excluded) in [("--list-all-zones", RECOVERY_ZONE), ("--list-all-policies", "")] {
        let live = tool::output("firewall-cmd", [kind], 4, 65_536)?;
        let saved = tool::output("firewall-cmd", ["--permanent", kind], 4, 65_536)?;
        require(firewall_view(&live, excluded) == firewall_view(&saved, excluded), "runtime-only firewall configuration must be preserved")?;
    }
    for option in ["--get-all-rules", "--get-all-chains", "--get-all-passthroughs"] {
        let live = tool::output("firewall-cmd", ["--direct", option], 4, 65_536)?;
        let saved = tool::output("firewall-cmd", ["--permanent", "--direct", option], 4, 65_536)?;
        require(state_line(&live) == state_line(&saved), "runtime-only firewall rules must be preserved")?;
    }
    for command in [&["--get-ipsets"][..], &["--permanent", "--get-ipsets"][..]] {
        let saved = tool::output("firewall-cmd", command, 4, 65_536)?;
        require(state_line(&saved).is_empty(), "existing firewall ipsets must be preserved")?;
    }
    tool::run("firewall-cmd", &["--check-config"], 6)?;
    tool::run("firewall-cmd", &["--reload"], 10)?;
    firewall()
}

pub(super) struct Recovery<'a> {
    pub(super) sysfs: &'a Sysfs,
    pub(super) gadget: &'a Gadget,
}

impl Recovery<'_> {
    pub(super) fn ready(&self) -> Result<Provider, String> {
        require(policy(Path::new(RECOVERY_POLICY), "enabled"), "USB recovery policy is disabled or invalid")?;
        require(admission::full_typec(self.sysfs), "USB recovery requires the full Type-C profile")?;
        let provider = admission::ready(self.sysfs, true, tool::boot_status).map_err(|error| error.name())?;
        require(!Path::new("/sys/module/g_serial").is_dir(), "Legacy serial owns the port")?;
        saved_network()?;
        firewall()?;
        Ok(provider)
    }

    fn adopt(&self) -> Result<(), String> {
        if !self.gadget.exists() || self.gadget.profile() != Some(Profile::RecoveryEcm) {
            return Ok(());
        }
        self.gadget.validate_owned()?;
        let Ok(provider) = self.ready() else { return Ok(()) };
        if content(&self.gadget.node.join("UDC"))? != provider.udc {
            return Ok(());
        }
        let ecm = self.gadget.node.join("functions/ecm.usb0");
        require(self.gadget.link_is("ecm.usb0") && content(&ecm.join("dev_addr"))? == RECOVERY_MAC,
            "unexpected USB recovery function")?;
        let interface = content(&ecm.join("ifname"))?;
        require(iface(&interface), "invalid USB recovery interface name")?;
        let net = self.sysfs.root().join("sys/class/net").join(&interface);
        let address = self.sysfs.attribute(&net.join("address"))?;
        require(address.as_deref() == Some(RECOVERY_MAC), "USB recovery interface identity differs")?;
        let sysfs_path = format!("--path={}", net.display());
        let properties = tool::output("udevadm", ["info", "--query=property", &sysfs_path], 4, 4096)?;
        for expected in ["DEVTYPE=gadget", "ID_NET_DRIVER=g_ether", "NM_UNMANAGED=0"] {
            require(properties.split_terminator('\n').any(|property| property == expected), "USB recovery udev properties differ")?;
        }
        let reason = tool::output("nmcli", ["--wait", "3", "--escape", "no", "-g", "GENERAL.REASON",
            "device", "show", &interface], 4, 4096)?;
        let reason = state_line(&reason);
        if reason.starts_with("77 (") && reason.ends_with(')') {
            tool::run("nmcli", &["--wait", "3", "device", "set", &interface, "managed", "yes"], 4)?;
        }
        let state = tool::output("nmcli", ["--wait", "3", "--escape", "no", "-g",
            "GENERAL.NM-MANAGED,GENERAL.AUTOCONNECT,GENERAL.STATE", "device", "show", &interface], 4, 4096)?;
        let state = state_line(&state);
        if (state.starts_with("yes\nyes\n20 (") || state.starts_with("yes\nyes\n30 (")) && state.ends_with(')') {
            tool::run("nmcli", &["--wait", "6", "connection", "up", "uuid", RECOVERY_UUID, "ifname", &interface], 7)?;
        }
        Ok(())
    }

    pub(super) fn refresh(&self) -> Result<(), String> {
        if !policy(Path::new(RECOVERY_POLICY), "enabled") {
            return Ok(());
        }
        tool::run("udevadm", &["control", "--reload-rules"], 4)?;
        let address = format!("--attr-match=address={RECOVERY_MAC}");
        tool::run("udevadm", &["trigger", "--action=change", "--settle", "--subsystem-match=net",
            "--property-match=DEVTYPE=gadget", &address], 7)?;
        tool::run("nmcli", &["--wait", "3", "general", "reload", "conf"], 4)?;
        self.adopt()?;
        tool::run("systemctl", &["--no-block", "reload-or-restart", UNIT], 5)
    }

    pub(super) fn enable(&self) -> Result<(), String> {
        require(admission::full_typec(self.sysfs) && tool::boot_status(&["--identity"]),
            "USB recovery requires an admitted Type-C boot")?;
        require(!self.gadget.state.join("usb-gadget-inhibit").exists(), "USB transition is inhibited")?;
        let marker = Path::new(RECOVERY_POLICY);
        if exists(marker) {
            require(policy(marker, "enabled"), "USB recovery policy ownership or contents are invalid")?;
        }
        tool::run("nmcli", &["--wait", "5", "connection", "reload"], 6)?;
        if firewall().is_err() && reload_firewall().is_err() {
            return Err("USB recovery firewall activation refused; current rules were preserved".into());
        }
        saved_network()?;
        firewall()?;
        if !marker.exists() {
            let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
                .custom_flags(libc::O_NOFOLLOW).open(marker).map_err(|error| error.to_string())?;
            file.write_all(b"enabled\n").map_err(|error| error.to_string())?;
        }
        self.refresh()
    }

    pub(super) fn disable(&self) -> Result<(), String> {
        let marker = Path::new(RECOVERY_POLICY);
        let remove = policy(marker, "enabled");
        if exists(marker) && !remove && !policy(marker, "disabled") {
            return Err("USB recovery policy ownership or contents are invalid".into());
        }
        self.gadget.stop_if(Profile::RecoveryEcm)?;
        if remove {
            fs::remove_file(marker).map_err(|error| error.to_string())?;
        }
        if Path::new("/run/systemd/system").is_dir() {
            let property = |name: &str| {
                tool::output("systemctl", ["show", "--property", name, "--value", UNIT], 5, 4096)
                    .map(|value| state_line(&value).to_owned())
            };
            if property("Result")? == "signal" && property("ExecMainCode")? == "1" && property("ExecMainStatus")? == "0" {
                tool::run("systemctl", &["reset-failed", UNIT], 5)?;
            }
        }
        Ok(())
    }
}
