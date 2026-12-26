// SPDX-License-Identifier: MIT

mod admission;
mod contract;
mod gadget;
mod pen;
mod recovery;
mod tool;
mod webcam;

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::Path;
use std::time::Duration;

use crate::media_signals::Signals;
use crate::sysfs::Sysfs;
use crate::usb_inhibit::GadgetLock;
use crate::uvc_webcam;

use admission::Provider;
use contract::Profile;
use gadget::Gadget;
use recovery::Recovery;

const LEGACY_ACM: &str = "/sys/module/g_serial";
const USAGE: &str = "Usage: uke-usb-network manual-on|manual-off|recovery-sync|recovery-stop|recovery-enable|recovery-disable|recovery-refresh|start|stop|start-ncm|stop-ncm|start-acm|stop-acm|allow-legacy|stop-auto";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    AllowLegacy, StartAcm, StopAcm, Stop, StopAuto, ManualOff, ManualOn,
    RecoveryStop, RecoveryEnable, RecoveryDisable, RecoveryRefresh, RecoverySync, Start, StartNcm, StopNcm,
}

impl Action {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        let command = args.next()?;
        if args.next().is_some() {
            return None;
        }
        match command.to_str()? {
            "allow-legacy" => Some(Self::AllowLegacy),
            "start-acm" => Some(Self::StartAcm),
            "stop-acm" => Some(Self::StopAcm),
            "stop" => Some(Self::Stop),
            "stop-auto" => Some(Self::StopAuto),
            "manual-off" => Some(Self::ManualOff),
            "manual-on" => Some(Self::ManualOn),
            "recovery-stop" => Some(Self::RecoveryStop),
            "recovery-enable" => Some(Self::RecoveryEnable),
            "recovery-disable" => Some(Self::RecoveryDisable),
            "recovery-refresh" => Some(Self::RecoveryRefresh),
            "recovery-sync" => Some(Self::RecoverySync),
            "start" => Some(Self::Start),
            "start-ncm" => Some(Self::StartNcm),
            "stop-ncm" => Some(Self::StopNcm),
            _ => None,
        }
    }
}

struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn unavailable(message: impl Into<String>) -> Self {
        Self { code: 69, message: message.into() }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { code: 1, message }
    }
}

fn udc_free(sysfs: &Sysfs, gadget: &Gadget, provider: &Provider) -> Result<(), Failure> {
    if gadget.exists() {
        return Ok(());
    }
    let path = sysfs.root().join("sys/class/udc").join(&provider.udc).join("function");
    if sysfs.attribute(&path)?.as_deref().is_some_and(|name| !name.is_empty()) {
        return Err(Failure::unavailable("Another gadget owns the controller"));
    }
    Ok(())
}

fn current_udc(expected: &Provider, actual: Provider) -> Result<(), String> {
    if expected.same_controller(&actual) {
        Ok(())
    } else {
        Err("USB device controller changed before publication".into())
    }
}

fn execute(action: Action) -> Result<(), Failure> {
    let _lock = GadgetLock::open_wait(Duration::from_secs(5))?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let gadget = Gadget::real();
    gadget.private_state()?;
    let recovery = Recovery { sysfs: &sysfs, gadget: &gadget };
    let legacy = || admission::legacy(&sysfs, tool::boot_status).map_err(|error| error.name().to_owned());
    let manual = || admission::ready(&sysfs, true, tool::boot_status);
    match action {
        Action::AllowLegacy => { legacy()?; }
        Action::StartAcm => {
            legacy()?;
            if gadget.exists() {
                return Err("Configfs profile owns the port".to_owned().into());
            }
            tool::run("modprobe", &["g_serial", "use_acm=1"], 6)?;
        }
        Action::StopAcm => {
            if Path::new(LEGACY_ACM).is_dir() {
                tool::run("modprobe", &["-r", "g_serial"], 6)?;
            }
        }
        Action::Stop => {
            if gadget.exists() && !matches!(gadget.profile(), Some(Profile::RecoveryEcm | Profile::Webcam)) {
                gadget.cleanup()?;
            }
        }
        Action::StopAuto => gadget.stop_if(Profile::AutoAcm)?,
        Action::ManualOff => {
            if gadget.exists() {
                if gadget.profile() != Some(Profile::ManualAcm) {
                    return Err("Configfs profile belongs to another caller".to_owned().into());
                }
                gadget.cleanup()?;
            } else if gadget.orphaned() {
                return Err(Failure::unavailable("Orphaned gadget ownership requires review"));
            }
            gadget.save_status("MANUAL_ACM_DISABLED")?;
        }
        Action::ManualOn => {
            if !admission::full_typec(&sysfs) {
                return Err(Failure::unavailable("Manual CDC requires the full Type-C profile"));
            }
            let provider = match manual() {
                Ok(provider) => provider,
                Err(error) => {
                    gadget.save_status(error.name())?;
                    return Err(Failure::unavailable(""));
                }
            };
            if Path::new(LEGACY_ACM).is_dir() {
                return Err(Failure::unavailable("Legacy serial owns the port"));
            }
            udc_free(&sysfs, &gadget, &provider)?;
            gadget.bind(Profile::ManualAcm, &provider.udc, || {
                current_udc(&provider, manual().map_err(|error| error.name().to_owned())?)
            })?;
        }
        Action::RecoveryStop => gadget.stop_if(Profile::RecoveryEcm)?,
        Action::RecoveryEnable => recovery.enable()?,
        Action::RecoveryDisable => recovery.disable()?,
        Action::RecoveryRefresh => recovery.refresh()?,
        Action::RecoverySync => {
            if let Ok(provider) = recovery.ready() {
                udc_free(&sysfs, &gadget, &provider)?;
                gadget.bind(Profile::RecoveryEcm, &provider.udc, || current_udc(&provider, recovery.ready()?))?;
            } else {
                gadget.stop_if(Profile::RecoveryEcm)?;
            }
        }
        Action::Start => {
            let provider = legacy()?;
            gadget.bind(Profile::Network, &provider.udc, || current_udc(&provider, legacy()?))?;
        }
        Action::StartNcm => {
            let ready = || {
                if admission::full_typec(&sysfs) {
                    manual().map_err(|error| error.name().to_owned())
                } else {
                    legacy()
                }
            };
            let provider = ready().map_err(Failure::unavailable)?;
            udc_free(&sysfs, &gadget, &provider)?;
            gadget.bind(Profile::NetworkNcm, &provider.udc, || current_udc(&provider, ready()?))?;
        }
        Action::StopNcm => gadget.stop_if(Profile::NetworkNcm)?,
    }
    Ok(())
}

pub fn share_pen(path: &Path) -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 || !std::io::stdin().is_terminal() {
        return Err("USB pen sharing requires root and an interactive terminal".into());
    }
    let pen = pen::Pen::open(path).map_err(|error| error.to_string())?;
    let signals = Signals::with_hangup(true)?;
    let _lock = GadgetLock::open_wait(Duration::from_secs(5))?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let gadget = Gadget::real();
    gadget.private_state()?;
    let ready = || admission::native_device_ready(&sysfs).map_err(|error| error.name().to_owned());
    let provider = ready()?;
    // An interrupted earlier pen session can leave its own endpoint behind.
    gadget.stop_if(Profile::Pen)?;
    if gadget.exists() || gadget.orphaned() {
        return Err("Another USB gadget profile owns the port".into());
    }
    udc_free(&sysfs, &gadget, &provider).map_err(|error| error.message)?;
    gadget.bind_pen(&provider.udc, pen.physical_size(), || {
        if signals.requested() { return Err("USB pen request was interrupted".into()); }
        current_udc(&provider, ready()?)
    })?;
    let forwarded = pen.forward(&gadget, &signals);
    let cleaned = gadget.stop_if(Profile::Pen);
    match (forwarded, cleaned) {
        (Err(report), Err(cleanup)) => Err(format!("{report}. USB pen cleanup: {cleanup}")),
        (Err(error), _) | (_, Err(error)) => Err(error),
        _ => Ok(()),
    }
}

pub fn set_webcam(enabled: bool) -> Result<serde_json::Value, String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("USB webcam setup requires root".into());
    }
    let _lock = GadgetLock::open_wait(Duration::from_secs(5))?;
    let gadget = Gadget::real();
    gadget.private_state()?;
    let mut device = None;
    if enabled {
        let sysfs = Sysfs::new(Path::new("/"))?;
        let ready = || {
            let inhibit = sysfs.root().join("run/senemos-uke/usb-gadget-inhibit");
            match inhibit.symlink_metadata() {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
                _ => return Err("A USB role transition is pending".into()),
            }
            admission::native_device_ready(&sysfs).map_err(|error| error.name().to_owned())
        };
        let provider = ready()?;
        let create = !gadget.exists();
        udc_free(&sysfs, &gadget, &provider).map_err(|error| error.message)?;
        gadget.bind(Profile::Webcam, &provider.udc, || current_udc(&provider, ready()?))?;
        let output = ready().and_then(|now| current_udc(&provider, now))
            .and_then(|()| uvc_webcam::managed_device(gadget::GADGET_NAME, &provider.udc));
        device = Some(match output {
            Ok(device) => device,
            Err(error) => {
                if create {
                    gadget.stop_if(Profile::Webcam).map_err(|cleanup| format!("{error}. USB webcam cleanup: {cleanup}"))?;
                }
                return Err(error);
            }
        });
    } else {
        gadget.stop_if(Profile::Webcam)?;
    }
    Ok(serde_json::json!({"bound":device.is_some(), "gadget":gadget::GADGET_NAME, "device":device}))
}

pub fn set_maintenance(enabled: bool) -> Result<serde_json::Value, String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("USB maintenance requires root".into());
    }
    let _lock = GadgetLock::open_wait(Duration::from_secs(5))?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    let gadget = Gadget::real();
    gadget.private_state()?;
    if !enabled {
        gadget.stop_if(Profile::NetworkNcm)?;
        return Ok(serde_json::json!({"bound":false, "network_interface":null, "serial_device":null,
            "serial_login_requested":false}));
    }
    if !admission::full_typec(&sysfs) {
        return Err("USB maintenance requires the matched full Type-C profile".into());
    }
    let ready = || admission::ready(&sysfs, true, tool::boot_status).map_err(|error| error.name().to_owned());
    let provider = ready()?;
    udc_free(&sysfs, &gadget, &provider).map_err(|error| error.message)?;
    gadget.bind_maintenance(&sysfs, &provider.udc, || current_udc(&provider, ready()?))
}

pub fn run(args: impl Iterator<Item = OsString>) -> u8 {
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("USB gadget management requires root");
        return 1;
    }
    let Some(action) = Action::parse(args) else {
        eprintln!("{USAGE}");
        return 2;
    };
    match execute(action) {
        Ok(()) => 0,
        Err(error) => {
            if !error.message.is_empty() {
                eprintln!("{}", error.message);
            }
            error.code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_only_the_existing_policy_routes() {
        for option in USAGE.split_ascii_whitespace().last().unwrap().split('|') {
            assert!(Action::parse([OsString::from(option)].into_iter()).is_some());
        }
        assert!(Action::parse([OsString::from("network-auto")].into_iter()).is_none());
        assert!(Action::parse(["manual-on", "other"].map(OsString::from).into_iter()).is_none());
    }
}

/// Session gadgets share the existing device identity and Type-C gates.
pub fn session_controller() -> Result<String, String> {
    gadget::mount_configfs(true)?;
    let sysfs = Sysfs::new(Path::new("/"))?;
    admission::native_device_ready(&sysfs).map_err(|e| e.name().to_string())?;
    let provider = admission::ready(&sysfs, true, tool::boot_status).map_err(|e| e.name().to_string())?;
    if Gadget::real().exists() || Path::new(LEGACY_ACM).exists() {
        return Err("Stop the existing USB gadget first".into());
    }
    Ok(provider.udc)
}
pub fn session_camera(path: &Path, setup: bool) -> Result<(), String> {
    if setup { webcam::configure(path) } else { webcam::remove(path) }
}
pub use crate::usb_inhibit::GadgetLock as SessionLock;

pub fn session_video(udc: &str) -> Result<String, String> {
    uvc_webcam::managed_device("uke_session", udc)
}
