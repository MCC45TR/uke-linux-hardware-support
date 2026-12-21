// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io;
use std::path::Path;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

use crate::install_profile::{clock_synchronized, Profile, STAGING_CLOCK_DEFERRED_STATUS};
use crate::managed_firmware::video;
use crate::process::capture_stdout;

use super::{bundle, device};
use super::acceptance::Error;
use super::transaction::{release_token, require};

type Result<T> = std::result::Result<T, String>;
const FIRMWARE_TIMEOUT: Duration = Duration::from_secs(120);
const CLOCK_TIMEOUT: Duration = Duration::from_secs(15);
const CLOCK_HELPER: &str = "/usr/libexec/senemos-uke/uke-install-profile";

fn remaining(deadline: Option<Instant>, limit: Duration) -> Result<Duration> {
    match deadline {
        None => Ok(limit),
        Some(deadline) => deadline.checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .map(|time| time.min(limit))
            .ok_or_else(|| "Kernel staging preparation exceeded its elapsed time budget".into()),
    }
}

fn required(release: &str) -> Result<bool> {
    let Some(release) = release.strip_suffix("-unstable") else { return Ok(false) };
    require(release.len() + "-unstable".len() <= 96, "Managed-firmware kernel version is too long")?;
    let (version, revision) = release.split_once('-').ok_or("Managed-firmware kernel revision is missing")?;
    let number = |value: &str| -> Result<u32> {
        require(!value.is_empty() && (value.len() == 1 || !value.starts_with('0'))
            && value.bytes().all(|byte| byte.is_ascii_digit()), "Invalid managed-firmware kernel version")?;
        value.parse().map_err(|_| "Invalid managed-firmware kernel version".into())
    };
    let mut fields = version.split('.');
    let [Some(major), Some(minor), Some(patch), None] = std::array::from_fn(|_| fields.next()) else {
        return Err("Invalid managed-firmware kernel version fields".into());
    };
    let version = (number(major)?, number(minor)?, number(patch)?);
    let revision = number(revision)?;
    require(version.0 > 0 && revision > 0, "Invalid managed-firmware kernel version")?;
    Ok(version > (7, 3, 1) || version == (7, 3, 1) && revision >= 11003)
}

fn helper_status(executable: &str, args: &[&str], timeout: Duration) -> Result<ExitStatus> {
    bundle::trusted_file(Path::new(executable)).map_err(|error| error.to_string())?;
    let mut command = Command::new(executable);
    command.env_clear().env("LC_ALL", "C").env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin").args(args);
    let (status, _) = capture_stdout(&mut command, timeout, 4096)
        .map_err(|error| format!("{executable}: {error}"))?;
    Ok(status)
}

fn helper(executable: &str, args: &[&str], timeout: Duration) -> Result<()> {
    let status = helper_status(executable, args, timeout)?;
    if status.success() { Ok(()) } else { Err(format!("{executable} failed with {status}")) }
}

fn measured_super() -> io::Result<device::Partition> {
    let sys = Path::new("/sys/class/block");
    let root = device::partition(sys, "userdata").map_err(io::Error::other)?;
    let source = device::partition(sys, "super").map_err(io::Error::other)?;
    require(source.controller() == root.controller() && source.device() != root.device(),
        "Super and userdata must share the measured UFS controller").map_err(io::Error::other)?;
    Ok(source)
}

fn open_super() -> io::Result<(File, u64)> {
    device::readonly_partition(&measured_super()?)
}

pub(super) fn video_check() -> Result<()> {
    let source = measured_super().map_err(|error| error.to_string())?;
    let bytes = video::local(|| device::readonly_partition(&source)).map_err(|error| error.to_string())?;
    let hash = crate::sha256::sha256(&bytes)?;
    println!("Device-local video candidate verified: {} bytes, SHA256 {hash}.", bytes.len());
    Ok(())
}

pub(super) fn preserve_clock() -> Result<()> {
    helper(CLOCK_HELPER, &["clock-save-required"], CLOCK_TIMEOUT)
}

fn stage_clock_result(status: ExitStatus) -> std::result::Result<(), Error> {
    match status.code() {
        Some(0) => Ok(()),
        Some(code) if code == i32::from(STAGING_CLOCK_DEFERRED_STATUS) => Err(Error::StagingClockDeferred),
        _ => Err(format!("{CLOCK_HELPER} failed with {status}").into()),
    }
}

pub(super) fn wait_for_staging_clock() -> io::Result<bool> {
    if clock_synchronized()? {
        return Ok(true);
    }
    let mut command = Command::new("/usr/bin/chronyc");
    command.env_clear().env("LC_ALL", "C")
        .args(["-h", "127.0.0.1,::1", "waitsync", "30", "0", "0", "5"]);
    // The packaged client queries the local daemon within one bounded retry window.
    match capture_stdout(&mut command, Duration::from_secs(165), 16 * 1024) {
        Ok((status, _)) if matches!(status.code(), Some(0 | 1)) => clock_synchronized(),
        Ok((status, _)) => Err(io::Error::other(format!("chronyc waitsync failed with {status}"))),
        Err(error) if error.kind() == io::ErrorKind::TimedOut => clock_synchronized(),
        Err(error) => Err(error),
    }
}

pub(super) fn import_video(release: &str, running: &str, apply: bool) -> Result<()> {
    let source = measured_super().map_err(|error| error.to_string())?;
    video::import(release, running, apply, || device::readonly_partition(&source)).map_err(|error| error.to_string())
}

fn video_for_target(release: &str, apply: bool) -> Result<()> {
    let module = Path::new("/usr/lib/modules").join(release).join("kernel/drivers/media/platform/qcom/iris/qcom-iris.ko.zst");
    if !module.is_file() || device::root_profile(&device::text(Path::new("/proc/cmdline"), 8192)?)? != Profile::Userdata {
        return Ok(());
    }
    let running = device::running_release()?;
    if running == release { return Ok(()); }
    bundle::trusted_file(&module).map_err(|error| error.to_string())?;
    video::import(release, &running, apply, open_super).map_err(|error| error.to_string())
}

// Only acceptance of the actual running kernel may tolerate a verified absence.
// The firmware owner checks the release again under its own lock.
pub(super) fn managed_boot(release: &str, apply: bool) -> Result<()> {
    require(release == device::running_release()?, "Boot firmware requires the running release")?;
    managed_with_deadline(release, apply, None, true)
}

pub(super) fn managed(release: &str, apply: bool) -> Result<()> {
    managed_with_deadline(release, apply, None, false)
}

fn managed_with_deadline(release: &str, apply: bool, deadline: Option<Instant>, boot: bool) -> Result<()> {
    const HELPER: &str = "/usr/libexec/uke-cdsp-pogo-firmware";
    require(release_token(release), "Invalid kernel release")?;
    if !required(release)? { return Ok(()); }
    if apply {
        helper(HELPER, &[if boot { "--prepare-boot-target" } else { "--prepare-target" }, release], remaining(deadline, FIRMWARE_TIMEOUT)?)?;
        remaining(deadline, FIRMWARE_TIMEOUT)?;
        video_for_target(release, true)?;
    }
    helper(HELPER, &[if boot { "--verify-boot-target" } else { "--verify-target" }, release], remaining(deadline, FIRMWARE_TIMEOUT)?)?;
    remaining(deadline, FIRMWARE_TIMEOUT)?;
    video_for_target(release, false)
}

pub(super) fn color(release: &str, running: &str, opted_in: bool, apply: bool) -> Result<()> {
    color_with_deadline(release, running, opted_in, apply, None)
}

fn color_with_deadline(release: &str, running: &str, opted_in: bool, apply: bool, deadline: Option<Instant>) -> Result<()> {
    if !opted_in { return Ok(()); }
    require(release != running, "Private-color preparation is confined to a non-running kernel")?;
    if apply {
        helper("/usr/bin/uke-o82-color-profile", &["--prepare-kernel", release], remaining(deadline, FIRMWARE_TIMEOUT)?)?;
    }
    Ok(())
}

pub(super) fn prepare_userdata_stage(
    release: &str, running: &str, private_color: bool, apply: bool, prepare_managed: bool,
) -> std::result::Result<(), Error> {
    let deadline = Some(Instant::now() + FIRMWARE_TIMEOUT);
    if prepare_managed {
        managed_with_deadline(release, apply, deadline, false)?;
    }
    color_with_deadline(release, running, private_color, apply, deadline)?;
    if apply {
        remaining(deadline, FIRMWARE_TIMEOUT)?;
        import_video(release, running, true)?;
        let timeout = remaining(deadline, CLOCK_TIMEOUT)?;
        stage_clock_result(helper_status(CLOCK_HELPER, &["clock-save-for-stage"], timeout)?)?;
    }
    remaining(deadline, FIRMWARE_TIMEOUT)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn staging_clock_retries_only_the_explicit_helper_deferral() {
        let exited = |code: u8| ExitStatus::from_raw(i32::from(code) << 8);
        assert!(stage_clock_result(exited(0)).is_ok());
        assert!(matches!(stage_clock_result(exited(STAGING_CLOCK_DEFERRED_STATUS)), Err(Error::StagingClockDeferred)));
        assert!(matches!(stage_clock_result(exited(1)), Err(Error::Operation(_))));
        assert!(matches!(stage_clock_result(exited(124)), Err(Error::Operation(_))));
        assert!(matches!(stage_clock_result(ExitStatus::from_raw(9)), Err(Error::Operation(_))));
    }

    #[test]
    fn preparation_helpers_share_the_original_deadline() {
        assert_eq!(remaining(None, CLOCK_TIMEOUT), Ok(CLOCK_TIMEOUT));
        assert_eq!(remaining(Some(Instant::now() + FIRMWARE_TIMEOUT), CLOCK_TIMEOUT), Ok(CLOCK_TIMEOUT));
        let deadline = Some(Instant::now() + Duration::from_secs(1));
        assert!(remaining(deadline, FIRMWARE_TIMEOUT).unwrap() <= Duration::from_secs(1));
        assert!(remaining(Some(Instant::now() - Duration::from_secs(1)), FIRMWARE_TIMEOUT).is_err());
    }

    #[test]
    fn preserves_managed_firmware_threshold_and_rejects_malformed_versions() {
        for old in ["7.3.1-11002-unstable", "7.2.9-200000-unstable", "7.4.5-senemos"] {
            assert_eq!(required(old), Ok(false));
        }
        for qualified in ["7.3.1-11003-unstable", "7.3.6-48-unstable", "8.0.0-1-unstable"] {
            assert_eq!(required(qualified), Ok(true));
        }
        for invalid in ["7.03.1-11003-unstable", "7.3-11003-unstable", "7.3.6-4294967296-unstable", "0.0.0-1-unstable",
            "7.3.6-0-unstable", "7.3.6-48-extra-unstable"]
        {
            assert!(required(invalid).is_err());
        }
    }
}
