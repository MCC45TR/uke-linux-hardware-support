// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use super::{clock_floor, configuration, counter_clock, counter_platform, platform, rtc_platform, secure_rtc, Profile, STAGING_CLOCK_DEFERRED_STATUS};
use super::clock_floor::Timestamp;
use super::stored::Directory;

const STATE: &str = "/var/lib/senemos/installation";
const UNKNOWN: &[u8] = b"format=1\nroot=unknown\n";
const USAGE: &str = "Usage: uke-install-profile initialize|reconcile|status|check|grow|clock-save|clock-save-required|clock-restore|clock-counter-check|rtc-sync|rtc-check";

#[derive(Debug, Eq, PartialEq)]
enum Action {
    Initialize,
    Reconcile,
    Status,
    Check,
    Grow,
    ClockSave,
    ClockSaveRequired,
    ClockSaveForStage,
    ClockRestore,
    CounterCheck,
    RtcSync,
    RtcCheck,
}

fn parse_action(mut arguments: impl Iterator<Item = OsString>) -> io::Result<(Action, String)> {
    let Some(action) = arguments.next().filter(|_| arguments.next().is_none()) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE));
    };
    let action = action.into_string().map_err(|_| io::Error::other("Unknown profile operation"))?;
    let operation = match action.as_str() {
        "initialize" => Action::Initialize,
        "reconcile" => Action::Reconcile,
        "status" => Action::Status,
        "check" => Action::Check,
        "grow" => Action::Grow,
        "clock-save" => Action::ClockSave,
        "clock-save-required" => Action::ClockSaveRequired,
        "clock-save-for-stage" => Action::ClockSaveForStage,
        "clock-restore" => Action::ClockRestore,
        "clock-counter-check" => Action::CounterCheck,
        "rtc-sync" => Action::RtcSync,
        "rtc-check" => Action::RtcCheck,
        _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "Unknown profile operation")),
    };
    Ok((operation, action))
}

pub(super) fn exact_board(input: &[u8]) -> bool {
    let Some(compatible) = input.strip_suffix(&[0]) else {
        return false;
    };
    let mut board = false;
    let mut soc = false;
    for name in compatible.split(|byte| *byte == 0) {
        board |= name == b"xiaomi,uke";
        soc |= name == b"qcom,sm7675";
    }
    board && soc
}

fn set_system_time(value: Timestamp) -> io::Result<()> {
    let value: libc::timespec = value.into();
    if unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &value) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn save_counter(state: &Directory) -> bool {
    if !counter_platform::Counter::available() {
        return false;
    }
    let mut store = state;
    match counter_platform::Counter::open().and_then(|mut counter| counter_clock::synchronize(&mut counter, &mut store)) {
        Ok(counter_clock::Outcome::Saved) => {
            println!("Persisted and verified the synchronized PMIC counter anchor; hardware counter and OEM persist unchanged.");
            true
        }
        Ok(_) => false,
        Err(error) => {
            eprintln!("Counter clock anchor deferred: {error}; existing clock-floor path retained.");
            false
        }
    }
}

fn restore_counter(state: &Directory) -> bool {
    if !counter_platform::Counter::available() {
        return false;
    }
    let restore = || -> io::Result<counter_clock::Outcome> {
        let Some(record) = counter_platform::read_record(state)? else {
            return Ok(counter_clock::Outcome::Deferred);
        };
        let mut counter = counter_platform::Counter::open()?;
        counter_clock::restore(record, &mut counter, |_, seconds| set_system_time(Timestamp { seconds, nanos: 0 }))
    };
    match restore() {
        Ok(counter_clock::Outcome::Restored) => {
            println!("Restored startup UTC from the advancing read-only PMIC counter and private synchronized anchor.");
            true
        }
        Ok(_) => false,
        Err(error) => {
            eprintln!("Counter clock restore deferred: {error}; existing clock-floor path retained.");
            false
        }
    }
}

fn clock_save_admission(action: &Action, synchronized: bool) -> io::Result<bool> {
    if synchronized {
        return Ok(true);
    }
    match action {
        Action::ClockSaveRequired => Err(io::Error::other("NTP synchronization required before staging a new signed kernel")),
        Action::ClockSaveForStage => Ok(false),
        _ => Ok(true),
    }
}

fn operate_clock(state: &Directory, action: Action, command: &str) -> io::Result<u8> {
    let sample = clock_floor::sample()?;
    if !clock_save_admission(&action, sample.synchronized)? {
        return Ok(STAGING_CLOCK_DEFERRED_STATUS);
    }
    let changed = if action == Action::ClockRestore {
        let counter_changed = restore_counter(state);
        // Counter qualification waits for a tick. Refresh wall time for the floor comparison.
        clock_floor::restore(state, clock_floor::sample()?, set_system_time)? || counter_changed
    } else {
        let floor_changed = clock_floor::save(state, sample)?;
        save_counter(state) || floor_changed
    };
    let result = if changed { "verified clock state applied" } else { "no clock/state change required" };
    println!("{command}: {result}");
    Ok(0)
}

fn operate_rtc(action: Action) -> io::Result<()> {
    if action == Action::RtcSync && !rtc_platform::requested()? {
        println!("rtc-sync: running kernel has no secure RTC backend; no RTC write");
        return Ok(());
    }
    if action == Action::RtcCheck {
        super::check_rtc()?;
        println!("rtc-check: admitted RTC calendar matches system UTC; no write");
    } else {
        let mut rtc = rtc_platform::Device::open(true)?;
        let outcome = secure_rtc::synchronize(&mut rtc, clock_floor::sample)?;
        println!("{}", match outcome {
            secure_rtc::Outcome::Deferred => "rtc-sync: deferred until NTP-synchronized UTC",
            secure_rtc::Outcome::Correct => "rtc-sync: UTC already correct; no write",
            secure_rtc::Outcome::Written => "rtc-sync: trusted UTC written and read back through the secure RTC backend",
        });
    }
    Ok(())
}

fn inspect_root() -> io::Result<(super::RootMount, Profile)> {
    platform::inspect_root().map_err(io::Error::other)
}

fn grow(state: &Directory) -> io::Result<()> {
    let (root, profile) = inspect_root()?;
    if profile != Profile::Userdata {
        return Err(io::Error::other("Online growth requires the provisioned userdata root"));
    }
    if !root.writable {
        return Err(io::Error::other("Writable root required for online growth"));
    }
    state.grow_once(root.filesystem, || {
        if !Command::new("/usr/lib/systemd/systemd-growfs").arg0("systemd-growfs").arg("/").status()?.success() {
            return Err(io::Error::other("Filesystem growth failed; completion was not recorded"));
        }
        Ok(())
    })?;
    println!("Userdata online growth phase complete; subsequent boots skip this operation.");
    Ok(())
}

fn save_profile(state: &Directory, bytes: &[u8]) -> io::Result<()> {
    state.write(c"profile", c"profile.tmp", bytes)
}

fn reconcile(state: &Directory, action: Action) -> io::Result<()> {
    let installed = state.read(c"profile", 128)?;
    let units = Directory::open(Path::new("/etc/systemd/system"), false)?;
    let profile = if action == Action::Reconcile {
        let (_, observed) = inspect_root()?;
        if let Some(existing) = installed.as_deref().filter(|bytes| *bytes != UNKNOWN) {
            if Profile::parse_state(existing).map_err(io::Error::other)? != observed {
                return Err(io::Error::other("Existing installation profile differs from the observed root"));
            }
        }
        save_profile(state, format!("format=1\nroot={}\n", observed.name()).as_bytes())?;
        observed
    } else if let Some(existing) = installed {
        Profile::parse_state(&existing).map_err(io::Error::other)?
    } else {
        let (_, observed) = match inspect_root() {
            Ok(result) => result,
            Err(_) => {
                save_profile(state, UNKNOWN)?;
                configuration::mask_unit(&units, c"uke-install-profile.service")?;
                return Err(io::Error::other("Root classification refused; classifier disabled. Review the root and explicitly reinitialize."));
            }
        };
        save_profile(state, format!("format=1\nroot={}\n", observed.name()).as_bytes())?;
        observed
    };
    if inspect_root()?.1 != profile {
        return Err(io::Error::other("Installation profile differs from the observed root"));
    }
    let etc = Directory::open(Path::new("/etc"), false)?;
    configuration::reconcile_journal_policy(&etc)?;
    if configuration::repair_default_clock_config(&etc)? {
        println!("Completed the empty default clock configuration with UTC; no RTC access.");
    }
    if action == Action::Reconcile {
        if configuration::repair_persist_context(&etc, || {})? {
            println!("Added the Fedora context to the legacy read-only persist mount; effective on next mount, OEM labels unchanged.");
        }
        if clock_floor::save(state, clock_floor::sample()?)? {
            println!("Persisted the NTP-synchronized clock floor; no RTC access.");
        }
        save_counter(state);
    }
    if profile == Profile::Linux {
        configuration::mask_unit(&units, c"uke-userdata-update.service")?;
        configuration::mask_unit(&units, c"uke-userdata-accept.service")?;
    }
    configuration::mask_unit(&units, c"uke-install-profile.service")?;
    println!("Installation profile: {}; one-time classifier masked. No block device was opened.", profile.name());
    Ok(())
}

fn execute(action: Action, command: &str) -> io::Result<u8> {
    if action != Action::Status {
        let compatible = platform::observation(Path::new("/sys/firmware/devicetree/base/compatible"), 4096)
            .map_err(io::Error::other)?;
        if !exact_board(&compatible) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Exact Uke/SM7675 device required"));
        }
    }
    if action == Action::Check {
        println!("{}", inspect_root()?.1.name());
        return Ok(0);
    }
    if unsafe { libc::geteuid() } != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Root privileges required for system installation state"));
    }
    if matches!(action, Action::RtcSync | Action::RtcCheck) {
        operate_rtc(action)?;
        return Ok(0);
    }
    let state = Directory::open(Path::new(STATE), !matches!(action, Action::Status | Action::CounterCheck))?;
    if action == Action::Status {
        let profile = state.profile()?.ok_or_else(|| io::Error::other("Cannot open profile descriptor"))?;
        println!("{}", profile.name());
        return Ok(0);
    }
    let _lock = state.lock(action == Action::CounterCheck)?;
    match action {
        Action::CounterCheck => {
            let record = counter_platform::read_record(&state)?
                .ok_or_else(|| io::Error::other("Counter clock anchor is not provisioned from trusted UTC"))?;
            counter_clock::check(record, &mut counter_platform::Counter::open()?)?;
            println!("clock-counter-check: private counter anchor and current UTC match; no clock, PMIC or persist write.");
            Ok(())
        }
        Action::ClockSave | Action::ClockSaveRequired | Action::ClockSaveForStage | Action::ClockRestore =>
            return operate_clock(&state, action, command),
        Action::Grow => grow(&state),
        Action::Initialize | Action::Reconcile => reconcile(&state, action),
        _ => unreachable!("device-independent actions exit before opening state"),
    }?;
    Ok(0)
}

pub fn run() -> u8 {
    match parse_action(std::env::args_os().skip(1)).and_then(|(action, command)| execute(action, &command)) {
        Ok(status) => status,
        Err(error) => {
            eprintln!("uke-install-profile: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_internal_staging_can_defer_an_unsynchronized_save() {
        let parsed = parse_action([OsString::from("clock-save-for-stage")].into_iter()).unwrap();
        assert_eq!(parsed.0, Action::ClockSaveForStage);
        assert!(!clock_save_admission(&parsed.0, false).unwrap());
        assert!(clock_save_admission(&parsed.0, true).unwrap());
        assert!(clock_save_admission(&Action::ClockSaveRequired, false).is_err());
        assert!(clock_save_admission(&Action::ClockSave, false).unwrap());
    }

    #[test]
    fn requires_one_known_action_and_complete_exact_board_tokens() {
        let parse = |values: &[&str]| parse_action(values.iter().copied().map(OsString::from));
        assert_eq!(parse(&["clock-counter-check"]).unwrap().0, Action::CounterCheck);
        assert_eq!(parse(&["rtc-check"]).unwrap().0, Action::RtcCheck);
        assert!(parse(&[]).is_err());
        assert!(parse(&["status", "grow"]).is_err());
        assert!(parse(&["rtc-write"]).is_err());
        assert!(exact_board(b"xiaomi,uke\0qcom,sm7675\0qcom,cliffs\0"));
        assert!(!exact_board(b"xiaomi,uke\0qcom,sm7675"));
        assert!(!exact_board(b"xiaomi,uke-alternate\0qcom,sm7675\0"));
        assert!(!exact_board(b"xiaomi,uke\0qcom,sm7675-other\0"));
    }
}
