// SPDX-License-Identifier: MIT

use std::ffi::CStr;
use std::fs;
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::Duration;

use crate::bus::Bus;
use crate::install_profile::stored::Directory;
use crate::state::decimal;

use super::acceptance::Error;
use super::boot_write::CriticalSignals;
use super::device::text;
use super::transaction::require;

pub(super) const LOGIN: &CStr = c"org.freedesktop.login1";
pub(super) const PATH: &CStr = c"/org/freedesktop/login1";
pub(super) const MANAGER: &CStr = c"org.freedesktop.login1.Manager";
const TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const STAGING_POWER_MESSAGE: &str = "Battery must be at least 50%, or at least 30% with external power";

fn inhibit_shutdown() -> Result<OwnedFd, &'static str> {
    let bus = Bus::open(false).ok_or("System logind connection required before changing boot storage")?;
    let mut request = bus.request(LOGIN, PATH, MANAGER, c"Inhibit")
        .ok_or("Cannot create logind inhibitor request")?;
    for value in [c"shutdown:sleep", c"Uke kernel update", c"Writing and verifying boot storage", c"block"] {
        request.append_string(value).ok_or("Cannot encode logind inhibitor request")?;
    }
    let mut reply = bus.send(&request, TIMEOUT).filter(|reply| reply.signature_is(c"h"))
        .ok_or("A logind shutdown/sleep inhibitor is required before changing boot storage")?;
    let retained = reply.owned_fd().map_err(|_| "Cannot retain the shutdown inhibitor")?;
    require(reply.at_end(), "Unexpected shutdown inhibitor response")?;

    for property in [c"PreparingForShutdown", c"PreparingForSleep"] {
        let preparing = bus.property(LOGIN, PATH, MANAGER, property, b'b', TIMEOUT)
            .and_then(|value| value.as_bool());
        require(preparing == Some(false), "A shutdown or sleep is in progress or could not be ruled out")?;
    }
    Ok(retained)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PowerPolicy { Automatic, Manual }

fn power_ready(sys: &Path, policy: PowerPolicy) -> Result<bool, String> {
    let mut battery = None;
    let mut external = false;
    for supply in fs::read_dir(sys).map_err(|error| error.to_string())? {
        let supply = supply.map_err(|error| error.to_string())?.path();
        if text(&supply.join("type"), 128)? == "Battery\n" {
            require(battery.is_none(), "Multiple power supplies claim to be the battery")?;
            let value = text(&supply.join("capacity"), 64)?;
            battery = Some(decimal(value.trim_ascii_end())?);
        } else if policy == PowerPolicy::Manual && !external {
            external = text(&supply.join("online"), 64).as_deref() == Ok("1\n");
        }
    }
    Ok(battery.is_some_and(|value| match policy {
        PowerPolicy::Automatic => (20..=100).contains(&value),
        PowerPolicy::Manual => (50..=100).contains(&value) || (30..50).contains(&value) && external,
    }))
}

pub(super) fn staging_power_ready() -> Result<bool, String> {
    power_ready(Path::new("/sys/class/power_supply"), PowerPolicy::Automatic)
}

pub(super) fn fallback_power(sys: &Path, critical: bool) -> bool {
    if power_ready(sys, PowerPolicy::Manual).unwrap_or(false) { return true; }
    if !critical { return false; }
    // Only the verified metadata return may use this independent power source.
    let usb = sys.join("ucsi-source-psy-pmic_glink.ucsi.01");
    text(&usb.join("type"), 128).as_deref() == Ok("USB\n")
        && text(&usb.join("online"), 64).as_deref() == Ok("1\n")
}

pub(super) struct ProtectedWrite {
    _signals: CriticalSignals,
    _inhibitor: OwnedFd,
}

impl ProtectedWrite {
    fn reserve(state: &Directory, reserve: u64) -> Result<(), String> {
        let mut capacity = MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::fstatvfs(state.raw_fd(), capacity.as_mut_ptr()) } != 0 {
            return Err("Cannot verify available durable storage".into());
        }
        let capacity = unsafe { capacity.assume_init() };
        let available = u128::from(capacity.f_bavail) * u128::from(capacity.f_frsize);
        require(available > u128::from(reserve) && (capacity.f_files == 0 || capacity.f_favail > 0),
            "Insufficient durable storage space")?;
        Ok(())
    }

    pub(super) fn admit_staging(state: &Directory, reserve: u64, policy: PowerPolicy) -> Result<(), Error> {
        Self::reserve(state, reserve)?;
        if !power_ready(Path::new("/sys/class/power_supply"), policy)? {
            return Err(Error::StagingPowerDeferred);
        }
        Ok(())
    }

    pub(super) fn begin(state: &Directory, reserve: u64) -> Result<Self, String> {
        require(power_ready(Path::new("/sys/class/power_supply"), PowerPolicy::Manual)?, STAGING_POWER_MESSAGE)?;
        Self::reserve(state, reserve)?;
        Self::hold()
    }

    pub(super) fn hold() -> Result<Self, String> {
        let inhibitor = inhibit_shutdown()?;
        let signals = CriticalSignals::block()?;
        Ok(Self { _signals: signals, _inhibitor: inhibitor })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install_profile::stored::tests::Scratch;

    #[test]
    fn automatic_staging_requires_one_valid_battery_at_twenty_percent() {
        let scratch = Scratch::new();
        let battery = scratch.0.join("battery");
        let usb = scratch.0.join("usb");
        fs::create_dir(&usb).unwrap();
        fs::write(usb.join("type"), "USB\n").unwrap();
        fs::write(usb.join("online"), "1\n").unwrap();
        let ready = || power_ready(&scratch.0, PowerPolicy::Automatic);
        assert_eq!(ready(), Ok(false));
        fs::create_dir(&battery).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        assert!(ready().is_err());
        for power in ["0\n", "1\n"] {
            fs::write(usb.join("online"), power).unwrap();
            for (level, expected) in [(0, false), (19, false), (20, true), (21, true),
                                      (29, true), (49, true), (100, true), (101, false)] {
                fs::write(battery.join("capacity"), format!("{level}\n")).unwrap();
                assert_eq!(ready(), Ok(expected), "level {level}, USB {power}");
            }
        }
        fs::write(battery.join("capacity"), "unknown\n").unwrap();
        assert!(ready().is_err());
        fs::write(battery.join("capacity"), "20\n").unwrap();
        assert!(!fallback_power(&scratch.0, false));
        fs::write(usb.join("type"), "Battery\n").unwrap();
        fs::write(usb.join("capacity"), "100\n").unwrap();
        assert!(ready().is_err());
    }

    #[test]
    fn requires_one_valid_battery_and_external_power_below_half_charge() {
        let scratch = Scratch::new();
        let battery = scratch.0.join("battery");
        let usb = scratch.0.join("usb");
        fs::create_dir(&battery).unwrap();
        fs::create_dir(&usb).unwrap();
        fs::write(battery.join("type"), "Battery\n").unwrap();
        fs::write(usb.join("type"), "USB\n").unwrap();
        let check = |percent, power, expected| {
            fs::write(battery.join("capacity"), percent).unwrap();
            fs::write(usb.join("online"), power).unwrap();
            assert_eq!(power_ready(&scratch.0, PowerPolicy::Manual), Ok(expected));
        };
        check("49\n", "0\n", false);
        check("50\n", "0\n", true);
        check("29\n", "1\n", false);
        check("30\n", "1\n", true);
        check("100\n", "0\n", true);
        check("101\n", "1\n", false);
        fs::write(usb.join("type"), "Battery\n").unwrap();
        fs::write(usb.join("capacity"), "100\n").unwrap();
        assert!(power_ready(&scratch.0, PowerPolicy::Manual).is_err());
    }

    #[test]
    fn allows_independent_power_only_for_critical_metadata_return() {
        let scratch = Scratch::new();
        let power = scratch.0.join("ucsi-source-psy-pmic_glink.ucsi.01");
        fs::create_dir(&power).unwrap();
        fs::write(power.join("type"), "USB\n").unwrap();
        fs::write(power.join("online"), "1\n").unwrap();
        assert!(!fallback_power(&scratch.0, false));
        assert!(fallback_power(&scratch.0, true));
        fs::write(power.join("online"), "0\n").unwrap();
        assert!(!fallback_power(&scratch.0, true));
    }
}
