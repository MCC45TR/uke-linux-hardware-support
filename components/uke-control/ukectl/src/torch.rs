// SPDX-License-Identifier: MIT

use crate::{state, sysfs::Sysfs, wake};
use serde_json::{json, Value};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr;

const TORCH: &str = "uke:white:torch";
const PMIC: &str = "firmware/devicetree/base/soc/qcom,spmi@c42d000/qcom,pmxr2230@1";
const LABEL: &CStr = c"uke_torch_brightness_t";

#[link(name = "selinux")]
extern "C" {
    fn is_selinux_enabled() -> c_int;
    fn security_getenforce() -> c_int;
    fn getcon(label: *mut *mut c_char) -> c_int;
    fn fgetfilecon(fd: c_int, label: *mut *mut c_char) -> c_int;
    fn fsetfilecon(fd: c_int, label: *const c_char) -> c_int;
    fn freecon(label: *mut c_char);
    fn context_new(label: *const c_char) -> *mut c_void;
    fn context_type_get(context: *mut c_void) -> *const c_char;
    fn context_free(context: *mut c_void);
}

fn require(condition: bool, message: &'static str) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message.into()) }
}

fn raw(sys: &Sysfs, path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = sys.attribute_bytes(path)?.ok_or("Unreadable or oversized light attribute")?;
    while bytes.last() == Some(&b'\n') { bytes.pop(); }
    Ok(bytes)
}

#[derive(Debug)]
struct Light {
    path: PathBuf,
    brightness: u32,
    color: Option<[u32; 3]>,
}

fn number(bytes: &[u8], maximum: u32) -> Result<u32, String> {
    std::str::from_utf8(bytes).ok().and_then(|value| state::decimal(value).ok())
        .filter(|&value| value <= u64::from(maximum)).map(|value| value as u32)
        .ok_or_else(|| "Light value out of range".into())
}

fn colors(order: &[u8], intensities: &[u8]) -> Result<[u32; 3], String> {
    let order: Vec<_> = order.split(|byte| byte.is_ascii_whitespace()).filter(|word| !word.is_empty()).collect();
    let intensities: Vec<_> = intensities.split(|byte| byte.is_ascii_whitespace()).filter(|word| !word.is_empty()).collect();
    require(order.len() == 3 && intensities.len() == 3, "RGB channel order or intensity is incomplete")?;
    let mut color = [None; 3];
    for (name, value) in order.into_iter().zip(intensities) {
        let channel = match name {
            b"red" => 0, b"green" => 1, b"blue" => 2,
            _ => return Err("RGB channel order is unavailable or ambiguous".into()),
        };
        require(color[channel].is_none(), "RGB channel order is unavailable or ambiguous")?;
        color[channel] = Some((number(value, 511)? * 255 + 255) / 511);
    }
    Ok(color.map(Option::unwrap_or_default))
}

fn discover(sys: &Sysfs, rgb: bool) -> Result<Light, String> {
    require(wake::identity(sys), "uke_identity_unavailable")?;
    let (name, controller, node, driver, compatible, maximum) = if rgb {
        ("uke:rgb:status", "pwm", "multi-led", "qcom-spmi-lpg", b"qcom,pm8350c-pwm".as_slice(), 511)
    } else {
        (TORCH, "led-controller@ee00", "led-0", "leds-qcom-flash", b"qcom,spmi-flash-led".as_slice(), 2)
    };
    let path = sys.root().join("class/leds").join(name);
    let provider = sys.resolve(&path).filter(|path| path.starts_with(sys.root().join("devices")))
        .ok_or("matched_kernel_light_provider_unavailable")?;
    let controller = sys.root().join(PMIC).join(controller);
    let node = controller.join(node);
    require(sys.resolve(&path.join("device/of_node")).as_ref() == Some(&controller), "light_dt_identity_mismatch")?;
    require(raw(sys, &node.join("label"))? == format!("{name}\0").as_bytes(), "light_dt_label_mismatch")?;
    for child in sys.entries(&controller)? {
        require(child == node || !fs::metadata(child).is_ok_and(|info| info.is_dir()), "ambiguous_light_dt_children")?;
    }
    require(sys.driver(&path).as_deref() == Some(driver), "light_driver_mismatch")?;
    let compatible_property = raw(sys, &controller.join("compatible"))?;
    let matches = compatible_property.strip_suffix(b"\0").is_some_and(|bytes| {
        bytes.split(|byte| *byte == 0).any(|token| token == compatible)
    });
    require(matches, "light_controller_mismatch")?;
    require(raw(sys, &path.join("max_brightness"))? == maximum.to_string().as_bytes(), "light_scale_mismatch")?;
    require(raw(sys, &path.join("trigger"))?.windows(6).any(|word| word == b"[none]"), "light_owned_by_another_trigger")?;
    let color = if rgb {
        for index in 1u32..=3 {
            let child = node.join(format!("led@{index}"));
            let cell = index.to_be_bytes();
            require(raw(sys, &child.join("reg"))? == cell && raw(sys, &child.join("color"))? == cell, "rgb_channel_mapping_mismatch")?;
        }
        Some(colors(&raw(sys, &path.join("multi_index"))?, &raw(sys, &path.join("multi_intensity"))?)?)
    } else {
        require(raw(sys, &controller.join("reg"))? == 0xee00u32.to_be_bytes(), "torch_register_mapping_mismatch")?;
        require(raw(sys, &node.join("led-sources"))? == [0, 0, 0, 1, 0, 0, 0, 4], "torch_channel_mapping_mismatch")?;
        require(raw(sys, &node.join("led-max-microamp"))? == 20_000u32.to_be_bytes(), "torch_current_limit_mismatch")?;
        let flash_current = 500_000u32.to_be_bytes();
        let flash_timeout = 300_000u32.to_be_bytes();
        let limits = [
            (node.join("flash-max-microamp"), flash_current.as_slice()),
            (node.join("flash-max-timeout-us"), flash_timeout.as_slice()),
            (path.join("max_flash_brightness"), b"500000"),
            (path.join("max_flash_timeout"), b"300000"),
        ];
        let flash_attrs = [path.join("flash_strobe"), path.join("flash_brightness"), path.join("flash_timeout")];
        let exists = |attribute: &PathBuf| sys.resolve(attribute).is_some();
        if flash_attrs.iter().any(exists) || limits.iter().any(|(attribute, _)| exists(attribute)) {
            // A fitted dual-mode provider still exposes the existing two-step torch.
            // The kernel's LED sysfs lock arbitrates V4L2 flash ownership.
            require(flash_attrs.iter().all(exists) && limits.iter().all(|(attribute, expected)| {
                raw(sys, attribute).is_ok_and(|observed| observed == *expected)
            }), "flash_mode_not_admitted")?;
        }
        None
    };
    let brightness = number(&raw(sys, &path.join("brightness"))?, maximum)?;
    Ok(Light { path: provider, brightness, color })
}

fn sysfs_file(path: &Path, writable: bool) -> Result<File, String> {
    const INVALID: &str = "Torch target is not a regular sysfs attribute";
    let file = OpenOptions::new().read(true).write(writable)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).map_err(|_| INVALID)?;
    let mut format = MaybeUninit::<libc::statfs>::uninit();
    if !file.metadata().is_ok_and(|metadata| metadata.is_file())
        || unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
        || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
    {
        return Err(INVALID.into());
    }
    Ok(file)
}

fn selinux_type(file: Option<&File>, allowed: &[&CStr]) -> bool {
    let mut label = ptr::null_mut();
    // libselinux owns both allocated strings until they are freed below.
    unsafe {
        let result = match file {
            Some(file) => fgetfilecon(file.as_raw_fd(), &mut label),
            None => getcon(&mut label),
        };
        let mut matches = false;
        if result >= 0 && !label.is_null() {
            let context = context_new(label);
            if !context.is_null() {
                let kind = context_type_get(context);
                matches = !kind.is_null() && allowed.contains(&CStr::from_ptr(kind));
                context_free(context);
            }
        }
        if !label.is_null() { freecon(label); }
        matches
    }
}

pub fn prepare_access(remove: bool) -> Result<(), String> {
    require(unsafe { libc::geteuid() } == 0, "Torch permission setup is reserved for package and device initialization")?;
    let sys = Sysfs::new(Path::new("/sys"))?;
    let Ok(torch) = discover(&sys, false) else { return Ok(()) };
    require(unsafe { is_selinux_enabled() == 1 && security_getenforce() == 1 }, "Torch permissions require SELinux Enforcing")?;
    // The executable is single threaded and copies the group ID before the next NSS call.
    let group = unsafe { libc::getgrnam(c"uke-rgb".as_ptr()).as_ref() }
        .map(|group| group.gr_gid).filter(|&gid| gid > 0).ok_or("LED service group unavailable")?;
    let file = sysfs_file(&torch.path.join("brightness"), false)?;
    require(selinux_type(Some(&file), &[c"sysfs_t", LABEL]), "Unexpected torch attribute label")?;
    let (context, gid, mode) = if remove { (c"system_u:object_r:sysfs_t:s0", 0, 0o644) }
        else { (c"system_u:object_r:uke_torch_brightness_t:s0", group, 0o664) };
    let fd = file.as_raw_fd();
    require(unsafe { fsetfilecon(fd, context.as_ptr()) == 0 }, "Cannot label the admitted torch attribute")?;
    require(unsafe { libc::fchown(fd, 0, gid) == 0 && libc::fchmod(fd, mode) == 0 }, "Cannot set the admitted torch permissions")
}

pub(crate) fn require_confinement() -> Result<(), String> {
    // This process is single threaded and copies the UID immediately.
    let uid = unsafe { libc::getpwnam(c"uke-rgb".as_ptr()).as_ref() }.map(|user| user.pw_uid);
    require(uid.is_some_and(|uid| uid > 0 && uid == unsafe { libc::geteuid() }),
        "Run RGB broker through its dedicated system service")?;
    require(unsafe { is_selinux_enabled() == 1 && security_getenforce() == 1 }, "RGB broker requires SELinux enforcing")?;
    require(selinux_type(None, &[c"uke_rgb_t"]), "RGB broker is outside its confined domain")
}

pub(crate) fn device_label(file: &File) -> bool {
    selinux_type(Some(file), &[c"uke_rgb_device_t"])
}

pub(crate) struct Actuator {
    sys: Sysfs,
    path: PathBuf,
    brightness: File,
    requested: u32,
    _lock: File,
}

fn write_level(file: &mut File, level: u32) -> Result<(), String> {
    require(level <= 2, "Torch current step exceeds the admitted 20 mA ceiling")?;
    require(matches!(file.seek(SeekFrom::Start(0)), Ok(0)), "Cannot seek torch attribute")?;
    let value = [b'0' + level as u8, b'\n'];
    loop {
        match file.write(&value) {
            Ok(count) if count == value.len() => return Ok(()),
            Ok(_) => return Err("Torch write was incomplete".into()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(format!("Torch write failed: {error}")),
        }
    }
}

impl Actuator {
    pub(crate) fn open() -> Result<Self, String> {
        let sys = Sysfs::new(Path::new("/sys"))?;
        let source = discover(&sys, false)?;
        let lock = OpenOptions::new().create(true).truncate(false).read(true).write(true).mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open("/run/uke-control-torch/lock")
            .map_err(|_| "Invalid torch ownership lock")?;
        let info = lock.metadata().map_err(|_| "Invalid torch ownership lock")?;
        require(info.is_file() && info.uid() == unsafe { libc::geteuid() } && info.nlink() == 1 && info.mode() & 0o077 == 0,
            "Invalid torch ownership lock")?;
        require(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0, "Another torch writer is active")?;
        let brightness = sysfs_file(&source.path.join("brightness"), true)?;
        let info = brightness.metadata().map_err(|_| "Cannot inspect torch attribute")?;
        require(info.uid() == 0 && info.gid() == unsafe { libc::getegid() } && info.mode() & 0o777 == 0o664
            && selinux_type(Some(&brightness), &[LABEL]), "Torch attribute lacks the admitted ownership or SELinux label")?;
        let mut actuator = Self { sys, path: source.path, brightness, requested: 100, _lock: lock };
        actuator.apply(0)?;
        Ok(actuator)
    }

    fn admitted(&self) -> Result<Light, String> {
        let light = discover(&self.sys, false)?;
        require(light.path == self.path, "Torch provider changed")?;
        Ok(light)
    }

    fn apply(&mut self, level: u32) -> Result<(), String> {
        let result = self.admitted().and_then(|_| {
            write_level(&mut self.brightness, level)?;
            require(self.admitted()?.brightness == level, "Torch brightness readback differs")
        });
        if result.is_err() { let _ = write_level(&mut self.brightness, 0); }
        result
    }

    pub(crate) fn set(&mut self, percent: u32) -> Result<(), String> {
        require(percent <= 100, "Torch percentage exceeds 100")?;
        if percent != 0 { self.requested = percent; }
        self.apply(if percent == 0 { 0 } else { (percent * 2 / 100).max(1) })
    }

    pub(crate) fn enable(&mut self, on: bool) -> Result<(), String> {
        self.apply(if on { (self.requested * 2 / 100).max(1) } else { 0 })
    }

    pub(crate) fn status(&self) -> Result<Value, String> {
        self.admitted()?;
        let entry = |rgb| {
            let (light, reason) = match discover(&self.sys, rgb) {
                Ok(light) => (Some(light), None),
                Err(reason) => (None, Some(reason)),
            };
            let mut value = json!({"available": light.is_some(), "on": light.as_ref().map(|light| light.brightness != 0),
                "brightness_percent": light.as_ref().map(|light| {
                    if rgb { ((light.brightness * 100 + 4) / 8).min(100) } else { light.brightness * 50 }
                }), "reason": reason});
            if rgb {
                value["color"] = json!(light.and_then(|light| light.color));
                value["pwm_brightness_limit"] = json!(8);
                value["pwm_max"] = json!(511);
            } else {
                value["broker_version"] = json!(env!("CARGO_PKG_VERSION"));
                value["requested_percent"] = json!(self.requested);
                value["max_microamp"] = json!(20_000);
                value["brightness_step_percent"] = json!(50);
                value["max_seconds"] = Value::Null;
            }
            value
        };
        Ok(json!({"schema": "org.uke.control.lights.v1", "physical_acceptance": null,
            "flashlight": entry(false), "rgb": entry(true)}))
    }
}

impl Drop for Actuator {
    fn drop(&mut self) {
        if let Err(error) = write_level(&mut self.brightness, 0) { eprintln!("{error}"); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn torch_requires_the_exact_provider_current_channels_and_exclusive_trigger() {
        let root = std::env::temp_dir().join(format!("uke-torch-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Remove(PathBuf);
        impl Drop for Remove { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
        let _cleanup = Remove(root.clone());
        let root = root.canonicalize().unwrap();
        let put = |path: &Path, data: &[u8]| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        };
        let controller = root.join(PMIC).join("led-controller@ee00");
        let node = controller.join("led-0");
        let provider = root.join("devices/controller/leds").join(TORCH);
        put(&root.join("firmware/devicetree/base/compatible"), b"xiaomi,uke\0qcom,sm7675\0");
        put(&controller.join("compatible"), b"qcom,spmi-flash-led\0");
        put(&controller.join("reg"), &0xee00u32.to_be_bytes());
        put(&node.join("label"), b"uke:white:torch\0");
        put(&node.join("led-sources"), &[0, 0, 0, 1, 0, 0, 0, 4]);
        put(&node.join("led-max-microamp"), &20_000u32.to_be_bytes());
        put(&provider.join("max_brightness"), b"2\n");
        put(&provider.join("brightness"), b"1\n");
        put(&provider.join("trigger"), b"[none] timer\n");
        let driver = root.join("bus/platform/drivers/leds-qcom-flash");
        fs::create_dir_all(&driver).unwrap();
        fs::create_dir_all(root.join("class/leds")).unwrap();
        fs::create_dir(provider.join("device")).unwrap();
        symlink(&provider, root.join("class/leds").join(TORCH)).unwrap();
        symlink(&controller, provider.join("device/of_node")).unwrap();
        symlink(&driver, provider.join("device/driver")).unwrap();

        let sys = Sysfs::new(&root).unwrap();
        assert_eq!(discover(&sys, false).unwrap().brightness, 1);
        for current in [0u32, 20_001, 500_000] {
            put(&node.join("led-max-microamp"), &current.to_be_bytes());
            assert_eq!(discover(&sys, false).unwrap_err(), "torch_current_limit_mismatch");
        }
        put(&node.join("led-max-microamp"), &20_000u32.to_be_bytes());
        put(&node.join("led-sources"), &[0, 0, 0, 1, 0, 0, 0, 2]);
        assert_eq!(discover(&sys, false).unwrap_err(), "torch_channel_mapping_mismatch");
        put(&node.join("led-sources"), &[0, 0, 0, 1, 0, 0, 0, 4]);
        put(&node.join("flash-max-microamp"), &20_000u32.to_be_bytes());
        assert_eq!(discover(&sys, false).unwrap_err(), "flash_mode_not_admitted");
        fs::remove_file(node.join("flash-max-microamp")).unwrap();
        let flash_current = 500_000u32.to_be_bytes();
        let flash_timeout = 300_000u32.to_be_bytes();
        let paired: [(PathBuf, &[u8]); 7] = [
            (node.join("flash-max-microamp"), &flash_current),
            (node.join("flash-max-timeout-us"), &flash_timeout),
            (provider.join("max_flash_brightness"), b"500000\n"),
            (provider.join("max_flash_timeout"), b"300000\n"),
            (provider.join("flash_strobe"), b"0\n"),
            (provider.join("flash_brightness"), b"25000\n"),
            (provider.join("flash_timeout"), b"10000\n"),
        ];
        put(&provider.join("brightness"), b"0\n");
        for (attribute, value) in &paired { put(attribute, value); }
        assert_eq!(discover(&sys, false).unwrap().brightness, 0);
        for level in [b"1\n", b"2\n"] {
            // The driver's strobe status also tracks a normally enabled torch.
            put(&provider.join("brightness"), level);
            put(&provider.join("flash_strobe"), b"1\n");
            assert_eq!(discover(&sys, false).unwrap().brightness, u32::from(level[0] - b'0'));
        }
        for (attribute, value) in &paired {
            fs::remove_file(attribute).unwrap();
            assert_eq!(discover(&sys, false).unwrap_err(), "flash_mode_not_admitted");
            put(attribute, value);
        }
        for (index, wrong) in [500_001u32.to_be_bytes(), 300_001u32.to_be_bytes()].iter().enumerate() {
            let (attribute, value) = &paired[index];
            put(attribute, wrong);
            assert_eq!(discover(&sys, false).unwrap_err(), "flash_mode_not_admitted");
            put(attribute, value);
        }
        for index in [2, 3] {
            let (attribute, value) = &paired[index];
            put(attribute, b"1\n");
            assert_eq!(discover(&sys, false).unwrap_err(), "flash_mode_not_admitted");
            put(attribute, value);
        }
        assert_eq!(discover(&sys, false).unwrap().brightness, 2);
        for (attribute, _) in paired { fs::remove_file(attribute).unwrap(); }
        put(&provider.join("flash_timeout"), b"10000\n");
        assert_eq!(discover(&sys, false).unwrap_err(), "flash_mode_not_admitted");
        fs::remove_file(provider.join("flash_timeout")).unwrap();
        assert_eq!(discover(&sys, false).unwrap().brightness, 2);
        put(&provider.join("trigger"), b"none [timer]\n");
        assert_eq!(discover(&sys, false).unwrap_err(), "light_owned_by_another_trigger");
        assert!(sysfs_file(&provider.join("brightness"), false).is_err());
    }
}
