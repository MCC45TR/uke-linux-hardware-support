// SPDX-License-Identifier: MIT
//! Only change default bus policy. Preserve attached devices and USB roles.
mod monitor;
use std::{
    fs::{self, OpenOptions},
    io::{self, Result},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
const UNIT: &str = "uke-gtk-usb-protection.service";
const OPTIONS: &str = "/var/lib/uke-usb-policy/options";
fn read(path: impl AsRef<Path>) -> Result<String> {
    Ok(fs::read_to_string(path)?
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned())
}
fn save(path: &Path, value: &str) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, format!("{value}\n"))?;
    fs::rename(tmp, path)
}
fn mode(path: &Path) -> Result<String> {
    let s = read(path)?;
    if matches!(s.as_str(), "0" | "1" | "2") {
        Ok(s)
    } else {
        Err(io::Error::other("Unsupported USB mode"))
    }
}
fn change(path: &Path, block: bool, previous: &str) -> Result<()> {
    let before = mode(path)?;
    if !block && before != "0" {
        return Ok(());
    }
    let target = if block { "0" } else { previous };
    if before != target {
        fs::write(path, format!("{target}\n"))?
    }
    if mode(path)? != target {
        return Err(io::Error::other("USB policy readback failed"));
    }
    Ok(())
}
fn valid(s: &str) -> bool {
    matches!(s, "00" | "01" | "10" | "11")
}
fn restrict(bits: &str, unlocked: bool) -> bool {
    bits.ends_with('1') || bits == "10" && !unlocked
}
struct Policy {
    sys: PathBuf,
    run: PathBuf,
}
impl Policy {
    fn global(&self) -> PathBuf {
        self.sys
            .join("module/usbcore/parameters/authorized_default")
    }
    fn hubs(&self) -> PathBuf {
        self.sys.join("bus/usb/devices")
    }
    fn udc(&self) -> PathBuf {
        self.sys.join("class/udc/a600000.ssusb")
    }
    fn function(&self) -> Result<String> {
        if self.udc().try_exists()? {
            read(self.udc().join("function"))
        } else {
            Ok(String::new())
        }
    }
    fn connected(&self) -> Result<bool> {
        if self.sys.join("class/typec/port0-partner").try_exists()?
            || self.udc().try_exists()? && read(self.udc().join("state"))? != "not attached"
        {
            return Ok(true);
        }
        for entry in fs::read_dir(self.hubs())? {
            let d = entry?;
            let auth = d.path().join("authorized");
            if !d.file_name().to_string_lossy().starts_with("usb")
                && auth.try_exists()?
                && read(auth)? == "1"
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn apply(&self, block: bool) -> Result<()> {
        let original = self.run.join("original");
        let gadget = self.run.join("gadget");
        if !original.try_exists()? {
            if !block {
                return Ok(());
            }
            let initial = mode(&self.global())?;
            for d in fs::read_dir(self.hubs())? {
                let d = d?;
                if d.file_name().to_string_lossy().starts_with("usb") {
                    save(
                        &self.run.join(d.file_name()),
                        &mode(&d.path().join("authorized_default"))?,
                    )?;
                }
            }
            save(&original, &initial)?;
        }
        let initial = mode(&original)?;
        change(&self.global(), block, &initial)?;
        for d in fs::read_dir(self.hubs())? {
            let d = d?;
            if !d.file_name().to_string_lossy().starts_with("usb") {
                continue;
            }
            let saved = self.run.join(d.file_name());
            let previous = if saved.try_exists()? {
                mode(&saved)?
            } else {
                initial.clone()
            };
            change(&d.path().join("authorized_default"), block, &previous)?;
        }
        let function = self.function()?;
        let toggle = self.udc().join("soft_connect");
        if block && !function.is_empty() {
            if !gadget.try_exists()?
                || read(&gadget)? != function
                || read(self.udc().join("state"))? != "not attached"
            {
                fs::write(toggle, "disconnect\n")?;
                save(&gadget, &function)?;
            }
        } else if gadget.try_exists()? {
            if !function.is_empty() && read(&gadget)? == function {
                fs::write(toggle, "connect\n")?
            }
            fs::remove_file(gadget)?;
        }
        if !block {
            for d in fs::read_dir(&self.run)? {
                let d = d?;
                if d.file_name().to_string_lossy().starts_with("usb") {
                    fs::remove_file(d.path())?
                }
            }
            fs::remove_file(original)?;
        }
        Ok(())
    }
    fn configure(&self, previous: &str, next: &str) -> Result<u8> {
        if next.ends_with('1') && !previous.ends_with('1') && self.connected()? {
            return Ok(75);
        }
        if next != "00" && systemctl("is-active", "usbguard.service")? {
            return Ok(76);
        }
        if previous == "00" && next != "00" && !self.function()?.is_empty() {
            return Ok(75);
        }
        let path = Path::new(OPTIONS);
        fs::create_dir_all(path.parent().unwrap())?;
        save(path, next)?;
        let action = if next == "00" { "stop" } else { "restart" };
        if systemctl(action, UNIT).unwrap_or(false) {
            if next == "00" {
                self.apply(false)?;
                fs::remove_file(path)?
            }
            return Ok(0);
        }
        save(path, previous)?;
        if previous == "00" {
            if systemctl("stop", UNIT)? {
                self.apply(false)?;
                fs::remove_file(path)?
            }
        } else {
            systemctl("restart", UNIT)?;
        }
        Ok(1)
    }
}
fn systemctl(action: &str, unit: &str) -> Result<bool> {
    Ok(Command::new("/usr/bin/systemctl")
        .args(["--quiet", action, unit])
        .status()?
        .success())
}
fn current() -> Result<String> {
    if Path::new(OPTIONS).try_exists()? {
        read(OPTIONS)
    } else {
        Ok("00".into())
    }
}
fn run() -> Result<u8> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return Ok(64);
    }
    let board = fs::read_to_string("/proc/device-tree/compatible").unwrap_or_default();
    if !["xiaomi,uke", "qcom,sm7675"]
        .iter()
        .all(|id| board.split('\0').any(|s| s == *id))
    {
        return Ok(69);
    }
    let policy = Policy {
        sys: "/sys".into(),
        run: "/run/uke-usb-policy".into(),
    };
    if args == ["status"] {
        let bits = current()?;
        if !valid(&bits) {
            return Ok(1);
        }
        println!(
            "{bits} {} {}",
            mode(&policy.global())?,
            u8::from(bits == "00" || systemctl("is-active", UNIT)?)
        );
        return Ok(0);
    }
    if unsafe { libc::geteuid() } != 0 {
        return Ok(77);
    }
    unsafe {
        libc::umask(0o022);
    }
    if args == ["monitor"] && std::env::var_os("PKEXEC_UID").is_none() {
        let bits = current()?;
        if !valid(&bits) || bits == "00" {
            return Ok(64);
        }
        return Ok(monitor::watch(policy, bits));
    }
    if args.len() != 3 || args[0] != "set" || !valid(&args[1]) || !valid(&args[2]) {
        return Ok(64);
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open("/run/uke-usb-protection.lock")?;
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0
        || current()? != args[1]
    {
        return Ok(75);
    }
    policy.configure(&args[1], &args[2])
}
fn main() -> ExitCode {
    run()
        .unwrap_or_else(|e| {
            eprintln!("{e}");
            1
        })
        .into()
}
#[test]
fn modes() {
    for (bits, locked, open) in [
        ("00", false, false),
        ("10", true, false),
        ("01", true, true),
        ("11", true, true),
    ] {
        assert!(valid(bits));
        assert_eq!(restrict(bits, false), locked);
        assert_eq!(restrict(bits, true), open);
    }
    assert!(!valid("12"))
}
#[test]
fn preserves_originals_and_handles_new_hubs() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("uke-gtk-policy-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let policy = Policy {
        sys: dir.join("sys"),
        run: dir.join("run"),
    };
    fs::create_dir(&policy.run)?;
    let first = policy.hubs().join("usb1/authorized_default");
    let new = policy.hubs().join("usb2/authorized_default");
    for (p, m) in [(&policy.global(), "2"), (&first, "1")] {
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(p, m)?
    }
    policy.apply(true)?;
    assert_eq!(mode(&first)?, "0");
    fs::create_dir_all(new.parent().unwrap())?;
    fs::write(&new, "0")?;
    policy.apply(true)?;
    policy.apply(false)?;
    assert_eq!(mode(&first)?, "1");
    assert_eq!(mode(&new)?, "2");
    assert_eq!(mode(&policy.global())?, "2");
    fs::remove_dir_all(dir)
}
