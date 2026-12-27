// SPDX-License-Identifier: MIT
// The broker creates a private per-seat directory. Only the verified peer's
// child directory is ever passed into a command's mount namespace.
use super::*;
use std::os::unix::process::CommandExt;
use std::process::Command;

pub(super) fn workspace(parent: &File, key: &Key) -> io::Result<File> {
    let id = fingerprint(key);
    let name = std::ffi::CString::new(id.as_str()).map_err(|_| denied())?;
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } < 0 {
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::AlreadyExists {
            return Err(err);
        }
    }
    let dir = relative(parent, &id, libc::O_DIRECTORY | libc::O_RDONLY)?;
    let meta = dir.metadata()?;
    check(
        meta.uid() == unsafe { libc::geteuid() }
            && meta.dev() == parent.metadata()?.dev()
            && meta.mode() & 0o077 == 0,
    )?;
    Ok(dir)
}

// The worker already owns a new network namespace with only loopback. This
// lets forward and reverse operate without reaching the tablet's services.
// All paths below are fixed except the already pinned transfer directory.
// Never retry with a host shell after an isolation or namespace failure.
pub(super) fn command(dir: &File, term: Option<&str>, command: &str) -> Command {
    let mut proc = Command::new("/usr/bin/bwrap");
    let fd = dir.as_raw_fd();
    proc.current_dir("/").env_clear().args([
        "--unshare-user",
        "--uid",
        "2000",
        "--gid",
        "2000",
        "--disable-userns",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--setenv",
        "HOME",
        "/home/adb",
        "--setenv",
        "USER",
        "uke-adb",
        "--setenv",
        "LOGNAME",
        "uke-adb",
        "--setenv",
        "LANG",
        "C.UTF-8",
        "--setenv",
        "SHELL",
        "/usr/bin/bash",
        "--setenv",
        "PATH",
        "/usr/bin",
        "--ro-bind",
        "/usr",
        "/usr",
        "--size",
        "67108864",
        "--tmpfs",
        "/usr/local",
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/bin",
        "/sbin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib64",
        "/lib64",
        "--dev",
        "/dev",
        "--size",
        "67108864",
        "--tmpfs",
        "/tmp",
        "--size",
        "67108864",
        "--tmpfs",
        "/run",
        "--dir",
        "/home/adb",
        "--dir",
        "/etc",
        "--dir",
        "/proc",
        "--dir",
        "/sys",
        "--ro-bind",
        "/etc/os-release",
        "/etc/os-release",
    ]);
    // No host procfs, process handles, account databases, bus or device nodes.
    for path in [
        "/proc/cpuinfo",
        "/proc/meminfo",
        "/proc/uptime",
        "/proc/stat",
        "/proc/sys/kernel/osrelease",
        "/sys/firmware/uke/product_name",
    ] {
        proc.args(["--ro-bind-try", path, path]);
    }
    proc.arg("--bind-fd")
        .arg(fd.to_string())
        .args(["/sdcard", "--chdir", "/sdcard"]);
    if let Some(term) = term {
        proc.args([
            "--setenv",
            "TERM",
            term,
            "--setenv",
            "COLORTERM",
            "truecolor",
        ]);
    }
    proc.args(["--", "/usr/bin/bash", "--noprofile", "--norc"]);
    if command.is_empty() {
        if term.is_some() {
            proc.arg("-i");
        }
    } else {
        proc.arg("-c").arg(command_line(command));
    }
    // Only the short-lived exec child inherits this directory. bwrap consumes
    // the fd before starting bash. The worker's other descriptors stay CLOEXEC.
    unsafe {
        proc.pre_exec(move || check(libc::fcntl(fd, libc::F_SETFD, 0) == 0));
    }
    proc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn per_peer_storage_is_stable_and_private() {
        let root = std::env::temp_dir().join(format!("uke-adb-private-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let parent = File::open(&root).unwrap();
        let alice = [4; 524];
        let bob = [5; 524];
        let a = workspace(&parent, &alice).unwrap();
        let b = workspace(&parent, &bob).unwrap();
        assert_ne!(a.metadata().unwrap().ino(), b.metadata().unwrap().ino());
        assert_eq!(
            a.metadata().unwrap().ino(),
            workspace(&parent, &alice)
                .unwrap()
                .metadata()
                .unwrap()
                .ino()
        );
        relative(&a, "sample", libc::O_CREAT | libc::O_EXCL | libc::O_WRONLY).unwrap();
        assert!(regular(&b, "sample").is_err());
        let c = [6; 524];
        std::os::unix::fs::symlink(root.join(fingerprint(&alice)), root.join(fingerprint(&c)))
            .unwrap();
        assert!(workspace(&parent, &c).is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn shell_always_uses_same_boundary() {
        let fd = File::open(".").unwrap();
        for (term, cmd) in [
            (Some("xterm-256color"), ""),
            (None, "uname -r"),
            (Some("linux"), "pwd"),
        ] {
            let c = command(&fd, term, cmd);
            assert_eq!(c.get_program(), "/usr/bin/bwrap");
            let args = c
                .get_args()
                .map(|s| s.to_str().unwrap())
                .collect::<Vec<_>>();
            for flag in [
                "--clearenv",
                "--unshare-user",
                "--unshare-pid",
                "--unshare-ipc",
                "--disable-userns",
                "--die-with-parent",
                "--bind-fd",
                "--noprofile",
                "--norc",
            ] {
                assert!(args.contains(&flag));
            }
            assert!(!args.iter().any(|s| s.starts_with("/run/user")
                || s.contains("DBUS_SESSION")
                || s.contains("WAYLAND_DISPLAY")));
            assert_eq!(args.iter().filter(|a| **a == "--bind-fd").count(), 1);
        }
    }
}
