// SPDX-License-Identifier: MIT
// Ported from the published Uke firmware importer CLI.

use std::ffi::{CStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::sha256::sha256;

use super::fat::Fat;
use super::idle::{require_idle, sysfile};
use super::images::{admitted_auth, admitted_mcu, auth_image, cdsp_family, inspect_auth, mdt_summary, stock_cohort_admitted, validate_cdsp_override};
use super::profiles::{self, qualified_idle_source, unstable_release};
use super::publish::{prepare_managed, publish_family, Families, Family};
use super::stock;
use super::storage::{component, present, read_file, require, trusted, Directory};

const PROFILES: &str = "/usr/share/senemos/uke";
const MODULES: &str = "/usr/lib/modules";
const FIRMWARE: &str = "/usr/lib/firmware";
const USAGE: &str = "Usage: uke-cdsp-pogo-firmware --preflight | --preflight-auth | --inspect-stock | --provision-idle-current | --sync-installed | --prepare-target KERNEL_RELEASE | --verify-target KERNEL_RELEASE | --import KERNEL_RELEASE | --import-auth KERNEL_RELEASE";

fn current_release() -> io::Result<String> {
    let mut value = MaybeUninit::<libc::utsname>::uninit();
    require(unsafe { libc::uname(value.as_mut_ptr()) } == 0, "Cannot identify the current kernel")?;
    let value = unsafe { value.assume_init() };
    Ok(unsafe { CStr::from_ptr(value.release.as_ptr()) }.to_string_lossy().into_owned())
}

fn acquire() -> io::Result<(Family, Vec<u8>)> {
    let (modem, super_partition) = stock::open()?;
    let fat = Fat::new(&modem.file, modem.size)?;
    let cdsp = cdsp_family(&fat)?;
    let mcu = stock::mcu(&super_partition)?;
    require(admitted_mcu(&mcu)?, "MCU identity differs")?;
    Ok((cdsp, mcu))
}

fn stock_admitted() -> io::Result<bool> {
    let (modem, _super_partition) = stock::open()?;
    stock_cohort_admitted(&Fat::new(&modem.file, modem.size)?)
}

fn acquire_auth() -> io::Result<Vec<u8>> {
    let (modem, _super_partition) = stock::open()?;
    auth_image(&Fat::new(&modem.file, modem.size)?)
}

fn inspect() -> io::Result<()> {
    let (modem, super_partition) = stock::open()?;
    let fat = Fat::new(&modem.file, modem.size)?;
    println!("Read-only identity inspection; no unknown image is admitted or published");
    println!("modem.fat-volume bytes={} sha256={}", fat.volume_bytes(), fat.volume_digest()?);
    for name in ["CDSP.MDT", "CDSP_DTB.MDT"] {
        println!("{name} {}", mdt_summary(&fat.image_file(name, 1024 * 1024)?)?);
    }
    let auth = inspect_auth(&fat)?;
    let digest = |bytes: &[u8]| sha256(bytes).map_err(|_| io::Error::other("SHA-256 failed"));
    let admission = if admitted_auth(&auth)? { "yes" } else { "no" };
    println!("devauth.joined bytes={} sha256={} admitted={admission}", auth.len(), digest(&auth)?);
    let mcu = stock::mcu(&super_partition)?;
    println!("MCU_Upgrade.bin bytes={} sha256={} admitted=yes", mcu.len(), digest(&mcu)?);
    Ok(())
}

fn import(release: &str, auth: bool) -> io::Result<()> {
    require(component(release) && unstable_release(release), "Firmware candidates require an -unstable kernel ABI")?;
    require(release != current_release()?, "Only a non-running kernel may receive firmware")?;
    require(Path::new(MODULES).join(release).is_dir(), "Target kernel modules are not installed")?;
    let destination = Path::new(FIRMWARE).join(release).join("qcom/uke");
    if auth {
        let bytes = acquire_auth()?;
        publish_family(&destination, c"pogo-auth", &Family::from([("devauth.mbn".into(), bytes)]))?;
        println!("Verified and published the device-local Uke authentication image for {release}; source partitions stayed read-only; no TA was loaded");
    } else {
        let (cdsp, mcu) = acquire()?;
        publish_family(&destination, c"cdsp", &cdsp)?;
        publish_family(&destination, c"nanosic", &Family::from([("MCU_Upgrade.bin".into(), mcu)]))?;
        println!("Verified and published device-local CDSP and MCU firmware for {release}; source partitions stayed read-only; no DSP or MCU was started");
    }
    Ok(())
}

fn lock() -> io::Result<File> {
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false)
        .mode(0o600).custom_flags(libc::O_NOFOLLOW).open("/run/lock/uke-cdsp-pogo-firmware.lock")?;
    trusted(&lock, 0, false)?;
    require(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0, "Another firmware preparation is running")?;
    Ok(lock)
}

fn sync(target: Option<&str>, verify_only: bool) -> io::Result<()> {
    require(unsafe { libc::geteuid() == 0 && libc::getuid() == 0 }, "Administrator authentication is required")?;
    let _lock = lock()?;
    let current = current_release()?;
    let load = |release: &str| profiles::profile(Path::new(PROFILES), release, present, read_file);
    let modules = Path::new(MODULES);
    let verify_module = |release: &str| Directory::open(&modules.join(release), false).map(|_| ());
    let targets = match target.filter(|target| !target.is_empty()) {
        Some(release) => {
            verify_module(release)?;
            vec![load(release)?.ok_or_else(|| io::Error::other("No supported installed CDSP/pogo profile"))?]
        }
        None => {
            let entries = fs::read_dir(PROFILES)?.map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()));
            profiles::targets(entries, &current, |release| present(&modules.join(release)), verify_module, load)?
        }
    };
    if targets.is_empty() { return Ok(()); }
    // CDSP and pogo firmware are optional. A stock build outside the admitted
    // cohorts publishes nothing, and boot acceptance continues without them.
    if !stock_admitted()? {
        println!("Stock CDSP firmware is not an admitted cohort; managed CDSP and pogo firmware left unprovisioned; no DSP, MCU or TA started");
        return Ok(());
    }
    let idle = || require_idle(Path::new("/sys"), Path::new("/dev"), |path| sysfile(path, 64));
    let root = Path::new(FIRMWARE);
    if !verify_only {
        for profile in targets.iter().filter(|profile| profile.release == current) {
            let parent = root.join(&profile.release).join("qcom/uke");
            if !present(&parent.join("cdsp"))? || !present(&parent.join("nanosic"))? || !present(&parent.join("pogo-auth"))? {
                require(qualified_idle_source(profile), "Current-kernel additions require an exact qualified source")?;
                idle()?;
            }
        }
    }
    let (cdsp, mcu) = acquire()?;
    let authentication = acquire_auth()?;
    let families: Families = [(c"cdsp", cdsp), (c"nanosic", Family::from([("MCU_Upgrade.bin".into(), mcu)])),
        (c"pogo-auth", Family::from([("devauth.mbn".into(), authentication)]))];
    let mut failed = false;
    for profile in targets {
        let overlay = root.join("updates").join(&profile.release).join("qcom/uke/cdsp");
        if present(&overlay)? {
            validate_cdsp_override(&Directory::open(&overlay, false)?)?;
        }
        match prepare_managed(&profile, &current, root, &families, idle, verify_only) {
            Ok(added) => {
                let operation = if added { "prepared" } else { "verified" };
                println!("{}: exact local firmware {operation}; no DSP, MCU or TA started", profile.release);
            }
            Err(error) => { eprintln!("{}: {error}", profile.release); failed = true; }
        }
    }
    require(!failed, "One or more managed firmware families were refused")
}

fn run(args: &[OsString]) -> io::Result<()> {
    match args {
        [command] if command == "--preflight" => {
            acquire()?;
            println!("Verified device-local CDSP metadata/split files and exact MCU image; no files were published or devices started");
            Ok(())
        }
        [command] if command == "--preflight-auth" => {
            acquire_auth()?;
            println!("Verified the exact reconstructed device-local Uke authentication image; no file was published or TA loaded");
            Ok(())
        }
        [command] if command == "--inspect-stock" => inspect(),
        [command] if command == "--provision-idle-current" => sync(Some(&current_release()?), false),
        [command] if command == "--sync-installed" => sync(None, false),
        [command, release] if command == "--prepare-target" || command == "--verify-target" => {
            sync(Some(&release.to_string_lossy()), command == "--verify-target")
        }
        [command, path] if command == "--verify-cdsp-overlay" => {
            validate_cdsp_override(&Directory::open(Path::new(path), false)?)
        }
        [command, release] if command == "--import" || command == "--import-auth" => {
            import(&release.to_string_lossy(), command == "--import-auth")
        }
        _ => Err(io::Error::other(USAGE)),
    }
}

pub fn run_cli(args: &[OsString]) -> i32 {
    match run(args) {
        Ok(()) => 0,
        Err(error) => { eprintln!("uke-cdsp-pogo-firmware: {error}"); 1 }
    }
}
