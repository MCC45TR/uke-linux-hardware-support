// SPDX-License-Identifier: MIT
use super::*;
use manager::Seat;
use std::os::unix::fs::symlink;
use ukectl::usb_gadget::{session_camera, session_controller, SessionLock};
const NODE: &str = "/sys/kernel/config/usb_gadget/uke_session";
const ROOT: &str = "/run/uke-usb-session";
pub struct Live {
    pub profile: Profile,
    pub channel: Option<UnixDatagram>,
    pub children: Vec<(libc::pid_t, File)>,
    functions: Vec<String>,
    mounts: Vec<PathBuf>,
    tty: Option<String>,
    network: Option<String>,
    pub interface: Option<String>,
    pub video: Option<String>,
    owned: bool,
    _guard: SessionLock,
}
fn set(base: &Path, key: &str, v: &str) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(base.join(key))?;
    let b = format!("{v}\n");
    ensure(f.write(b.as_bytes())? == b.len(), "Short configfs write")
}
fn user_file(seat: &Seat, part: &str, dir: bool) -> Result<File> {
    ensure(
        profile::label(part)
            || (!dir
                && part.len() <= 96
                && part.ends_with(".iso")
                && profile::label(&part[..part.len() - 4])),
        "Use a single folder name or ISO file under your home directory",
    )?;
    let home = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&seat.home)?;
    ensure(home.metadata()?.uid() == seat.uid, "Unexpected home owner")?;
    let path = std::ffi::CString::new(part)?;
    if dir && part == "USB" {
        // Create as the user, never fill a home directory with root-owned data.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            unsafe {
                if libc::setgroups(0, std::ptr::null()) != 0
                    || libc::setgid(seat.gid) != 0
                    || libc::setuid(seat.uid) != 0
                {
                    libc::_exit(1)
                }
                libc::mkdirat(home.as_raw_fd(), path.as_ptr(), 0o700);
                libc::_exit(0)
            }
        }
        ensure(pid > 0, "Cannot create share")?;
        unsafe {
            libc::waitpid(pid, std::ptr::null_mut(), 0);
        }
    }
    let flags = libc::O_NOFOLLOW
        | libc::O_CLOEXEC
        | libc::O_NONBLOCK
        | if dir { libc::O_DIRECTORY } else { 0 };
    let fd = unsafe { libc::openat(home.as_raw_fd(), path.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error().into());
    }
    let f = unsafe { File::from_raw_fd(fd) };
    let m = f.metadata()?;
    ensure(
        m.uid() == seat.uid
            && m.dev() == home.metadata()?.dev()
            && if dir {
                m.is_dir()
            } else {
                m.is_file() && m.nlink() == 1 && part.ends_with(".iso")
            },
        "Unsafe USB share",
    )?;
    Ok(f)
}

fn worker(
    seat: &Seat,
    adb_mode: bool,
    ptp: bool,
    ep: File,
    dir: &Path,
    share: File,
    channel: UnixDatagram,
    keys: Vec<adb::Key>,
) -> Result<()> {
    let (input, out) = if adb_mode {
        ("ep1", "ep2")
    } else {
        ("ep2", "ep1")
    };
    let input = File::open(dir.join(input))?;
    let out = OpenOptions::new().write(true).open(dir.join(out))?;
    let events = if adb_mode {
        None
    } else {
        Some(OpenOptions::new().write(true).open(dir.join("ep3"))?)
    };
    let model = adb::product();
    let keep = [
        input.as_raw_fd(),
        out.as_raw_fd(),
        ep.as_raw_fd(),
        share.as_raw_fd(),
        channel.as_raw_fd(),
        events.as_ref().map_or(-1, AsRawFd::as_raw_fd),
    ];
    let fds: Vec<i32> = fs::read_dir("/proc/self/fd")?
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
        .collect();
    for fd in fds {
        if fd > 2 && !keep.contains(&fd) {
            unsafe {
                libc::close(fd);
            }
        }
    }
    unsafe {
        let mut mask = std::mem::zeroed::<libc::sigset_t>();
        libc::sigemptyset(&mut mask);
        check(libc::sigprocmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut()) == 0)?;
        check(libc::setpgid(0, 0) == 0 && libc::fchdir(share.as_raw_fd()) == 0)?;
        if !adb_mode {
            check(libc::chroot(c".".as_ptr()) == 0 && libc::chdir(c"/".as_ptr()) == 0)?
        }
        check(
            libc::setgroups(0, std::ptr::null()) == 0
                && libc::setgid(seat.gid) == 0
                && libc::setuid(seat.uid) == 0,
        )?;
        check(
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
                && libc::prctl(libc::PR_SET_DUMPABLE, 0) == 0,
        )?;
        check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0 && libc::getppid() != 1)?;
    }
    if adb_mode {
        for (name, _) in std::env::vars_os() {
            std::env::remove_var(name)
        }
        std::env::set_var("PATH", "/usr/bin:/bin");
        std::env::set_var("HOME", &seat.home);
        std::env::set_var("USER", &seat.user);
        std::env::set_var("LANG", "C.UTF-8");
        let displays: Vec<_> = fs::read_dir(format!("/run/user/{}", seat.uid))?
            .flatten()
            .filter_map(|e| {
                use std::os::unix::fs::FileTypeExt;
                let n = e.file_name().into_string().ok()?;
                let m = e.metadata().ok()?;
                (m.uid() == seat.uid
                    && m.file_type().is_socket()
                    && n.strip_prefix("wayland-")?.parse::<u16>().is_ok())
                .then_some(n)
            })
            .collect();
        if let [display] = displays.as_slice() {
            std::env::set_var("WAYLAND_DISPLAY", display);
        }

        std::env::set_var("SHELL", &seat.shell);
        std::env::set_var("XDG_RUNTIME_DIR", format!("/run/user/{}", seat.uid));
        std::env::set_var(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path=/run/user/{}/bus", seat.uid),
        );
    }
    channel.send(b"R")?;
    if adb_mode {
        adb::run(ep, input, out, channel, keys, share)?
    } else {
        mtp::worker(ep, input, out, ptp, model)?
    }
    Ok(())
}
pub fn ready() -> Result<()> {
    session_controller()?;
    Ok(())
}
impl Live {
    pub fn access(&self, state: &str) -> Result<()> {
        set(Path::new(NODE), "session_access", state)
    }
    pub fn continuation(&self, enabled: bool) -> Result<()> {
        let p = Path::new(ROOT).join("continue");
        if enabled {
            fs::write(p, b"1\n")?
        } else if p.try_exists()? {
            fs::remove_file(p)?
        }
        Ok(())
    }
    fn ffs(&mut self, seat: &Seat, kind: &str, share: &str, keys: &[adb::Key]) -> Result<()> {
        let adb_mode = kind == "adb";
        let dir = Path::new(ROOT).join(kind);
        if !dir.exists() {
            fs::create_dir(&dir)?
        }
        output(
            "/usr/bin/mount",
            &[
                "-t",
                "functionfs",
                "-o",
                "nosuid,nodev,noexec",
                kind,
                dir.to_str().unwrap(),
            ],
        )?;
        self.mounts.push(dir.clone());
        let mut ep = OpenOptions::new()
            .read(true)
            .write(true)
            .open(dir.join("ep0"))?;
        ep.write_all(&if adb_mode {
            adb::descriptors()
        } else {
            mtp::descriptors()
        })?;
        let mut strings = Vec::new();
        for n in [2u32, 22, 1, 1] {
            strings.extend(n.to_le_bytes())
        }
        strings.extend(b"\x09\x04");
        strings.extend(if adb_mode {
            b"ADB\0"
        } else if self.profile.has("ptp") {
            b"PTP\0"
        } else {
            b"MTP\0"
        });
        ep.write_all(&strings)?;
        let folder = if !adb_mode && share == "~" {
            let home = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(&seat.home)?;
            ensure(home.metadata()?.uid() == seat.uid, "Unexpected home owner")?;
            home
        } else {
            user_file(seat, if share == "~" { "USB" } else { share }, true)?
        };
        let (parent, child) = UnixDatagram::pair()?;
        parent.set_read_timeout(Some(Duration::from_secs(3)))?;
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            let ok = worker(
                seat,
                adb_mode,
                self.profile.has("ptp"),
                ep,
                &dir,
                folder,
                child,
                keys.to_vec(),
            )
            .is_ok();
            unsafe { libc::_exit(if ok { 0 } else { 1 }) }
        }
        ensure(pid > 0, "Cannot start USB function")?;
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
        if fd < 0 {
            unsafe {
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, std::ptr::null_mut(), 0);
            }
            return Err("Missing pidfd".into());
        }
        self.children.push((pid, unsafe { File::from_raw_fd(fd) }));
        let mut m = [0; 1];
        ensure(
            parent.recv(&mut m)? == 1 && m[0] == b'R',
            "USB worker refused privileges",
        )?;
        if adb_mode {
            self.channel = Some(parent)
        }
        Ok(())
    }
    pub fn bind(
        seat: &Seat,
        profile: Profile,
        share: &str,
        image: &str,
        keys: &[adb::Key],
        continuation: bool,
    ) -> Result<Self> {
        let guard = SessionLock::open()?;
        let udc = session_controller()?;
        let node = Path::new(NODE);
        output("/usr/sbin/modprobe", &["libcomposite"])?;
        let mut live = Live {
            profile: profile.clone(),
            channel: None,
            children: vec![],
            functions: vec![],
            mounts: vec![],
            tty: None,
            network: None,
            interface: None,
            video: None,
            owned: false,
            _guard: guard,
        };
        ensure(!node.exists(), "A previous USB session needs cleanup")?;
        fs::create_dir(node)?;
        live.owned = true;
        set(node, "single_connection", "1")
            .map_err(|_| "Kernel lacks per-connection revocation")?;
        live.access("waiting")
            .map_err(|_| "Kernel lacks the USB session lock policy")?;
        for (key, value) in [
            ("idVendor", "0x1d6b"),
            ("idProduct", "0x0104"),
            ("bcdUSB", "0x0320"),
            ("bDeviceClass", "0xEF"),
            ("bDeviceSubClass", "2"),
            ("bDeviceProtocol", "1"),
            ("max_speed", "super-speed-plus"),
        ] {
            set(node, key, value)?
        }
        for path in ["strings/0x409", "configs/c.1", "configs/c.1/strings/0x409"] {
            fs::create_dir(node.join(path))?
        }
        for (key, value) in [
            ("strings/0x409/manufacturer", "Senemos"),
            ("strings/0x409/product", adb::product()),
            ("strings/0x409/serialnumber", "UkeUSB"),
            ("configs/c.1/strings/0x409/configuration", &profile.name()),
            ("configs/c.1/MaxPower", "500"),
        ] {
            set(node, key, value)?
        }
        for name in profile.functions() {
            let driver = match name {
                "ffs.mtp" | "ffs.adb" => "usb_f_fs",
                "acm.gs0" => "usb_f_acm",
                "uvc.usb0" => "usb_f_uvc",
                "uac2.usb0" => "usb_f_uac2",
                "ncm.usb0" => "usb_f_ncm",
                "midi.usb0" => "usb_f_midi",
                "mass_storage.usb0" => "usb_f_mass_storage",
                "hid.usb0" => "usb_f_hid",
                _ => return Err("Unknown USB function".into()),
            };
            output("/usr/sbin/modprobe", &[driver])?;
            let path = node.join("functions").join(name);
            fs::create_dir(&path)?;
            live.functions.push(name.into());
            match name {
                "ffs.adb" | "ffs.mtp" => live.ffs(seat, &name[4..], share, keys)?,
                "uvc.usb0" => session_camera(&path, true)?,
                "mass_storage.usb0" => {
                    let f = user_file(seat, image, false)?;
                    set(&path, "lun.0/ro", "1")?;
                    set(&path, "lun.0/cdrom", "1")?;
                    set(
                        &path,
                        "lun.0/file",
                        &format!("/proc/self/fd/{}", f.as_raw_fd()),
                    )?;
                }
                "hid.usb0" => {
                    set(&path, "subclass", "1")?;
                    set(&path, "protocol", "1")?;
                    set(&path, "report_length", "8")?;
                    fs::write(
                        path.join("report_desc"),
                        [
                            5, 1, 9, 6, 161, 1, 5, 7, 25, 224, 41, 231, 21, 0, 37, 1, 117, 1, 149,
                            8, 129, 2, 149, 1, 117, 8, 129, 1, 149, 6, 117, 8, 21, 0, 37, 101, 5,
                            7, 25, 0, 41, 101, 129, 0, 192,
                        ],
                    )?;
                }
                "acm.gs0" => {
                    let n = read(path.join("port_num"))?.parse::<u8>()?;
                    live.tty = Some(format!("serial-getty@ttyGS{n}.service"));
                }
                _ => (),
            }
            symlink(&path, node.join("configs/c.1").join(name))?;
        }
        ensure(
            seat.current() && session_controller()? == udc,
            "Session changed before binding",
        )?;
        live.continuation(continuation)?;
        live.access("unlocked")?;
        set(node, "UDC", &udc)?;
        ensure(
            read(node.join("UDC"))? == udc && seat.current(),
            "Could not verify UDC",
        )?;
        if profile.has("webcam") {
            live.video = Some(ukectl::usb_gadget::session_video(&udc)?);
        }
        if let Some(ref tty) = live.tty {
            output("/usr/bin/systemctl", &["start", tty])?;
        }
        if profile.has("ethernet") || profile.has("tether") {
            let iface = read(node.join("functions/ncm.usb0/ifname"))?;
            ensure(profile::label(&iface), "Missing USB network interface")?;
            let method = if profile.has("tether") {
                "shared"
            } else {
                "link-local"
            };
            let id = format!("uke-usb-{}", std::process::id());
            let uuid = read("/proc/sys/kernel/random/uuid")?;
            output(
                "/usr/bin/nmcli",
                &[
                    "connection",
                    "add",
                    "save",
                    "no",
                    "type",
                    "ethernet",
                    "ifname",
                    &iface,
                    "con-name",
                    &id,
                    "connection.uuid",
                    &uuid,
                    "connection.autoconnect",
                    "no",
                    "ipv4.method",
                    method,
                    "ipv6.method",
                    "disabled",
                ],
            )?;
            live.network = Some(uuid.clone());
            output(
                "/usr/bin/nmcli",
                &["--wait", "4", "connection", "up", "uuid", &uuid],
            )?;
            live.interface = Some(iface);
        }
        ensure(seat.current(), "Session changed during activation")?;
        Ok(live)
    }
}
impl Drop for Live {
    fn drop(&mut self) {
        if !self.owned {
            return;
        }
        let node = Path::new(NODE);
        let _ = set(node, "UDC", "");
        let _ = self.continuation(false);
        if let Some(tty) = self.tty.take() {
            let _ = output("/usr/bin/systemctl", &["stop", &tty]);
        }
        for (pid, _) in self.children.drain(..) {
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, std::ptr::null_mut(), 0);
            }
        }

        if let Some(uuid) = self.network.take() {
            let _ = output("/usr/bin/nmcli", &["connection", "delete", "uuid", &uuid]);
        }
        for name in &self.functions {
            let _ = fs::remove_file(node.join("configs/c.1").join(name));
        }
        for dir in &self.mounts {
            let _ = output("/usr/bin/umount", &[dir.to_str().unwrap()]);
        }
        for name in &self.functions {
            let path = node.join("functions").join(name);
            if name == "uvc.usb0" {
                let _ = session_camera(&path, false);
            } else {
                let _ = fs::remove_dir(path);
            }
        }
        for path in [
            "configs/c.1/strings/0x409",
            "configs/c.1",
            "strings/0x409",
            "",
        ] {
            let _ = fs::remove_dir(node.join(path));
        }
    }
}
