// SPDX-License-Identifier: MIT
// Own and reconcile the single previously supported Uke configfs gadget.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use crate::signals;
use crate::sysfs::Sysfs;
use crate::uvc_webcam;

use super::contract::{HOST_MAC, NETWORK_MAC, Profile, RECOVERY_MAC, iface, name, state_line};
use super::{pen, tool, webcam};

const CONFIGFS: &str = "/sys/kernel/config";
const CONFIGFS_MAGIC: libc::c_long = 0x6265_6570;
pub(super) const GADGET_NAME: &str = "uke_debug";
const FUNCTIONS: [(&str, &str); 5] = [
    ("acm.gs0", "usb_f_acm"),
    ("ecm.usb0", "usb_f_ecm"),
    ("ncm.usb0", "usb_f_ncm"),
    (pen::FUNCTION, "usb_f_hid"),
    (uvc_webcam::FUNCTION, "usb_f_uvc"),
];

const OWNER: &str = "usb-gadget-owner";
const PROFILE: &str = "usb-gadget-profile";
const AUTO_STATUS: &str = "usb-auto-state";
const SYSTEMD: &str = "/run/systemd/system";

fn reason(error: io::Error) -> String { error.to_string() }

fn require(condition: bool, error: &'static str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| error.to_owned())
}

pub(super) fn content(path: &Path) -> Result<String, String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(reason)?;
    require(file.metadata().is_ok_and(|metadata| metadata.is_file()), "unexpected USB control file type")?;
    let mut text = String::new();
    file.take(4097).read_to_string(&mut text).map_err(reason)?;
    require(text.len() <= 4096, "USB control file exceeds its bounds")?;
    Ok(state_line(&text).to_owned())
}

pub(super) fn control(path: &Path, value: &str) -> Result<(), String> {
    control_bytes(path, format!("{value}\n").as_bytes())
}

fn control_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new().write(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).map_err(reason)?;
    require(file.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.uid() == 0),
        "unexpected USB gadget control owner or type")?;
    let mut kind = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(file.as_raw_fd(), kind.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    require(unsafe { kind.assume_init() }.f_type == CONFIGFS_MAGIC, "USB control is outside configfs")?;
    loop {
        match file.write(bytes) {
            Ok(count) => return require(count == bytes.len(), "incomplete configfs value write"),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn ordinary_config_file(path: &Path, owner: u32, kind: &'static str) -> Result<File, String> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path).map_err(reason)?;
    require(file.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.uid() == owner
        && metadata.nlink() == 1 && metadata.mode() & 0o777 == 0o600), kind)?;
    Ok(file)
}

pub(super) fn mount_configfs(allow_mount: bool) -> Result<(), String> {
    let mut format = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(c"/sys/kernel/config".as_ptr(), format.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error().to_string());
    }
    if unsafe { format.assume_init() }.f_type == CONFIGFS_MAGIC {
        return Ok(());
    }
    require(allow_mount, "configfs is required for USB gadget management")?;
    if tool::status("mountpoint", &["-q", CONFIGFS], 3)?.0.success() {
        return Err("another filesystem owns the configfs mountpoint".into());
    }
    tool::run("mount", &["-t", "configfs", "configfs", CONFIGFS], 5)?;
    mount_configfs(false)
}

fn local_users_clear(code: Option<i32>, diagnostics: &[u8]) -> bool {
    code == Some(1) && diagnostics.is_empty()
}

pub(super) struct Gadget {
    pub(super) node: PathBuf,
    pub(super) state: PathBuf,
    owner: u32,
}

impl Gadget {
    pub(super) fn real() -> Self {
        Self { node: Path::new(CONFIGFS).join("usb_gadget").join(GADGET_NAME), state: PathBuf::from("/run/senemos-uke"), owner: 0 }
    }

    pub(super) fn private_state(&self) -> Result<(), String> {
        let directory = OpenOptions::new().read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(&self.state).map_err(reason)?;
        let metadata = directory.metadata().map_err(reason)?;
        require(metadata.uid() == 0 && metadata.mode() & 0o022 == 0, "untrusted USB state directory")?;
        if metadata.mode() & 0o777 != 0o700 {
            directory.set_permissions(fs::Permissions::from_mode(0o700)).map_err(reason)?;
        }
        Ok(())
    }

    pub(super) fn exists(&self) -> bool { self.node.is_dir() }

    pub(super) fn profile(&self) -> Option<Profile> {
        content(&self.state.join(PROFILE)).ok().and_then(|value| Profile::parse(&value))
    }

    pub(super) fn link_is(&self, function: &str) -> bool {
        let link = self.node.join("configs/c.1").join(function);
        link.symlink_metadata().is_ok_and(|file| file.is_symlink())
            && link.canonicalize().is_ok_and(|target| target == self.node.join("functions").join(function))
    }

    pub(super) fn orphaned(&self) -> bool {
        [OWNER, PROFILE].iter().any(|name| self.state.join(name).symlink_metadata().is_ok())
    }

    pub(super) fn save_status(&self, status: &str) -> Result<(), String> {
        let path = self.state.join(AUTO_STATUS);
        if content(&path).as_deref() != Ok(status) {
            println!("Uke USB gadget: {status}");
        }
        let mut file = OpenOptions::new().write(true).create(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path).map_err(reason)?;
        require(file.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.uid() == 0
            && metadata.nlink() == 1), "untrusted USB state record")?;
        file.set_len(0).map_err(reason)?;
        writeln!(file, "{status}").map_err(reason)
    }

    fn identifier(&self) -> Result<String, String> {
        let attrs = self.node.symlink_metadata().map_err(reason)?;
        require(attrs.is_dir() && attrs.uid() == self.owner, "Refusing an unowned configfs gadget")?;
        Ok(format!("{}:{}", attrs.dev(), attrs.ino()))
    }

    fn recorded(&self, name: &str) -> Result<String, String> {
        let mut text = String::new();
        ordinary_config_file(&self.state.join(name), self.owner, "untrusted USB ownership record")?
            .take(257).read_to_string(&mut text).map_err(reason)?;
        require(text.len() <= 256, "USB ownership record exceeds its bounds")?;
        Ok(state_line(&text).into())
    }

    pub(super) fn validate_owned(&self) -> Result<Profile, String> {
        require(self.recorded(OWNER)? == self.identifier()?, "Refusing an unowned configfs gadget")?;
        let profile = Profile::parse(&self.recorded(PROFILE)?).ok_or("unrecognized USB gadget profile")?;
        for field in fs::read_dir(self.node.join("functions")).map_err(reason)? {
            let path = field.map_err(reason)?.path();
            require(name(&path).is_some_and(|name| profile.allows(name)) && path.is_dir(), "unknown USB gadget function")?;
        }
        for field in fs::read_dir(self.node.join("configs")).map_err(reason)? {
            let path = field.map_err(reason)?.path();
            require(name(&path) == Some("c.1") && path.is_dir(), "unknown USB gadget configuration")?;
        }
        let config = self.node.join("configs/c.1");
        if config.is_dir() {
            for field in fs::read_dir(config).map_err(reason)? {
                let path = field.map_err(reason)?.path();
                if path.symlink_metadata().map_err(reason)?.is_symlink() {
                    require(name(&path).is_some_and(|name| profile.allows(name) && self.link_is(name)),
                        "unknown USB gadget link")?;
                }
            }
        }
        Ok(profile)
    }

    fn save(&self, name: &str, value: &str) -> Result<(), String> {
        let path = self.state.join(name);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW).open(&path).map_err(reason)?;
        if let Err(error) = writeln!(file, "{value}") {
            if file.metadata().ok().zip(path.symlink_metadata().ok()).is_some_and(|(first, second)| {
                (first.dev(), first.ino()) == (second.dev(), second.ino())
            }) {
                let _ = fs::remove_file(path);
            }
            return Err(error.to_string());
        }
        Ok(())
    }

    fn acm_line(&self) -> Result<Option<String>, String> {
        let acm = self.node.join("functions/acm.gs0");
        if !acm.is_dir() {
            return Ok(None);
        }
        let number = content(&acm.join("port_num"))?;
        require(number.len() == 1 && matches!(number.as_bytes()[0], b'0'..=b'7'), "invalid owned ACM port number")?;
        Ok(Some(format!("ttyGS{number}")))
    }

    fn quiesce(&self) -> Result<(), String> {
        let Some(line) = self.acm_line()? else { return Ok(()) };
        if Path::new(SYSTEMD).is_dir() {
            let unit = format!("serial-getty@{line}.service");
            let current = tool::output("systemctl", ["show", "--value", "--property=ActiveState", &unit], 4, 4096)?;
            match state_line(&current) {
                "inactive" | "failed" => {}
                "active" | "activating" | "deactivating" | "reloading" | "refreshing" => tool::run("systemctl", &["stop", &unit], 6)?,
                _ => return Err("unknown owned ACM login unit state".into()),
            }
        }
        let path = format!("/dev/{line}");
        if !fs::metadata(&path).is_ok_and(|attrs| attrs.file_type().is_char_device()) {
            return Ok(());
        }
        let (status, diagnostics) = tool::status("fuser", &["-s", &path], 3)?;
        match status.code() {
            Some(0) => Err(format!("USB serial port {line} still has local users")),
            code if local_users_clear(code, &diagnostics) => Ok(()),
            code => Err(format!("Could not verify users of USB serial port {line} ({code:?}): {}", String::from_utf8_lossy(&diagnostics))),
        }
    }

    fn start_getty(&self) -> Result<(), String> {
        if !Path::new(SYSTEMD).is_dir() {
            return Ok(());
        }
        let Some(line) = self.acm_line()? else { return Ok(()) };
        let unit = format!("serial-getty@{line}.service");
        let mode = tool::status("systemctl", &["is-enabled", &unit], 4)?;
        if mode.0.success() && matches!(state_line(std::str::from_utf8(&mode.1).unwrap_or_default()), "enabled" | "enabled-runtime") {
            tool::run("systemctl", &["--no-block", "start", &unit], 4)?;
        }
        Ok(())
    }

    fn maintenance_session(&self, sysfs: &Sysfs, udc: &str) -> Result<serde_json::Value, String> {
        require(self.validate_owned()? == Profile::NetworkNcm, "USB maintenance profile is unavailable")?;
        require(content(&self.node.join("UDC"))? == udc, "USB maintenance controller is no longer bound")?;
        let interface = content(&self.node.join("functions/ncm.usb0/ifname"))?;
        require(iface(&interface), "Invalid USB maintenance interface name")?;
        let address = sysfs.root().join("sys/class/net").join(&interface).join("address");
        require(sysfs.attribute(&address)?.as_deref() == Some(NETWORK_MAC),
            "USB maintenance interface identity differs")?;

        let line = self.acm_line()?.ok_or("USB maintenance serial line is unavailable")?;
        let serial = format!("/dev/{line}");
        require(fs::symlink_metadata(&serial).is_ok_and(|metadata| metadata.file_type().is_char_device()),
            "USB maintenance serial device is unavailable")?;
        require(Path::new(SYSTEMD).is_dir(), "USB maintenance login requires the system service manager")?;
        let unit = format!("serial-getty@{line}.service");
        tool::run("systemctl", &["--no-block", "start", &unit], 4)?;
        Ok(serde_json::json!({"bound":true, "network_interface":interface, "serial_device":serial,
            "serial_login_requested":true}))
    }

    pub(super) fn bind_maintenance(&self, sysfs: &Sysfs, udc: &str, ready: impl Fn() -> Result<(), String>)
        -> Result<serde_json::Value, String>
    {
        let created = !self.exists();
        self.bind(Profile::NetworkNcm, udc, &ready)?;
        let session = ready().and_then(|()| self.maintenance_session(sysfs, udc));
        match session {
            Err(error) if created => {
                self.stop_if(Profile::NetworkNcm)
                    .map_err(|cleanup| format!("{error}. USB maintenance cleanup: {cleanup}"))?;
                Err(error)
            }
            result => result,
        }
    }

    pub(super) fn cleanup(&self) -> Result<(), String> {
        mount_configfs(false)?;
        let profile = self.validate_owned()?;
        let uvc = self.node.join("functions").join(uvc_webcam::FUNCTION);
        if profile == Profile::Webcam {
            webcam::validate_links(&uvc)?;
        }
        let bind = self.node.join("UDC");
        if bind.exists() && !content(&bind)?.is_empty() {
            control(&bind, "")?;
        }
        self.quiesce()?;
        for (function, _) in FUNCTIONS {
            let link = self.node.join("configs/c.1").join(function);
            if link.symlink_metadata().is_ok_and(|file| file.is_symlink()) {
                require(self.link_is(function), "unknown USB gadget link")?;
                fs::remove_file(link).map_err(reason)?;
            }
        }
        if profile == Profile::Webcam {
            webcam::remove(&uvc)?;
        }
        for path in ["configs/c.1/strings/0x409", "configs/c.1", "functions/acm.gs0", "functions/ecm.usb0", "functions/ncm.usb0", "functions/hid.pen", "strings/0x409"] {
            let path = self.node.join(path);
            if path.is_dir() {
                fs::remove_dir(path).map_err(reason)?;
            }
        }
        fs::remove_dir(&self.node).map_err(reason)?;
        fs::remove_file(self.state.join(OWNER)).map_err(reason)?;
        fs::remove_file(self.state.join(PROFILE)).map_err(reason)
    }

    pub(super) fn stop_if(&self, profile: Profile) -> Result<(), String> {
        if self.exists() && self.profile() == Some(profile) {
            self.cleanup()?;
        }
        Ok(())
    }

    fn create_owned(&self, profile: Profile) -> Result<(), String> {
        require(!self.orphaned(), "Orphaned gadget ownership requires review")?;
        fs::create_dir(&self.node).map_err(reason)?;
        let owner = match self.identifier() {
            Ok(owner) => owner,
            Err(error) => {
                let _ = fs::remove_dir(&self.node);
                return Err(error);
            }
        };
        if let Err(error) = self.save(OWNER, &owner) {
            let _ = fs::remove_dir(&self.node);
            return Err(error);
        }
        if let Err(error) = self.save(PROFILE, profile.name()) {
            if fs::remove_dir(&self.node).is_ok() {
                let _ = fs::remove_file(self.state.join(OWNER));
            }
            return Err(error);
        }
        Ok(())
    }

    fn parameters(&self, profile: Profile, pen_size: Option<[u16; 2]>) -> Result<(), String> {
        for (path, value) in [
            ("idVendor", "0x1d6b"), ("idProduct", "0x0104"), ("bcdUSB", "0x0200"),
            ("bDeviceClass", "0xEF"), ("bDeviceSubClass", "0x02"), ("bDeviceProtocol", "0x01"),
        ] {
            control(&self.node.join(path), value)?;
        }
        for path in ["strings/0x409", "configs/c.1", "configs/c.1/strings/0x409"] {
            fs::create_dir(self.node.join(path)).map_err(reason)?;
        }
        let product = match profile {
            Profile::NetworkNcm => "Uke USB maintenance",
            Profile::RecoveryEcm => "Uke USB recovery",
            Profile::Pen => "Uke USB pen",
            Profile::Webcam => "Uke USB webcam",
            _ => "Uke USB debug",
        };
        if let Some(version) = match profile {
            Profile::Pen => Some("0x0201"),
            Profile::Webcam => Some("0x0202"),
            _ => None,
        } {
            control(&self.node.join("bcdDevice"), version)?;
        }
        for (path, value) in [
            ("strings/0x409/manufacturer", "Senemos"), ("strings/0x409/product", product),
            ("configs/c.1/strings/0x409/configuration", profile.name()), ("configs/c.1/MaxPower", "500"),
        ] {
            control(&self.node.join(path), value)?;
        }
        for (function, _) in FUNCTIONS.into_iter().filter(|(function, _)| profile.allows(function)) {
            let path = self.node.join("functions").join(function);
            fs::create_dir(&path).map_err(reason)?;
            if matches!(function, "ecm.usb0" | "ncm.usb0") {
                let mac = if profile == Profile::RecoveryEcm { RECOVERY_MAC } else { NETWORK_MAC };
                control(&path.join("dev_addr"), mac)?;
                control(&path.join("host_addr"), HOST_MAC)?;
            } else if function == pen::FUNCTION {
                control(&path.join("subclass"), "0")?;
                control(&path.join("protocol"), "0")?;
                control(&path.join("no_out_endpoint"), "1")?;
                control(&path.join("report_length"), &pen::REPORT_LENGTH.to_string())?;
                control_bytes(&path.join("report_desc"), &pen::descriptor(pen_size))?;
            } else if function == uvc_webcam::FUNCTION {
                webcam::configure(&path)?;
            }
            symlink(path, self.node.join("configs/c.1").join(function)).map_err(reason)?;
        }
        Ok(())
    }

    fn verify(&self, profile: Profile, udc: &str, ready: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        require(self.validate_owned()? == profile, "USB gadget profile belongs to another caller")?;
        let bound = content(&self.node.join("UDC"))?;
        require(profile == Profile::RecoveryEcm || bound == udc, "unexpected bound USB controller")?;
        for (function, _) in FUNCTIONS.into_iter().filter(|(function, _)| profile.allows(function)) {
            require(self.link_is(function), "missing registered USB function link")?;
        }
        require(content(&self.node.join("configs/c.1/MaxPower"))? == "500", "USB gadget power differs")?;
        if profile == Profile::NetworkNcm {
            let ncm = self.node.join("functions/ncm.usb0");
            for (attribute, expected) in [("dev_addr", NETWORK_MAC), ("host_addr", HOST_MAC)] {
                let address = content(&ncm.join(attribute))?;
                // u_ether can include the C string terminator before the newline.
                require(address.strip_suffix('\0').unwrap_or(&address) == expected, "USB NCM addresses differ")?;
            }
            ready()?;
        } else if profile == Profile::RecoveryEcm {
            let ecm = self.node.join("functions/ecm.usb0");
            require(content(&ecm.join("dev_addr"))? == RECOVERY_MAC && content(&ecm.join("host_addr"))? == HOST_MAC,
                "USB recovery addresses differ")?;
            if bound != udc {
                require(bound.is_empty(), "unexpected bound USB recovery controller")?;
                ready()?;
                control(&self.node.join("UDC"), udc)?;
            }
        }
        Ok(())
    }

    pub(super) fn bind(&self, profile: Profile, udc: &str, ready: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.bind_configured(profile, udc, None, ready)
    }

    pub(super) fn bind_pen(&self, udc: &str, size: Option<[u16; 2]>, ready: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        self.bind_configured(Profile::Pen, udc, size, ready)
    }

    fn bind_configured(&self, profile: Profile, udc: &str, pen_size: Option<[u16; 2]>, ready: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        mount_configfs(!matches!(profile, Profile::Network | Profile::NetworkNcm))?;
        if self.exists() {
            self.verify(profile, udc, ready)?;
        } else {
            let legacy = Path::new("/sys/module/g_serial").is_dir();
            if legacy {
                require(profile == Profile::Network, "Legacy serial owns the port")?;
                tool::run("modprobe", &["-r", "g_serial"], 6)?;
            }
            tool::run("modprobe", &["libcomposite"], 6)?;
            for (function, module) in FUNCTIONS {
                if profile.allows(function) {
                    tool::run("modprobe", &[module], 6)?;
                }
            }
            let _signals = signals::RestoreSignals::install("cannot protect USB gadget setup from interrupts")?;
            self.create_owned(profile)?;
            let result = self.parameters(profile, pen_size).and_then(|()| ready()).and_then(|()| {
                require(!signals::stopped(), "USB gadget setup was interrupted")?;
                control(&self.node.join("UDC"), udc)
            });
            if result.is_err() {
                if let Err(error) = self.cleanup() {
                    eprintln!("USB gadget cleanup incomplete: {error}");
                }
            }
            result?;
            if let Err(error) = self.start_getty() {
                eprintln!("Could not start the configured USB serial login prompt: {error}");
            }
        }
        if profile == Profile::ManualAcm {
            self.save_status("MANUAL_ACM_BOUND_NOT_HOST_VERIFIED")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_silent_fuser_exit_one_can_authorize_owned_acm_removal() {
        assert!(local_users_clear(Some(1), b""));
        assert!(!local_users_clear(Some(1), b"Permission denied\n"));
        assert!(!local_users_clear(Some(0), b""));
        assert!(!local_users_clear(Some(124), b""));
        assert!(!local_users_clear(None, b""));
    }

    #[test]
    fn foreign_profile_function_and_link_are_refused_before_any_unbind() {
        use std::os::unix::ffi::OsStringExt;
        let mut template = std::env::temp_dir().join("uke-usb-config.XXXXXXXX").into_os_string().into_vec();
        template.push(0);
        assert!(!unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) }.is_null());
        template.pop();
        let temp = PathBuf::from(std::ffi::OsString::from_vec(template));
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let _temp = Temp(temp.clone());
        let gadget = Gadget {
            node: temp.join("gadget"), state: temp.join("state"), owner: unsafe { libc::geteuid() },
        };
        let acm = gadget.node.join("functions/acm.gs0");
        let config = gadget.node.join("configs/c.1");
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&acm).unwrap();
        fs::create_dir(&gadget.state).unwrap();
        let bind = gadget.node.join("UDC");
        fs::write(&bind, b"owned-dwc3\n").unwrap();
        assert!(gadget.validate_owned().is_err());
        gadget.save(OWNER, &gadget.identifier().unwrap()).unwrap();
        gadget.save(PROFILE, Profile::ManualAcm.name()).unwrap();
        let config_link = config.join("acm.gs0");
        symlink(&acm, &config_link).unwrap();
        assert_eq!(gadget.validate_owned(), Ok(Profile::ManualAcm));
        fs::create_dir(gadget.node.join("functions/hid.usb0")).unwrap();
        assert!(gadget.validate_owned().is_err());
        fs::remove_dir(gadget.node.join("functions/hid.usb0")).unwrap();
        fs::remove_file(&config_link).unwrap();
        symlink(config, config_link).unwrap();
        assert!(gadget.validate_owned().is_err());
        assert_eq!(fs::read(&bind).unwrap(), b"owned-dwc3\n");
    }
}
