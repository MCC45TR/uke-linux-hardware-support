// SPDX-License-Identifier: MIT

use super::{administratively_down, external_usb, rtl8153};
use crate::{boot, media_signals::Signals, pm_qos::lease_timer, state, sysfs::{DriverControl, Sysfs}};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const POWER_FIELDS: &[&str] = &[
    "power/runtime_status", "power/runtime_active_time", "power/runtime_suspended_time",
    "power/autosuspend_delay_ms",
];

pub(super) fn port_lock(device: &Path) -> Result<File, String> {
    let port = device.file_name().and_then(|name| name.to_str())
        .filter(|name| super::name_allowed(name)).ok_or("Invalid USB port")?;
    state::named_lock(Path::new("/run/uke-runtime-pm"), port, false)
}

#[derive(PartialEq, Eq)]
struct Attachment {
    usb: PathBuf,
    devnum: String,
    ifindex: String,
    inode: u64,
}

fn attachment(sysfs: &Sysfs, name: &str) -> Result<Attachment, String> {
    let net = rtl8153(sysfs, name)?;
    administratively_down(sysfs, &net)?;
    let iface = sysfs.resolve(&net.join("device")).ok_or("USB_NETWORK_DEVICE_MISSING")?;
    let usb = iface.parent().ok_or("USB_NETWORK_DEVICE_MISSING")?;
    let port = usb.file_name().and_then(|name| name.to_str()).ok_or("Invalid USB port")?;
    if external_usb(sysfs, port)? != usb
        || sysfs.attribute(&usb.join("bcdDevice"))?.as_deref() != Some("31fd")
        || sysfs.attribute(&usb.join("authorized"))?.as_deref() != Some("1")
        || sysfs.attribute(&usb.join("bNumInterfaces"))?.as_deref().map(str::trim) != Some("1")
        || sysfs.attribute(&iface.join("bInterfaceNumber"))?.as_deref() != Some("00")
    {
        return Err("The reviewed single-interface RTL8153 revision is required".into());
    }
    let delay = sysfs.attribute(&usb.join("power/autosuspend_delay_ms"))?
        .and_then(|value| value.parse::<u32>().ok());
    let runtime = sysfs.attribute(&usb.join("power/runtime_status"))?;
    if delay.is_none() || !matches!(runtime.as_deref(), Some("active" | "suspended" | "resuming" | "suspending")) {
        return Err("The driver does not expose an enabled autosuspend delay and runtime state".into());
    }
    Ok(Attachment {
        usb: usb.to_owned(),
        devnum: sysfs.attribute(&usb.join("devnum"))?.ok_or("USB_ADDRESS_UNAVAILABLE")?,
        ifindex: sysfs.attribute(&net.join("ifindex"))?.ok_or("NETWORK_INDEX_UNAVAILABLE")?,
        inode: fs::metadata(usb).map_err(|_| "USB_DEVICE_CHANGED")?.ino(),
    })
}

struct Lease {
    control: DriverControl,
    path: PathBuf,
    changed: bool,
}

impl Lease {
    fn start(&mut self) -> Result<bool, String> {
        if !self.control.matches(&self.path) {
            return Err("USB_DEVICE_CHANGED".into());
        }
        match self.control.read()?.as_str() {
            "auto" => Ok(false),
            "on" => {
                self.changed = true;
                self.control.write("auto")?;
                Ok(true)
            }
            _ => Err("Unexpected USB power policy".into()),
        }
    }

    fn restore(&mut self) -> Result<&'static str, String> {
        if !self.changed {
            return Ok("already_automatic");
        }
        if !self.control.matches(&self.path) {
            self.changed = false;
            return Ok("original_attachment_unavailable");
        }
        match self.control.read()?.as_str() {
            "auto" => self.control.write("on")?,
            "on" => (),
            _ => return Err("USB power policy changed during the lease".into()),
        }
        self.changed = false;
        Ok("original_policy_restored")
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.restore().is_err() {
            eprintln!("Could not restore the RTL8153 runtime power policy");
        }
    }
}

fn network_events() -> io::Result<OwnedFd> {
    let fd = unsafe {
        libc::socket(libc::AF_NETLINK, libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            libc::NETLINK_ROUTE)
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups = libc::RTMGRP_LINK as u32;
    if unsafe {
        libc::bind(fd.as_raw_fd(), std::ptr::from_ref(&address).cast(),
            std::mem::size_of::<libc::sockaddr_nl>() as libc::socklen_t)
    } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(fd)
}

fn wait(sysfs: &Sysfs, name: &str, original: &Attachment, events: &OwnedFd,
        timer: &OwnedFd, signals: &Signals) -> &'static str {
    let mut descriptors = [signals.fd.as_raw_fd(), timer.as_raw_fd(), events.as_raw_fd()]
        .map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
    let mut message = [0_u8; 8192];
    loop {
        if unsafe { libc::poll(descriptors.as_mut_ptr(), descriptors.len() as libc::nfds_t, -1) } < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted { continue; }
            return "monitor_error";
        }
        if descriptors[0].revents & libc::POLLIN != 0 { return "signal"; }
        if descriptors[1].revents & libc::POLLIN != 0 { return "deadline"; }
        if descriptors.iter().any(|poll| poll.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0) {
            return "monitor_error";
        }
        if descriptors[2].revents & libc::POLLIN != 0 {
            if unsafe { libc::recv(events.as_raw_fd(), message.as_mut_ptr().cast(), message.len(), 0) } < 0 {
                return "monitor_error";
            }
            if attachment(sysfs, name).as_ref().ok() != Some(original) {
                return "interface_changed";
            }
        }
    }
}

pub fn ethernet_autosuspend(name: &str, seconds: u32) -> Result<Value, String> {
    if !(1..=60).contains(&seconds) {
        return Err("Choose an Ethernet autosuspend lease of 1 to 60 seconds".into());
    }
    state::require_root()?;
    boot::require_board()?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let events = network_events().map_err(|error| format!("Cannot watch Ethernet link changes: {error}"))?;
    let signals = Signals::new()?;
    let original = attachment(&sysfs, name)?;
    let _lock = port_lock(&original.usb)?;
    let path = original.usb.join("power/control");
    let mut lease = Lease { control: DriverControl::open(&path)?, path, changed: false };
    let before = sysfs.object(&original.usb, POWER_FIELDS)?;
    if attachment(&sysfs, name)? != original || signals.requested() {
        return Err("The Ethernet autosuspend request was interrupted or the interface changed".into());
    }
    let timer = lease_timer(seconds * 1000).map_err(|error| error.to_string())?;
    let release = if lease.start()? {
        wait(&sysfs, name, &original, &events, &timer, &signals)
    } else { "already_automatic" };
    let observation = if lease.control.matches(&lease.path) {
        sysfs.object(&original.usb, POWER_FIELDS).ok()
            .filter(|_| lease.control.matches(&lease.path))
    } else { None };
    let restoration = lease.restore()?;
    Ok(json!({
        "schema": "org.uke.control.ethernet.runtime-pm.v1",
        "interface": name,
        "maximum_seconds": seconds,
        "release_reason": release,
        "restoration": restoration,
        "before": before,
        "end_of_lease": observation,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn admits_only_the_reviewed_idle_single_interface_attachment() {
        let root = std::env::temp_dir().join(format!("uke-rtl-runtime-pm-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _fixture = Fixture(root.clone());
        let controller = root.join("sys/devices/platform/a600000.ssusb");
        let usb = controller.join("usb2/2-1");
        let iface = usb.join("2-1:1.0");
        let net = iface.join("net/eth0");
        let controller_driver = root.join("sys/bus/platform/drivers/dwc3-qcom");
        let nic_driver = root.join("sys/bus/usb/drivers/r8152");
        for path in [net.as_path(), &controller_driver, &nic_driver, &usb.join("power"),
            &root.join("sys/class/net"), &root.join("sys/bus/usb/devices")]
        {
            fs::create_dir_all(path).unwrap();
        }
        symlink(&controller_driver, controller.join("driver")).unwrap();
        symlink(&nic_driver, iface.join("driver")).unwrap();
        symlink(&iface, net.join("device")).unwrap();
        symlink(&net, root.join("sys/class/net/eth0")).unwrap();
        symlink(&usb, root.join("sys/bus/usb/devices/2-1")).unwrap();
        for (dir, attr, value) in [
            (&usb, "idVendor", "0bda"), (&usb, "idProduct", "8153"),
            (&usb, "devpath", "1"), (&usb, "devnum", "32"), (&usb, "authorized", "1"),
            (&usb, "bcdDevice", "31fd"), (&usb, "bNumInterfaces", " 1"),
            (&usb, "power/runtime_status", "active"), (&usb, "power/autosuspend_delay_ms", "2000"),
            (&iface, "bInterfaceNumber", "00"), (&net, "flags", "0x1000"), (&net, "ifindex", "25"),
        ] {
            fs::write(dir.join(attr), format!("{value}\n")).unwrap();
        }
        let sysfs = Sysfs::new(&root).unwrap();
        let original = attachment(&sysfs, "eth0").unwrap();
        for (dir, attr, wrong, right) in [
            (&net, "flags", "0x1001", "0x1000"), (&usb, "bNumInterfaces", " 2", " 1"),
            (&usb, "bcdDevice", "3000", "31fd"), (&usb, "authorized", "0", "1"),
            (&usb, "power/autosuspend_delay_ms", "-1", "2000"),
        ] {
            fs::write(dir.join(attr), format!("{wrong}\n")).unwrap();
            assert!(attachment(&sysfs, "eth0").is_err(), "accepted {attr}={wrong}");
            fs::write(dir.join(attr), format!("{right}\n")).unwrap();
        }
        fs::write(usb.join("devnum"), "33\n").unwrap();
        assert!(attachment(&sysfs, "eth0").unwrap() != original);
        assert!(attachment(&sysfs, "../eth0").is_err());
    }
}
