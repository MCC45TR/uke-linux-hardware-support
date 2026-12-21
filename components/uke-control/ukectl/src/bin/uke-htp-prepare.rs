// SPDX-License-Identifier: MIT
// Fixed, privileged CDSP preparation. Never run the application in this process.
#[path = "../sha256.rs"]
mod sha256;
use sha256::sha256;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAIN: &str = "a09aef39a76724011483fc2450c2cdbf00b7bead7d35aedaa0ff0e91956d27e2";
const DTB: &str = "e2d7230f7850c42e66a04087dd4b94256bc505943e12e86085620c734c177110";
const SHELL: &str = "6d61152a5fe5932e3ef80223d55f610ad098f64510b0a0eb03c3a2ce73da32f1";
const SIZE: usize = 1_306_416;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
// The firmware provider is authoritative for the release family and manifest.
// Accept only a single versioned path component before consulting that provider.
fn versioned(release: &str) -> bool {
    let release = release.strip_suffix("-unstable").unwrap_or(release);
    let Some((base, revision)) = release.split_once('-') else {
        return false;
    };
    let mut parts = base.split('.');
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit())
            && (!s.starts_with('0') || s == "0")
            && s.parse::<u32>().is_ok()
    };
    (0..3).all(|_| parts.next().is_some_and(valid))
        && parts.next().is_none()
        && valid(revision)
        && revision != "0"
}

fn admit(main: &str, dtb: &str, shell: &str, len: usize) -> Result<()> {
    if (main, dtb, shell, len) != (MAIN, DTB, SHELL, SIZE) {
        return Err("unsupported CDSP metadata or shell".into());
    }
    Ok(())
}

fn needs_start(state: &str) -> Result<bool> {
    match state {
        "offline" => Ok(true),
        "running" => Ok(false),
        _ => Err("CDSP is not available for startup".into()),
    }
}

fn stable(status: &serde_json::Value) -> bool {
    let slot = &status["current_slot"];
    let approval = &status["kernel_approval"];
    matches!(slot.as_str(), Some("a" | "b"))
        && slot == &status["next_boot_slot"]
        && slot == &status["gpt_selected_slot"]
        && slot == &approval["accepted_slot"]
        && approval["phase"] == "stable"
        && approval["accepted_kernel_verified"] == true
        && approval["running_kernel_approved"] == true
}

fn boot() -> Result<()> {
    let output = Command::new("/usr/bin/ukectl")
        .args(["update", "status", "--json"])
        .output()?;
    if !output.status.success() || !stable(&serde_json::from_slice(&output.stdout)?) {
        return Err("a stable accepted Uke boot is required".into());
    }
    Ok(())
}

fn provider() -> Result<PathBuf> {
    let mut found = None;
    for entry in fs::read_dir("/sys/class/remoteproc")? {
        let rp = entry?.path().canonicalize()?;
        if fs::read_to_string(rp.join("name"))?.trim() != "cdsp" {
            continue;
        }
        if found.is_some()
            || rp.join("device/of_node").canonicalize()?
                != Path::new("/sys/firmware/devicetree/base/soc/remoteproc-cdsp@32300000")
            || rp.join("device/driver").canonicalize()?
                != Path::new("/sys/bus/platform/drivers/qcom_cliffs_cdsp_pas")
            || fs::read_to_string(rp.join("firmware"))?.trim() != "qcom/uke/cdsp/cdsp.mdt"
        {
            return Err("unexpected CDSP provider".into());
        }
        found = Some(rp);
    }
    found.ok_or_else(|| "missing Uke CDSP".into())
}

fn shell_bytes() -> Result<Vec<u8>> {
    let device = Path::new("/dev/disk/by-partlabel/dsp_a").canonicalize()?;
    let meta = device.metadata()?;
    if device.parent() != Some(Path::new("/dev")) || !meta.file_type().is_block_device() {
        return Err("invalid DSP partition".into());
    }
    let path = PathBuf::from(format!(
        "/sys/dev/block/{}:{}",
        libc::major(meta.rdev()),
        libc::minor(meta.rdev())
    ))
    .canonicalize()?;
    let ufs = Path::new("/sys/bus/platform/devices/1d84000.ufshc").canonicalize()?;
    if !path.starts_with(&ufs)
        || !path.join("partition").exists()
        || ufs.join("driver").canonicalize()? != Path::new("/sys/bus/platform/drivers/ufshcd-qcom")
        || !fs::read_to_string(path.join("uevent"))?
            .lines()
            .any(|s| s == "PARTNAME=dsp_a")
    {
        return Err("unexpected DSP partition identity".into());
    }
    // debugfs opens read-only by default. No mount or whole partition copy.
    let mut child = Command::new("/usr/bin/debugfs")
        .args(["-R", "cat /cdsp/fastrpc_shell_unsigned_3"])
        .arg(device)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut bytes = Vec::with_capacity(SIZE + 1);
    let read = child
        .stdout
        .take()
        .unwrap()
        .take((SIZE + 1) as u64)
        .read_to_end(&mut bytes);
    let result = child.wait()?;
    if read? != SIZE || !result.success() {
        return Err("could not read stock CDSP shell".into());
    }
    Ok(bytes)
}

fn prepare() -> Result<()> {
    if unsafe { libc::geteuid() } != 0 || std::env::args_os().len() != 1 {
        return Err("only the system HTP preparation service may run this command".into());
    }
    let board = fs::read("/sys/firmware/devicetree/base/compatible")?;
    for id in [b"xiaomi,uke".as_slice(), b"qcom,sm7675"] {
        if !board.split(|b| *b == 0).any(|part| part == id) {
            return Err("expected Uke SM7675".into());
        }
    }
    boot()?;
    let rp = provider()?;
    let start = needs_start(fs::read_to_string(rp.join("state"))?.trim())?;
    let release = fs::read_to_string("/proc/sys/kernel/osrelease")?;
    let release = release.trim();
    if !versioned(release) {
        return Err("unsupported kernel ABI".into());
    }
    let root = Path::new("/usr/lib/firmware");
    if !fs::read_to_string("/sys/module/firmware_class/parameters/path")?
        .trim()
        .is_empty()
    {
        return Err("custom firmware search path".into());
    }
    for dir in [root.join("updates"), root.join("updates").join(release)] {
        if dir.join("qcom/uke/cdsp").try_exists()? {
            return Err("unverified CDSP override".into());
        }
    }
    let fw = root.join(release).join("qcom/uke/cdsp");
    let digest = |name| -> Result<String> { Ok(sha256(&fs::read(fw.join(name))?)?) };
    let bytes = shell_bytes()?;
    admit(
        &digest("cdsp.mdt")?,
        &digest("cdsp_dtb.mdt")?,
        &sha256(&bytes)?,
        bytes.len(),
    )?;
    if !Command::new("/usr/libexec/uke-cdsp-pogo-firmware")
        .args(["--verify-target", release])
        .status()?
        .success()
    {
        return Err("managed firmware verification failed".into());
    }
    let dir = Path::new("/run/uke-htp");
    let meta = dir.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err("unsafe runtime directory".into());
    }
    let dir = dir.join("cdsp");
    fs::create_dir(&dir)?;
    let tmp = dir.join(".shell");
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp)?;
    output.write_all(&bytes)?;
    drop(output);
    fs::rename(tmp, dir.join("fastrpc_shell_unsigned_3"))?;
    if start {
        boot()?;
        if provider()? != rp || !needs_start(fs::read_to_string(rp.join("state"))?.trim())? {
            return Err("CDSP changed during preparation".into());
        }
        File::options()
            .write(true)
            .open(rp.join("state"))?
            .write_all(b"start\n")?;
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    while !Path::new("/dev/fastrpc-cdsp").try_exists()? && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    ukectl::firmware::cdsp_probe()?;
    fs::write("/run/uke-htp/verified", b"cdsp\n")?;
    // Also refresh the seat ACL if this endpoint predated verification.
    if !Command::new("/usr/bin/udevadm")
        .args([
            "trigger",
            "--action=change",
            "--settle",
            "/sys/class/misc/fastrpc-cdsp",
        ])
        .status()?
        .success()
    {
        return Err("could not update the active seat".into());
    }
    Ok(())
}
fn main() -> Result<()> {
    prepare()
}

#[cfg(test)]
#[path = "../../packaging/htp/tests.rs"]
mod tests;
