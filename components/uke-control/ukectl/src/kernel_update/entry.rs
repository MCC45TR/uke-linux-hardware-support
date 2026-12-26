// SPDX-License-Identifier: MIT
// Retains the installed updater command and the DNF and systemd contracts.

use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::boot_notice::{self, Outcome};
use crate::install_profile::{clock_synchronized, inspect_root, stored::Directory, Filesystem, Profile};
use crate::process::capture_stdout;

use super::{acceptance, boot_image, bundle, development, device, fallback, firmware, guard, health, health_watch, in_place, manual, package,
    policy, policy_store, slot, staging};
use super::acceptance::Error;
use super::policy::{Rollback, SeamlessStage};
use super::record::Record;
use super::shared;
use super::transaction::{release_token, require, Phase, Slot};

type Result<T> = std::result::Result<T, Error>;
const STATE: &str = "/var/lib/senemos/kernel-update";
const ROOT: &str = "/usr/lib/senemos";
const BUNDLES: &str = "/usr/lib/senemos/kernel-updates";
const USAGE: &str = "Usage: uke-kernel-update check|apply|check-current|apply-current|check-trial|replace-trial|check-restore-current|restore-current|transaction BUNDLE | select-slot|check-select-slot a|b|next RELEASE | import-oem-video RELEASE | boot | accept | accept-notified BOOT_ID | fallback | auto | check-auto | check-oem-video | migrate-automatic-policy | enable-seamless-policy";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Update {
    Default,
    Current,
    Restore,
    Development,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fallback<'a> {
    Immediate,
    Watch,
    Notified(&'a OsStr),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command<'a> {
    Derive(&'a Path, &'a Path, Slot),
    Rollback(Option<Rollback>),
    Select(&'a OsStr, &'a OsStr, bool),
    Migrate(bool),
    Auto { preview: bool, transaction: Option<&'a Path> },
    Update(Update, &'a Path, bool),
    Accept(Option<&'a OsStr>),
    Boot(bool),
    BootStage,
    Fallback(Fallback<'a>),
    Video(Option<&'a OsStr>),
}

fn parse(args: &[OsString]) -> std::result::Result<Command<'_>, &'static str> {
    let action = args.first().and_then(|action| action.to_str()).unwrap_or_default();
    if action == "derive-slot-image" {
        let [_, input, output, slot] = args else { return Err("Usage: uke-kernel-update derive-slot-image INPUT OUTPUT a|b") };
        let slot = match slot.to_str() {
            Some("a") => Slot::A,
            Some("b") => Slot::B,
            _ => return Err("Usage: uke-kernel-update derive-slot-image INPUT OUTPUT a|b"),
        };
        return Ok(Command::Derive(Path::new(input), Path::new(output), slot));
    }
    if action == "rollback-policy" {
        return match args {
            [_, status] if status == "status" => Ok(Command::Rollback(None)),
            [_, set, mode] if set == "set" => Ok(Command::Rollback(Some(Rollback::parse(mode.to_str().unwrap_or_default())?))),
            _ => Err("Usage: uke-kernel-update rollback-policy status | set enforced|permissive|off"),
        };
    }
    let parsed = match (action, args) {
        ("select-slot" | "check-select-slot", [_, slot, release]) => Command::Select(slot, release, action == "select-slot"),
        ("enable-seamless-policy" | "migrate-automatic-policy", [_]) => Command::Migrate(action == "enable-seamless-policy"),
        ("transaction", [_, path]) => Command::Auto { preview: false, transaction: Some(Path::new(path)) },
        ("auto" | "check-auto", [_]) => Command::Auto { preview: action == "check-auto", transaction: None },
        ("check" | "apply", [_, path]) => Command::Update(Update::Default, Path::new(path), action == "apply"),
        ("check-current" | "apply-current", [_, path]) => Command::Update(Update::Current, Path::new(path), action == "apply-current"),
        ("check-restore-current" | "restore-current", [_, path]) => Command::Update(Update::Restore, Path::new(path), action == "restore-current"),
        ("check-trial" | "replace-trial", [_, path]) => Command::Update(Update::Development, Path::new(path), action == "replace-trial"),
        ("accept", [_]) => Command::Accept(None),
        ("accept-notified", [_, boot]) => Command::Accept(Some(boot)),
        ("boot" | "boot-watch", [_]) => Command::Boot(action == "boot-watch"),
        ("boot-stage", [_]) => Command::BootStage,
        ("fallback", [_]) => Command::Fallback(Fallback::Immediate),
        ("fallback-watch", [_]) => Command::Fallback(Fallback::Watch),
        ("fallback-notified", [_, boot]) => Command::Fallback(Fallback::Notified(boot)),
        ("check-oem-video", [_]) => Command::Video(None),
        ("import-oem-video", [_, release]) => Command::Video(Some(release)),
        _ => return Err(USAGE),
    };
    Ok(parsed)
}

fn reviewed_release(path: &Path) -> std::result::Result<&str, &'static str> {
    const INVALID: &str = "Only installed package bundle directories are accepted";
    let release = path.file_name().and_then(OsStr::to_str).filter(|release| release_token(release)).ok_or(INVALID)?;
    require(path.as_os_str() == Path::new(BUNDLES).join(release).as_os_str(), INVALID)?;
    Ok(release)
}

fn shared_operation<'a>(command: Command<'a>, notified: Option<&'a str>) -> Result<Option<shared::Operation<'a>>> {
    use shared::Operation::{Confirm, Return, Stage};
    Ok(Some(match command {
        Command::Auto { preview, transaction } => Stage {
            release: transaction.map(reviewed_release).transpose()?, preview, automatic: true,
        },
        Command::BootStage => Stage { release: None, preview: false, automatic: true },
        Command::Update(Update::Default, path, apply) =>
            Stage { release: Some(reviewed_release(path)?), preview: !apply, automatic: false },
        Command::Accept(_) => Confirm { boot: notified },
        Command::Fallback(Fallback::Watch) | Command::Boot(_) | Command::Migrate(_) => return Ok(None),
        Command::Fallback(_) => Return { boot: notified },
        _ => return Err("Use the shared cohort updater for slot changes on this installation".into()),
    }))
}

fn lock(state: &Directory, wait: bool, automatic: bool) -> Result<File> {
    let lock = state.file(c"lock", libc::O_RDWR | libc::O_CREAT)?;
    let flags = libc::LOCK_EX | if wait { 0 } else { libc::LOCK_NB };
    let start = std::time::Instant::now();
    loop {
        if unsafe { libc::flock(lock.as_raw_fd(), flags) } == 0 {
            return Ok(lock);
        }
        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::Interrupted => continue,
            io::ErrorKind::WouldBlock if automatic && start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(200));
            }
            io::ErrorKind::WouldBlock => return Err("Another kernel update is active. Wait for it to finish and check sudo uke-control update status before rebooting".into()),
            _ => return Err(format!("Cannot acquire kernel update lock: {error}").into()),
        }
    }
}

// Only an implicit RPM trigger or its preview may skip a quarantined
// default. Explicit transactions must never report a different kernel as staged.
fn rejected_default(selected: &str, running: &str, saved: Option<&Record>, transaction: Option<&Path>) -> Result<bool> {
    if let Some(path) = transaction {
        require(reviewed_release(path)? == selected, "Selected boot profile differs from the reviewed kernel transaction")?;
    }
    let Some(saved) = saved else { return Ok(false) };
    if saved.policy.failed.as_deref() != Some(selected) || selected == running { return Ok(false); }
    require(transaction.is_none() && saved.approved && saved.policy.phase == Phase::Stable
        && saved.policy.good_release == running, "Previously failed kernel cannot be activated. Inspect sudo uke-control update status")?;
    Ok(true)
}

fn queue_deferred_staging() -> Result<()> {
    let mut command = std::process::Command::new("/usr/bin/systemctl");
    command.args(["--no-block", "start", "uke-userdata-stage.service"]);
    let (status, _) = capture_stdout(&mut command, Duration::from_secs(5), 4096)?;
    require(status.success(), "Cannot schedule deferred kernel staging")?;
    Ok(())
}

fn journal_automatic_staging(priority: libc::c_int, message: &str) {
    if let Ok(message) = CString::new(message) {
        unsafe { libc::syslog(priority, c"Uke automatic kernel staging: %s".as_ptr(), message.as_ptr()) };
    }
}

fn defer_staging_for_clock() -> Result<()> {
    let message = "Userdata kernel staging deferred until the clock is synchronized";
    println!("{message}");
    journal_automatic_staging(libc::LOG_NOTICE, message);
    let mut command = std::process::Command::new("/usr/bin/systemctl");
    command.args(["--quiet", "is-active", "uke-userdata-accept.service"]);
    let (status, _) = capture_stdout(&mut command, Duration::from_secs(5), 4096)?;
    match status.code() {
        Some(0) => queue_deferred_staging(),
        // The acceptance service already pulls in staging when the normal boot starts it.
        Some(3) => Ok(()),
        _ => Err(format!("Cannot inspect userdata acceptance service: {status}").into()),
    }
}

struct Session<'a> {
    config: &'a Directory,
    state: &'a Directory,
    profile: Profile,
    filesystem: Filesystem,
    cmdline: &'a str,
    release: &'a str,
    boot: &'a str,
}

impl Session<'_> {
    fn mode(&self) -> Result<Rollback> {
        Ok(policy_store::read_rollback(self.config)?)
    }

    fn saved(&self) -> Result<Option<Record>> {
        Ok(Record::load(self.state, c"userdata.state")?)
    }

    fn selected(&self) -> Result<PathBuf> {
        let selected = bundle::selected_userdata_bundle(Path::new(ROOT))?;
        println!("Selected userdata boot bundle: {}", reviewed_release(&selected)?);
        Ok(selected)
    }

    fn bundle(&self, path: &Path, development: bool) -> Result<bundle::Validated> {
        reviewed_release(path)?;
        Ok(bundle::validate(path, Path::new("/usr/lib/modules"), self.profile, self.release, development, package::rpm)?)
    }

    fn inspect_userdata(&self, signed: &bundle::Validated) -> Result<()> {
        boot_image::check_userdata_wrapper(&signed.image, self.filesystem, signed.root_selector.as_deref(),
            policy_store::vrr(self.config)?, slot::super_requested(self.cmdline)?)?;
        Ok(())
    }

    fn pending_development(&self, apply: bool) -> Result<bool> {
        let mode = self.mode()?;
        if mode == Rollback::Enforced { return Ok(false); }
        let Some(saved) = self.saved()? else { return Ok(false) };
        if !policy::pending_development_reboot(mode, &saved.policy, saved.staged_boot.as_deref().unwrap_or(""), self.boot, self.release) {
            return Ok(false);
        }
        let pending = saved.policy.candidate.as_deref().ok_or("Missing pending trial release")?;
        firmware::managed(pending, apply)?;
        println!("A development trial is already recorded in this boot. Automatic staging awaits its reboot.");
        Ok(true)
    }

    fn stage_selected(&self, path: &Path, signed: bundle::Validated, apply: bool, prepare_managed: bool) -> Result<()> {
        let saved = self.saved()?.ok_or("Seamless staging requires protected baseline state")?;
        let mode = self.mode()?;
        let plan = policy::seamless_stage(mode, &saved.policy, saved.staged_boot.as_deref().unwrap_or(""),
            self.boot, self.release, &signed.release)?;
        if !matches!(plan, SeamlessStage::Apply | SeamlessStage::RotateTrial) {
            println!("Seamless policy enabled. Current, pending or older selection needs no additional staging.");
            return Ok(());
        }
        if apply && !clock_synchronized()? {
            return Err(Error::StagingClockDeferred);
        }
        staging::stage(self.config, self.state, staging::Request {
            power: guard::PowerPolicy::Automatic,
            bundle: path, apply, explicit: mode == Rollback::Off, rotate: plan == SeamlessStage::RotateTrial,
        }, signed, |signed, running, apply| {
            firmware::prepare_userdata_stage(&signed.release, running, signed.private_color, apply, prepare_managed)
        })?;
        Ok(())
    }

    fn automatic(&self, path: &Path, preview: bool, transaction: Option<&Path>) -> Result<()> {
        let selected = reviewed_release(path)?;
        if rejected_default(selected, self.release, self.saved()?.as_ref(), transaction)? {
            let current = Path::new(BUNDLES).join(self.release);
            let signed = self.bundle(&current, false)?;
            self.inspect_userdata(&signed)?;
            staging::check_stable(self.state, self.mode()?, self.release, false)?;
            let message = format!("Skipped previously failed kernel {selected}. Verified running kernel {} retained. No slot change.", self.release);
            println!("{message}");
            if !preview { journal_automatic_staging(libc::LOG_WARNING, &message); }
            return Ok(());
        }
        if self.pending_development(false)? { return Ok(()); }
        let mode = self.mode()?;
        let signed = self.bundle(path, mode == Rollback::Off)?;
        let saved = self.saved()?;
        let same_trial = mode == Rollback::Enforced && saved.as_ref().is_some_and(|saved|
            saved.is_same_boot_trial(self.boot, self.release, &signed.release));
        self.inspect_userdata(&signed)?;
        let previous = Path::new(BUNDLES).join(self.release);
        if same_trial {
            // Preserve the pending trial and verify its image and selection without writing.
            firmware::managed(&signed.release, false)?;
            return self.stage_selected(path, signed, false, false);
        }
        if path == previous {
            firmware::managed(&signed.release, !preview)?;
        }
        if saved.is_some_and(|saved| saved.policy.phase == Phase::Stable) {
            let permit_missing = mode == Rollback::Off && !previous.try_exists()?;
            if !permit_missing && path != previous {
                self.bundle(&previous, false)?;
            }
            staging::check_stable(self.state, mode, self.release, permit_missing)?;
        } else {
            if path != previous { firmware::managed(self.release, !preview)?; }
            let initial = (path == previous).then_some(&signed);
            acceptance::accept(self.config, self.state, !preview, false, None, initial)?;
        }
        if path == previous {
            println!("Installed userdata kernel already running. No slot update.");
            return Ok(());
        }
        self.stage_selected(path, signed, !preview, true)
    }

    fn boot_accept(&self) -> Result<()> {
        if self.pending_development(false)? { return Ok(()); }
        let running = self.bundle(&Path::new(BUNDLES).join(self.release), false)?;
        firmware::managed_boot(self.release, true)?;
        acceptance::accept(self.config, self.state, true, true, None, Some(&running))?;
        Ok(())
    }

    fn boot_stage(&self) -> Result<()> {
        if !policy_store::automatic(self.config, self.state, self.profile)? || self.pending_development(false)? {
            return Ok(());
        }
        let selected = self.selected()?;
        let release = reviewed_release(&selected)?;
        if release == self.release {
            let running = self.bundle(&selected, false)?;
            self.inspect_userdata(&running)?;
            return Ok(());
        }
        if self.saved()?.is_some_and(|saved| saved.policy.failed.as_deref() == Some(release)) {
            println!("Previously rejected kernel remains blocked for automatic boot staging");
            return Ok(());
        }
        require(!policy_store::critical_active(self.state, self.release, self.boot)?,
            "Boot health monitor reported a critical failure")?;
        if let Err(failure) = health::platform(Path::new("/"), &mut false) {
            if failure.critical() { return Err(failure.reason().into()); }
        }
        let signed = self.bundle(&selected, false)?;
        self.inspect_userdata(&signed)?;
        self.stage_selected(&selected, signed, true, true)
    }

    fn update(&self, path: &Path, operation: Update, apply: bool) -> Result<()> {
        reviewed_release(path)?;
        let root = self.profile;
        if operation != Update::Default {
            require(root == Profile::Userdata, "Current-slot mode is specific to the userdata profile")?;
        }
        match (operation, root) {
            (Update::Default, Profile::Userdata) => {
                let signed = self.bundle(path, self.mode()? == Rollback::Off)?;
                staging::stage(self.config, self.state, staging::Request {
                    bundle: path, apply, explicit: true, rotate: false, power: guard::PowerPolicy::Manual,
                },
                    signed, |signed, running, apply| {
                        firmware::managed(&signed.release, apply)?;
                        firmware::color(&signed.release, running, signed.private_color, apply)?;
                        Ok(())
                    })?;
            }
            (Update::Development, _) => development::replace(self.config, self.state, path, apply)?,
            (operation, _) => {
                let in_place = match operation {
                    Update::Default => in_place::Operation::LinuxRoot,
                    Update::Current => in_place::Operation::Current,
                    Update::Restore => in_place::Operation::Restore,
                    Update::Development => unreachable!("development uses the paired-slot path"),
                };
                in_place::update(self.state, self.config, path, in_place, apply)?;
            }
        }
        Ok(())
    }
}

fn execute(command: Command<'_>) -> Result<()> {
    match command {
        Command::Derive(input, output, slot) => return Ok(boot_image::derive_slot_file(input, output, slot)?),
        Command::Rollback(setting) => {
            print!("{}", policy_store::rollback_report(setting)?);
            return Ok(());
        }
        _ => (),
    }
    require(unsafe { libc::geteuid() } == 0, "Root privileges are required")?;
    let notified = match command {
        Command::Accept(Some(boot)) | Command::Fallback(Fallback::Notified(boot)) => {
            Some(boot.to_str().filter(|boot| boot_notice::valid_boot_id(boot)).ok_or("Invalid notification boot identity")?)
        }
        _ => None,
    };
    if !device::board(Path::new("/")) {
        if matches!(command, Command::Auto { preview: false, .. } | Command::Migrate(_)) { return Ok(()); }
        return Err("Exact Uke/SM7675 identity required".into());
    }
    let config = Directory::open(Path::new("/etc/senemos"), false)?;
    let mode = policy_store::read_rollback(&config)?;
    if matches!(command, Command::Fallback(Fallback::Notified(_))) {
        require(mode == Rollback::Enforced, "Automatic fallback is no longer scheduled for this notification")?;
    }
    if mode == Rollback::Off && matches!(command, Command::Accept(None) | Command::Fallback(_)) {
        println!("Rollback mode off. Automatic acceptance or fallback skipped.");
        return Ok(());
    }
    let cmdline = device::text(Path::new("/proc/cmdline"), 8192)?;
    let state_partition = shared::state_partition()?;
    let profile = if crate::install_profile::unified::requested(cmdline.as_bytes()) {
        require(state_partition.is_some(), "Unified updates require a registered shared boot layout")?;
        inspect_root()?.1
    } else {
        device::root_profile(&cmdline)?
    };
    if let Some(shared_state) = state_partition {
        if profile != Profile::Linux {
            return Err("Shared boot storage is present but Fedora is not using its registered Linux root".into());
        }
        if mode == Rollback::Off && matches!(command, Command::Accept(_)) {
            return Ok(());
        }
        let Some(operation) = shared_operation(command, notified)? else { return Ok(()) };
        if operation.automatic() {
            let state = Directory::open(Path::new(STATE), true)?;
            if !policy_store::automatic(&config, &state, profile)? {
                println!("Automatic boot activation is disabled by the selected profile policies.");
                return Ok(());
            }
        }
        return shared::perform(operation, &shared_state);
    }
    if let Command::Select(slot, release, apply) = command {
        require(profile == Profile::Userdata, "Manual A/B selection requires the proven userdata profile")?;
        return Ok(manual::select_existing(slot.to_str().unwrap_or_default(), release.to_str().unwrap_or_default(), apply)?);
    }
    if let Command::Migrate(enable) = command {
        if profile != Profile::Userdata { return Ok(()); }
        let state = Directory::open(Path::new(STATE), true)?;
        if enable {
            let changed = policy_store::enable_seamless(&config, &state)?;
            println!("{}", if changed { "Seamless update policy enabled. Local rollback choice preserved." }
                else { "Seamless update policy already enabled. Local rollback choice preserved." });
        } else {
            bundle::selected_userdata_bundle(Path::new(ROOT))?;
            let changed = policy_store::migrate(&config, &state)?;
            println!("{}", if changed { "Legacy image automatic-update policy enabled once. Existing A/B validation remains required." }
                else { "Automatic-update migration already recorded or custom policy retained." });
        }
        return Ok(());
    }
    if profile == Profile::Linux {
        match command {
            Command::Auto { preview: false, transaction: None } => return Ok(()),
            Command::Update(Update::Default, ..) | Command::Auto { preview: false, transaction: Some(_), .. } => (),
            Command::Auto { preview: true, .. } => return Err("Automatic preflight is specific to the userdata profile".into()),
            _ => return Err("Operation is specific to a userdata A/B installation".into()),
        }
    }
    let state = Directory::open(Path::new(STATE), true)?;
    if unsafe { libc::fchmod(state.raw_fd(), 0o700) } != 0 {
        return Err("Cannot protect update state".into());
    }
    if let Command::Auto { preview, .. } = command {
        if !preview && profile == Profile::Userdata && !policy_store::ready(&state)? {
            policy_store::migrate(&config, &state)?;
        }
        if !policy_store::automatic(&config, &state, profile)? && !preview {
            println!("Automatic boot activation is disabled by the selected profile policies.");
            return Ok(());
        }
    }
    let (mounted, observed) = inspect_root()?;
    require(mounted.writable && observed == profile, "Writable root must match the selected physical profile")?;
    let release = device::running_release()?;
    let boot = device::boot_id()?;
    let watch_fallback = command == Command::Fallback(Fallback::Watch);
    let wait = if watch_fallback && mode == Rollback::Enforced { health_watch::await_notice(&boot, &release) }
        else { health_watch::Wait::Fallback };
    if wait == health_watch::Wait::Approved { return Ok(()); }
    let session = Session { config: &config, state: &state, profile, filesystem: mounted.filesystem, cmdline: &cmdline, release: &release, boot: &boot };
    if command == Command::BootStage {
        let mut waited_for_clock = false;
        loop {
            let locked = lock(&state, true, false)?;
            let stage = session.boot_stage();
            drop(locked);
            match stage {
                Err(Error::StagingPowerDeferred) => {
                    println!("Userdata kernel staging deferred until battery reaches 20%");
                    health_watch::wait_for_staging_power()?;
                }
                Err(Error::StagingClockDeferred) => {
                    if waited_for_clock || !firmware::wait_for_staging_clock()? {
                        println!("Userdata kernel remains unstaged because the clock is unsynchronized");
                        return Ok(());
                    }
                    waited_for_clock = true;
                }
                other => return other,
            }
        }
    }
    let locked = lock(&state, watch_fallback, matches!(command, Command::Auto { .. }))?;
    match command {
        Command::Auto { preview, transaction } => {
            if profile == Profile::Userdata {
                let selected = session.selected()?;
                match session.automatic(&selected, preview, transaction) {
                    Err(Error::StagingPowerDeferred) if !preview => {
                        queue_deferred_staging()?;
                        println!("Userdata kernel staging deferred until battery reaches 20%");
                    }
                    Err(Error::StagingClockDeferred) if !preview => defer_staging_for_clock()?,
                    result => result?,
                }
            } else {
                let explicit = transaction.ok_or("Missing transaction bundle")?;
                session.update(explicit, Update::Default, true)?;
            }
        }
        Command::Update(operation, path, apply) => session.update(path, operation, apply)?,
        Command::Boot(watch) => {
            session.boot_accept()?;
            if watch {
                drop(locked);
                health_watch::monitor(&config, &state, &release, &boot).map_err(Error::Health)?;
            } else {
                session.boot_stage()?;
            }
        }
        Command::Accept(_) => {
            let running = session.bundle(&Path::new(BUNDLES).join(&release), false)?;
            firmware::managed_boot(&release, false)?;
            acceptance::accept(&config, &state, true, false, notified, Some(&running))?;
        }
        Command::Fallback(kind) => {
            if matches!(kind, Fallback::Notified(_)) {
                require(policy_store::read_rollback(&config)? == Rollback::Enforced && notified == Some(boot.as_str())
                    && boot_notice::current_outcome(&boot, &release) == Some(Outcome::RollbackPending),
                    "Notification no longer matches a pending automatic fallback")?;
            }
            fallback::fallback(&config, &state, wait == health_watch::Wait::Critical)?;
        }
        Command::Video(None) => firmware::video_check()?,
        Command::Video(Some(target)) => {
            let target = target.to_str().filter(|target| release_token(target)).ok_or("Invalid firmware release")?;
            session.bundle(&Path::new(BUNDLES).join(target), mode == Rollback::Off)?;
            firmware::import_video(target, &release, true)?;
            firmware::preserve_clock()?;
        }
        _ => unreachable!("command has already returned"),
    }
    Ok(())
}

pub fn run() -> u8 {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let result = parse(&arguments).map_err(Error::from).and_then(execute);
    if matches!(arguments.first().and_then(|arg| arg.to_str()), Some("auto" | "transaction" | "apply")) {
        crate::plymouth::events::kernel(if result.is_ok() { "staged" } else { "failed" });
    }
    let (status, message) = match result {
        Ok(()) => return 0,
        Err(Error::Health(failure)) => (78, format!("trial health rejected: {}; accepted rollback retained", failure.reason())),
        Err(Error::Operation(error)) => (1, error),
        Err(Error::StagingPowerDeferred) => (1, guard::STAGING_POWER_MESSAGE.into()),
        Err(Error::StagingClockDeferred) => (1, "NTP synchronization required before staging a new signed kernel".into()),
    };
    if matches!(arguments.as_slice(), [action] if action == "auto") {
        journal_automatic_staging(libc::LOG_ERR, &message);
    }
    eprintln!("uke-kernel-update: {message}");
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_default_never_authorizes_a_trial_or_an_explicit_transaction() {
        let good = "7.3.9-9-unstable";
        let failed = "7.3.9-42-unstable";
        let mut saved = Record::decode(format!("format=1\ngood_slot=0\ngood_release={good}\ngood_image={}\nphase=stable\ncandidate=-\ncandidate_image=-\nfailed={failed}\nstaged_boot_id=-\n", "a".repeat(64)).as_bytes()).unwrap();
        let target = Path::new(BUNDLES).join(failed);
        assert!(rejected_default(failed, good, Some(&saved), None).unwrap());
        assert!(!rejected_default("7.3.9-44-unstable", good, Some(&saved), None).unwrap());
        assert!(rejected_default(failed, good, Some(&saved), Some(&target)).is_err());
        assert!(rejected_default(good, good, Some(&saved), Some(&target)).is_err());
        assert!(rejected_default(failed, "7.3.9-8-unstable", Some(&saved), None).is_err());
        saved.approved = false;
        assert!(rejected_default(failed, good, Some(&saved), None).is_err());
    }

    #[test]
    fn shared_route_skips_legacy_watches_and_refuses_legacy_slot_writes() {
        let release = "7.3.8-32-unstable";
        let path = Path::new("/usr/lib/senemos/kernel-updates").join(release);
        assert_eq!(
            shared_operation(Command::Auto { preview: false, transaction: Some(&path) }, None).unwrap(),
            Some(shared::Operation::Stage { release: Some(release), preview: false, automatic: true })
        );
        assert_eq!(shared_operation(Command::Fallback(Fallback::Watch), None).unwrap(), None);
        assert_eq!(shared_operation(Command::Boot(true), None).unwrap(), None);
        for kind in [Update::Current, Update::Restore, Update::Development] {
            assert!(shared_operation(Command::Update(kind, &path, true), None).is_err());
        }
        assert!(shared_operation(Command::Select(OsStr::new("b"), OsStr::new(release), true), None).is_err());
    }

    #[test]
    fn parses_retained_systemd_dnf_and_operator_commands() {
        let parse = |values: &[&str]| {
            let arguments: Vec<_> = values.iter().copied().map(OsString::from).collect();
            parse(&arguments).map(|command| format!("{command:?}"))
        };
        for values in [
            &["boot-watch"][..], &["boot-stage"], &["fallback-watch"], &["auto"], &["check-auto"], &["transaction", "/bundle"],
            &["enable-seamless-policy"], &["migrate-automatic-policy"], &["accept-notified", "boot-id"],
            &["fallback-notified", "boot-id"], &["check-trial", "/bundle"], &["replace-trial", "/bundle"],
            &["check-restore-current", "/bundle"], &["restore-current", "/bundle"], &["check-current", "/bundle"],
            &["apply-current", "/bundle"], &["check-select-slot", "next", "release"], &["select-slot", "b", "release"],
            &["check-oem-video"], &["import-oem-video", "release"], &["derive-slot-image", "/in", "/out", "a"],
            &["rollback-policy", "status"], &["rollback-policy", "set", "off"],
        ] {
            assert!(parse(values).is_ok(), "{values:?}");
        }
        assert_eq!(parse(&["transaction"]), Err(USAGE));
        assert_eq!(parse(&["boot", "/bundle"]), Err(USAGE));
        assert!(parse(&["derive-slot-image", "/in", "/out", "next"]).is_err());
        assert!(parse(&["rollback-policy", "set", "disabled"]).is_err());
        assert_eq!(reviewed_release(Path::new("/usr/lib/senemos/kernel-updates/7.3.6-48-unstable")), Ok("7.3.6-48-unstable"));
        for path in ["/usr/lib/senemos/kernel-updates/../x", "/usr/lib/senemos/kernel-updates//x",
            "usr/lib/senemos/kernel-updates/x", "/usr/lib/senemos/kernel-updates/x/"]
        {
            assert!(reviewed_release(Path::new(path)).is_err());
        }
    }
}
