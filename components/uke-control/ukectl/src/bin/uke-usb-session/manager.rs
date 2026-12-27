// SPDX-License-Identifier: MIT
use super::*;
use std::ffi::c_void;
use std::os::fd::RawFd;
use std::time::Instant;
type Bus = *mut c_void;
#[link(name = "systemd")]
unsafe extern "C" {
    fn sd_bus_open_system(bus: *mut Bus) -> i32;
    fn sd_bus_get_fd(bus: Bus) -> i32;
    fn sd_bus_add_match(
        bus: Bus,
        slot: *mut Bus,
        rule: *const libc::c_char,
        callback: unsafe extern "C" fn(Bus, Bus, Bus) -> i32,
        data: Bus,
    ) -> i32;
    fn sd_bus_process(bus: Bus, msg: *mut Bus) -> i32;
}
unsafe extern "C" fn signal(_: Bus, flag: Bus, _: Bus) -> i32 {
    unsafe { *flag.cast::<bool>() = true };
    0
}
const DATA: &str = "/var/lib/uke-usb-session";
pub(super) const PARTNER: &str = "/sys/class/typec/port0-partner";
const OPTIONS: &str = "/var/lib/uke-usb-policy/options";
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub uid: u32,
    pub gid: u32,
    pub user: String,
    pub home: String,
    pub shell: String,
    id: String,
    partner: (u64, u64),
    locked: bool,
}
fn flags(data: &str, key: &str) -> Result<String> {
    let prefix = format!("{key}=");
    Ok(data
        .lines()
        .find_map(|s| s.strip_prefix(&prefix))
        .ok_or("Incomplete logind reply")?
        .into())
}
impl Seat {
    fn get() -> Result<Self> {
        ensure(
            read("/sys/fs/selinux/enforce")? == "1",
            "SELinux enforcing is required",
        )?;
        let id = output(
            "/usr/bin/loginctl",
            &["show-seat", "seat0", "-p", "ActiveSession", "--value"],
        )?;
        ensure(profile::label(&id), "Missing active session")?;
        let s = output(
            "/usr/bin/loginctl",
            &[
                "show-session",
                &id,
                "-p",
                "Class",
                "-p",
                "Remote",
                "-p",
                "Active",
                "-p",
                "LockedHint",
                "-p",
                "User",
                "-p",
                "Seat",
            ],
        )?;
        ensure(
            flags(&s, "Class")? == "user"
                && flags(&s, "Remote")? == "no"
                && flags(&s, "Active")? == "yes"
                && flags(&s, "Seat")? == "seat0",
            "Use the local tablet session",
        )?;
        let user_id = flags(&s, "User")?;
        let uid = user_id.parse::<u32>()?;
        ensure(uid >= 1000 && uid != 65534, "A local user is required")?;
        let account = output("/usr/bin/getent", &["passwd", &user_id])?;
        let fields: Vec<_> = account.split(':').collect();
        ensure(
            fields.len() == 7
                && fields[2] == user_id
                && fields[5].starts_with("/home/")
                && fields[6].starts_with('/'),
            "Invalid local account",
        )?;
        let partner = fs::metadata(PARTNER)
            .map(|m| (m.dev(), m.ino()))
            .unwrap_or_default();
        Ok(Self {
            uid,
            gid: fields[3].parse()?,
            user: fields[0].into(),
            home: fields[5].into(),
            shell: fields[6].into(),
            id,
            partner,
            locked: flags(&s, "LockedHint")? != "no",
        })
    }
    fn same(&self, s: &Self) -> bool {
        let mut old = self.clone();
        old.locked = s.locked;
        old == *s && s.partner.1 != 0
    }
    pub fn current(&self) -> bool {
        Self::get().is_ok_and(|s| self.same(&s) && !s.locked && allowed())
    }
    pub(super) fn path(&self) -> PathBuf {
        Path::new(DATA).join(self.uid.to_string())
    }
    fn settings(&self) -> Result<Value> {
        let p = self.path().join("settings");
        if p.try_exists()? {
            let mut prefs: Value = serde_json::from_slice(&fs::read(p)?)?;
            // A legacy default was written even when only the lock policy changed.
            if prefs["share"] == "USB" && prefs["share_explicit"] != true {
                prefs["share"] = json!("~");
            }
            Ok(prefs)
        } else {
            Ok(json!({"share":"~","default":"charge","profiles":{}}))
        }
    }
    fn save(&self, v: &Value) -> Result<()> {
        let p = self.path();
        fs::create_dir_all(&p)?;
        fs::write(p.join("next"), serde_json::to_vec(v)?)?;
        fs::rename(p.join("next"), p.join("settings"))?;
        Ok(())
    }
    fn keys(&self) -> Result<Vec<adb::Key>> {
        let p = self.path().join("keys");
        fs::create_dir_all(&p)?;
        let mut list = vec![];
        for e in fs::read_dir(p)? {
            let e = e?;
            let k: adb::Key = fs::read(e.path())?.try_into().map_err(|_| denied())?;
            ensure(
                adb::valid(&k)
                    && adb::fingerprint(&k) == e.file_name().to_string_lossy()
                    && list.len() < 32,
                "Invalid trusted PC record",
            )?;
            list.push(k);
        }
        Ok(list)
    }
}
#[derive(Debug, PartialEq, Eq)]
enum Transition {
    Keep,
    Pause,
    Continue,
    Resume,
    Unlock,
}
fn transition(was_locked: bool, locked: bool, live: bool, pause: bool) -> Transition {
    match (was_locked, locked, live, pause) {
        (false, true, true, true) => Transition::Pause,
        (false, true, true, false) => Transition::Continue,
        (true, false, true, _) => Transition::Unlock,
        (true, false, false, _) => Transition::Resume,
        _ => Transition::Keep,
    }
}
fn automatic(prefs: &Value, owned: bool, available: bool) -> Result<Option<Profile>> {
    if owned || !available {
        return Ok(None);
    }
    let p = Profile::parse(prefs["automatic"].as_str().unwrap_or("charge"))?;
    Ok((!p.0.is_empty()).then_some(p))
}
fn needs_password(profile: &Profile, authorized: bool) -> bool {
    profile.files() && !authorized
}
fn allowed() -> bool {
    match Path::new(OPTIONS).try_exists() {
        Ok(false) => true,
        Ok(true) => read(OPTIONS).is_ok_and(|v| matches!(v.as_str(), "00" | "10")),
        _ => false,
    }
}
struct Caller {
    subject: String,
    uid: u32,
}
impl Caller {
    fn get(sock: &UnixStream) -> Result<Self> {
        let mut c = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut n = std::mem::size_of_val(&c) as u32;
        check(
            unsafe {
                libc::getsockopt(
                    sock.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_PEERCRED,
                    (&mut c as *mut libc::ucred).cast(),
                    &mut n,
                )
            } == 0
                && c.pid > 1,
        )?;
        let mut context = [0u8; 512];
        n = context.len() as u32;
        check(
            unsafe {
                libc::getsockopt(
                    sock.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_PEERSEC,
                    context.as_mut_ptr().cast(),
                    &mut n,
                )
            } == 0,
        )?;
        let context = std::str::from_utf8(&context[..n as usize])?;
        ensure(
            matches!(
                context.split(':').nth(2),
                Some("unconfined_t" | "user_t" | "staff_t")
            ),
            "Unexpected SELinux caller domain",
        )?;
        let peer = fs::metadata(format!("/proc/{}/exe", c.pid))?;
        let own = fs::metadata("/proc/self/exe")?;
        ensure(
            (peer.dev(), peer.ino()) == (own.dev(), own.ino()),
            "Use the installed USB client",
        )?;
        let stat = read(format!("/proc/{}/stat", c.pid))?;
        let start = stat
            .rsplit_once(')')
            .and_then(|(_, s)| s.split_whitespace().nth(19))
            .ok_or("No process start time")?
            .parse::<u64>()?;
        Ok(Self {
            subject: format!("{},{},{}", c.pid, start, c.uid),
            uid: c.uid,
        })
    }
    fn authorize(&self, action: &str) -> Result<()> {
        let mut cmd = Command::new("/usr/bin/timeout");
        cmd.args([
            "90",
            "/usr/bin/pkcheck",
            "--action-id",
            &format!("org.senemos.uke.usb.{action}"),
            "--process",
            &self.subject,
        ]);
        if matches!(action, "files" | "restart") {
            cmd.arg("--allow-user-interaction");
        }
        ensure(cmd.status()?.success(), "USB access denied or cancelled")
    }
}
#[derive(Default)]
struct Session {
    pause: bool,
    owner: Option<Seat>,
    partner: Option<File>,
    files: bool,
    live: Option<gadget::Live>,
    resume: Profile,
    pending: Option<adb::Key>,
    challenge: String,
    once: Option<adb::Key>,
    authenticated: bool,
    reboot: Option<&'static str>,
}
impl Session {
    // An owner can still hold a paused profile, a pending prompt or a
    // deliberate manual stop. Keep those until the cable session ends.
    fn idle(&self) -> bool {
        self.owner.is_none() && self.live.is_none() && self.partner.is_none()
    }
    fn stop(&mut self) {
        self.live.take();
        self.pending = None;
        self.challenge.clear();
        self.authenticated = false;
        self.reboot = None;
    }
    fn launch(&mut self, s: &Seat, profile: Profile) -> Result<()> {
        if profile.0.is_empty() {
            return Ok(());
        }
        ensure(!profile.files() || self.files, "File access not authorized")?;
        let options = s.settings()?;
        self.pause = options["lock"].as_str() == Some("pause");
        let mut keys = s.keys()?;
        if let Some(key) = self.once {
            keys.push(key)
        }
        self.live = Some(gadget::Live::bind(
            s,
            profile,
            options["share"].as_str().unwrap_or("~"),
            options["image"].as_str().unwrap_or(""),
            &keys,
            !self.pause,
        )?);
        Ok(())
    }
    fn refresh(&mut self) {
        let Some(old) = self.owner.clone() else {
            return;
        };
        let Ok(now) = Seat::get() else {
            *self = Self::default();
            return;
        };
        if !old.same(&now) || !allowed() {
            *self = Self::default();
            return;
        }
        match transition(old.locked, now.locked, self.live.is_some(), self.pause) {
            Transition::Keep => (),
            Transition::Pause => {
                if let Some(live) = &self.live {
                    let _ = live.access("waiting");
                }
                self.stop();
            }
            Transition::Continue => {
                if self.live.as_ref().unwrap().access("locked").is_err() {
                    self.stop();
                }
            }
            Transition::Resume => {
                if self.launch(&now, self.resume.clone()).is_err() {
                    *self = Self::default();
                    return;
                }
            }
            Transition::Unlock => {
                if self.live.as_ref().unwrap().access("unlocked").is_err() {
                    *self = Self::default();
                    return;
                }
            }
        }
        self.owner = Some(now)
    }
    fn apply(&mut self, caller: &Caller, s: &Seat, p: Profile) -> Result<()> {
        if p.0.is_empty() {
            self.stop();
            self.resume = p;
            return Ok(());
        }
        ensure(
            s.current(),
            "Unlock the tablet and connect a computer in device mode",
        )?;
        if self.owner.as_ref().is_none_or(|old| !old.same(s)) {
            *self = Self::default();
            let f = File::open(PARTNER)?;
            ensure(
                (f.metadata()?.dev(), f.metadata()?.ino()) == s.partner,
                "Cable changed",
            )?;
            self.partner = Some(f);
            self.owner = Some(s.clone());
        }
        let old = self.resume.clone();
        if old == p && self.live.is_some() {
            return Ok(());
        }
        self.stop();
        if needs_password(&p, self.files) {
            if let Err(e) = caller.authorize("files") {
                if s.current() {
                    let _ = self.launch(s, old);
                }
                return Err(e);
            }
            ensure(s.current(), "Session changed during authorization")?;
            self.files = true;
        }
        if let Err(err) = self.launch(s, p.clone()) {
            if s.current() && self.launch(s, old).is_err() {
                self.resume = Profile::default()
            }
            return Err(err);
        }
        self.resume = p;
        Ok(())
    }
    fn event(&mut self) -> Result<()> {
        let mut data = [0; 525];
        let len = self
            .live
            .as_ref()
            .and_then(|v| v.channel.as_ref())
            .ok_or("ADB inactive")?
            .recv(&mut data)?;
        if len == 2 && data[0] == b'!' && self.authenticated {
            self.reboot = match data[1] {
                b'N' => Some("normal"),
                b'R' => Some("recovery"),
                b'B' => Some("bootloader"),
                _ => return Err(denied().into()),
            };
            return Ok(());
        }
        if len == 1 && data[0] == b'A' {
            self.authenticated = true;
            return Ok(());
        }
        let key: adb::Key = data[..len].try_into().map_err(|_| denied())?;
        ensure(
            adb::valid(&key) && self.pending.is_none(),
            "Invalid computer key",
        )?;
        self.challenge = read("/proc/sys/kernel/random/uuid")?;
        self.pending = Some(key);
        Ok(())
    }
    fn prompt(&self) -> Option<&str> {
        self.pending.as_ref()?;
        (!self.owner.as_ref()?.locked && !self.challenge.is_empty()).then_some(&self.challenge)
    }
    fn matches_prompt(&self, hash: &str, challenge: &str) -> bool {
        self.prompt() == Some(challenge)
            && hash.len() == 64
            && self
                .pending
                .as_ref()
                .is_some_and(|key| adb::fingerprint(key) == hash)
    }
    fn request(&mut self, caller: Caller, args: Vec<String>) -> Result<Value> {
        self.refresh();
        let s = Seat::get()?;
        ensure(
            caller.uid == s.uid && !s.locked,
            "Use the unlocked tablet session",
        )?;
        caller.authorize("change")?;
        let words: Vec<_> = args.iter().map(String::as_str).collect();
        let mut prefs = s.settings()?;
        if prefs["lock"].is_null() {
            prefs["lock"] = json!("continue")
        }
        if prefs["automatic"].is_null() {
            prefs["automatic"] = json!("charge")
        }
        let mut save = false;
        match words.as_slice() {
            ["mode"] | ["diagnose"] | ["trusted", "list"] | ["profile", "list"] => (),
            ["auto"] => {
                if let Some(profile) =
                    automatic(&prefs, self.owner.is_some(), s.partner.1 != 0 && allowed())?
                {
                    gadget::ready()?;
                    self.apply(&caller, &s, profile)?;
                }
            }
            ["auto", m] => {
                prefs["automatic"] = json!(Profile::parse(m)?.name());
                save = true;
            }
            ["lock", how] if matches!(*how, "pause" | "continue") => {
                prefs["lock"] = json!(how);
                s.save(&prefs)?;
                self.pause = *how == "pause";
                if let Some(live) = &self.live {
                    live.continuation(!self.pause)?;
                }
            }
            ["mode", "default"] => self.apply(
                &caller,
                &s,
                Profile::parse(prefs["default"].as_str().unwrap_or("charge"))?,
            )?,
            ["mode", m] => self.apply(&caller, &s, Profile::parse(m)?)?,
            ["adb" | "serial", _] => {
                self.apply(&caller, &s, self.resume.toggle(words[0], words[1])?)?
            }
            ["profile", "save", name] if profile::label(name) => {
                ensure(
                    prefs["profiles"]
                        .as_object()
                        .is_some_and(|obj| obj.len() < 32 || obj.contains_key(*name)),
                    "Profile limit",
                )?;
                prefs["profiles"][name] = json!(self.resume.name());
                save = true;
            }
            ["profile", "load", name] => self.apply(
                &caller,
                &s,
                Profile::parse(prefs["profiles"][name].as_str().ok_or("Unknown profile")?)?,
            )?,
            ["default", m] => {
                prefs["default"] = json!(Profile::parse(m)?.name());
                save = true;
            }
            ["share", name] if (*name == "~" || profile::label(name)) && self.live.is_none() => {
                prefs["share"] = json!(name);
                prefs["share_explicit"] = json!(true);
                self.files = false;
                save = true;
            }
            ["image", name]
                if name.strip_suffix(".iso").is_some_and(profile::label) && self.live.is_none() =>
            {
                prefs["image"] = json!(name);
                self.files = false;
                save = true;
            }
            ["trusted", "deny", hash, challenge] => {
                ensure(
                    self.matches_prompt(hash, challenge)
                        && s.current()
                        && self.owner.as_ref().is_some_and(|old| old.same(&s)),
                    "Computer or cable changed",
                )?;
                let next = self.resume.toggle("adb", "off")?;
                self.apply(&caller, &s, next)?;
            }
            ["trusted", "trust", hash, challenge] | ["trusted", "approve", hash, challenge] => {
                let how = if words[1] == "trust" {
                    ensure(self.matches_prompt(hash, challenge), "Expired ADB prompt")?;
                    "remember"
                } else {
                    ensure(
                        matches!(*challenge, "once" | "remember"),
                        "Invalid approval",
                    )?;
                    *challenge
                };
                let k = self.pending.ok_or("No pending computer")?;
                ensure(
                    hash.len() == 64
                        && adb::fingerprint(&k) == *hash
                        && s.current()
                        && self.owner.as_ref().is_some_and(|old| old.same(&s)),
                    "Computer or cable changed",
                )?;
                if how == "remember" {
                    ensure(s.keys()?.len() < 32, "Trusted computer limit")?;
                    let tmp = s.path().join("new-key");
                    fs::write(&tmp, k)?;
                    fs::rename(tmp, s.path().join("keys").join(hash))?;
                } else {
                    self.once = Some(k)
                }
                self.live
                    .as_ref()
                    .and_then(|l| l.channel.as_ref())
                    .ok_or("ADB stopped")?
                    .send(b"Y")?;
                self.pending = None;
                self.challenge.clear();
            }
            ["adb", "restart", target] if self.reboot == Some(*target) && self.authenticated => {
                ensure(
                    self.owner.as_ref().is_some_and(|v| v.same(&s)),
                    "Session changed",
                )?;
                self.stop();
                self.resume = Profile::default();
                caller.authorize("restart")?;
                ensure(s.current(), "Session changed during approval")?;
                match *target {
                    "normal" => output("/usr/bin/systemctl", &["--no-block", "reboot"])?,
                    "recovery" => output("/usr/bin/uke-recoveryctl", &["reboot", "recovery"])?,
                    "bootloader" => output(
                        "/usr/bin/systemctl",
                        &["--no-block", "--reboot-argument=bootloader", "reboot"],
                    )?,
                    _ => return Err(denied().into()),
                };
            }
            ["trusted", "revoke", hash] => {
                self.stop();
                self.resume = Profile::default();
                self.once = None;
                for k in s.keys()? {
                    let name = adb::fingerprint(&k);
                    if *hash == "all" || name == *hash {
                        fs::remove_file(s.path().join("keys").join(name))?
                    }
                }
            }
            _ => {
                return Err(
                    "Invalid USB command. Stop sharing before changing the folder or image.".into(),
                )
            }
        }
        if save {
            s.save(&prefs)?
        }
        Ok(
            json!({"mode":self.live.as_ref().map_or("charge".into(),|l|l.profile.name()),"profile":prefs,
        "attached":s.partner.1!=0,"permitted":allowed(),"files_unlocked":self.files,"adb_authenticated":self.authenticated,"adb_isolated":true,
        "restart":self.reboot,"challenge":self.prompt(),"pending":self.pending.as_ref().map(adb::fingerprint),"trusted":s.keys()?.iter().map(adb::fingerprint).collect::<Vec<_>>(),
        "gadget":self.live.as_ref().map(|_|"uke_session"),"video":self.live.as_ref().and_then(|l|l.video.clone()),"network":self.live.as_ref().and_then(|l|l.interface.clone()),"speed":read("/sys/class/udc/a600000.ssusb/current_speed").ok()}),
        )
    }
}
pub(super) fn watch_bus(changed: &mut bool) -> Result<Bus> {
    let mut bus = std::ptr::null_mut();
    check(unsafe { sd_bus_open_system(&mut bus) } >= 0)?;
    for rule in [c"type='signal',sender='org.freedesktop.login1',path_namespace='/org/freedesktop/login1'",c"type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.login1'"]{
        check(unsafe{sd_bus_add_match(bus,std::ptr::null_mut(),rule.as_ptr(),signal,(changed as *mut bool).cast())}>=0)?;
    }
    Ok(bus)
}
fn uevents() -> Result<File> {
    unsafe {
        let fd = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            libc::NETLINK_KOBJECT_UEVENT,
        );
        check(fd >= 0)?;
        let f = File::from_raw_fd(fd);
        let mut addr = std::mem::zeroed::<libc::sockaddr_nl>();
        addr.nl_family = libc::AF_NETLINK as u16;
        addr.nl_groups = 1;
        check(
            libc::bind(
                fd,
                (&addr as *const libc::sockaddr_nl).cast(),
                std::mem::size_of_val(&addr) as u32,
            ) == 0,
        )?;
        Ok(f)
    }
}
fn watched(fd: RawFd) -> libc::pollfd {
    libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    }
}
// Only a change edge is public. Querying details always runs the caller checks.
fn notify() {
    let d = Path::new("/run/uke-usb-events");
    if fs::write(d.join(".next"), b"").is_ok() {
        let _ = fs::rename(d.join(".next"), d.join("changed"));
    }
}
fn serve_one(session: &mut Session, mut stream: UnixStream) -> Result<bool> {
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    let data: Vec<String> = serde_json::from_reader((&mut stream).take(1024))?;
    let mutate = !matches!(data.as_slice(),[m] if m=="mode"||m=="diagnose")
        && !matches!(data.as_slice(),[_,op] if op=="list");
    let result = Caller::get(&stream).and_then(|caller| {
        let result = session.request(caller, data);
        if mutate {
            notify();
        }
        result
    });
    let (reply, handled) = match result {
        Ok(v) => (v, true),
        Err(e) => (json!({"error":e.to_string()}), false),
    };
    stream.write_all(&serde_json::to_vec(&reply)?)?;
    Ok(handled)
}
#[derive(Default)]
struct IdleDeadline(Option<Instant>);
impl IdleDeadline {
    fn timeout(&mut self, idle: bool, now: Instant) -> Option<i32> {
        if !idle {
            self.0 = None;
            return Some(-1);
        }
        // Neither logind nor unrelated kernel events count as USB use.
        let until = self.0.get_or_insert_with(|| now + Duration::from_secs(30));
        let remaining = until.checked_duration_since(now)?;
        (!remaining.is_zero()).then(|| remaining.as_nanos().div_ceil(1_000_000) as i32)
    }
}
pub fn serve(listener: UnixListener) -> Result<()> {
    let mut mask = unsafe { std::mem::zeroed::<libc::sigset_t>() };
    let exit = unsafe {
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        check(libc::sigprocmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) == 0)?;
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC);
        check(fd >= 0)?;
        File::from_raw_fd(fd)
    };
    let mut changed = Box::new(false);
    let bus = watch_bus(&mut changed)?;
    let mut events = uevents()?;
    let mut session = Session::default();
    let mut idle = IdleDeadline::default();
    let mut fds = Vec::with_capacity(5);
    let mut published = None::<String>;
    let prompt = Path::new("/run/uke-usb-events/prompt");
    let _ = fs::remove_file(prompt);
    loop {
        loop {
            let rc = unsafe { sd_bus_process(bus, std::ptr::null_mut()) };
            ensure(rc >= 0, "Lost logind monitor")?;
            if rc == 0 {
                break;
            }
        }
        if *changed {
            let old = session.owner.clone();
            session.refresh();
            if old != session.owner {
                notify();
            }
            *changed = false;
        }
        // Publish no identity, key or challenge in the public event directory.
        // Only the foreground desktop can retrieve those via a checked request.
        if session.prompt() != published.as_deref() {
            if session.prompt().is_some() {
                let tmp = prompt.with_file_name(".prompt");
                fs::write(&tmp, b"")?;
                fs::rename(tmp, prompt)?;
            } else {
                let _ = fs::remove_file(prompt);
            }
            published = session.prompt().map(str::to_owned);
        }
        let Some(timeout) = idle.timeout(session.idle(), Instant::now()) else {
            return Ok(());
        };
        fds.clear();
        fds.extend([
            watched(listener.as_raw_fd()),
            watched(unsafe { sd_bus_get_fd(bus) }),
            watched(events.as_raw_fd()),
            watched(exit.as_raw_fd()),
        ]);
        fds.push(watched(
            session
                .live
                .as_ref()
                .and_then(|l| l.channel.as_ref())
                .map_or(-1, AsRawFd::as_raw_fd),
        ));
        if let Some(live) = &session.live {
            for (_, fd) in &live.children {
                fds.push(watched(fd.as_raw_fd()))
            }
        }
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) };
        if n < 0 {
            return Err(io::Error::last_os_error().into());
        }
        if n == 0 {
            return Ok(());
        }
        if fds[3].revents != 0 {
            return Ok(());
        }
        if fds[1].revents != 0 {
            continue;
        }
        if fds[2].revents != 0 {
            let mut b = [0; 16384];
            match events.read(&mut b) {
                Ok(n) if n == b.len() => session = Session::default(),
                Ok(n)
                    if b[..n]
                        .split(|x| *x == 0)
                        .any(|s| s == b"SUBSYSTEM=typec" || s == b"SUBSYSTEM=usb_role") =>
                {
                    session.refresh();
                    notify();
                    continue;
                }
                Err(_) => session = Session::default(),
                _ => (),
            }
        }
        if fds[5..].iter().any(|p| p.revents != 0) {
            session.stop();
            notify();
            session.refresh();
            if session.owner.as_ref().is_some_and(|s| !s.locked) {
                session.resume = Profile::default()
            }
            continue;
        }
        if fds[4].revents != 0 {
            if session.event().is_err() {
                session.stop();
                session.resume = Profile::default()
            }
            notify();
        }
        if fds[0].revents != 0 {
            // The socket unit retains the unaccepted connection. Let the
            // installed service perform the usual peer and seat checks.
            if session.idle() && replaced() {
                return Ok(());
            }
            let (stream, _) = listener.accept()?;
            if matches!(serve_one(&mut session, stream), Ok(true)) {
                idle = IdleDeadline::default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_deadline_survives_noise_and_rearms_after_detach() {
        let mut idle = IdleDeadline::default();
        let now = Instant::now();
        assert_eq!(idle.timeout(true, now), Some(30000));
        for second in 1..30 {
            assert_eq!(
                idle.timeout(true, now + Duration::from_secs(second)),
                Some(30000 - 1000 * second as i32)
            );
        }
        let end = now + Duration::from_secs(30);
        assert_eq!(idle.timeout(true, end - Duration::from_nanos(1)), Some(1));
        assert_eq!(idle.timeout(true, end), None);
        assert_eq!(idle.timeout(true, end + Duration::from_secs(1)), None);
        assert_eq!(idle.timeout(false, end), Some(-1));
        assert_eq!(idle.timeout(false, end + Duration::from_secs(90)), Some(-1));
        assert_eq!(
            idle.timeout(true, end + Duration::from_secs(91)),
            Some(30000)
        );
    }
    #[test]
    fn paused_and_manually_stopped_sessions_keep_their_owner() {
        let mut session = Session::default();
        assert!(session.idle());
        session.owner = Some(seat());
        assert!(!session.idle());
        session.pause = true;
        session.stop();
        assert!(!session.idle());
        session.owner = None;
        session.partner = Some(File::open("/dev/null").unwrap());
        assert!(!session.idle());
    }
    fn seat() -> Seat {
        Seat {
            uid: 1000,
            gid: 1000,
            user: "alice".into(),
            home: "/home/alice".into(),
            shell: "/bin/sh".into(),
            id: "3".into(),
            locked: false,
            partner: (5, 1234),
        }
    }
    #[test]
    fn trust_is_bound_to_this_prompt() {
        let key = [1; 524];
        let hash = adb::fingerprint(&key);
        let mut state = Session {
            owner: Some(seat()),
            pending: Some(key),
            challenge: "current".into(),
            ..Session::default()
        };
        assert!(state.matches_prompt(&hash, "current"));
        assert!(!state.matches_prompt(&hash, "old"));
        assert!(!state.matches_prompt(&adb::fingerprint(&[3; 524]), "current"));
        state.owner.as_mut().unwrap().locked = true;
        assert!(!state.matches_prompt(&hash, "current"));
        state.stop();
        assert!(state.prompt().is_none());
    }
    #[test]
    fn same_cable_only() {
        let s = seat();
        let mut next = s.clone();
        next.locked = true;
        assert!(s.same(&next));
        next.locked = false;
        assert!(s.same(&next));
        next.partner.1 += 1;
        assert!(!s.same(&next));
        next.partner = (0, 0);
        assert!(!next.same(&next));
        let mut other = s.clone();
        other.id = "7".into();
        assert!(!s.same(&other));
        let mut other = s.clone();
        other.uid = 1001;
        assert!(!s.same(&other));
    }
    #[test]
    fn protected_transfers() {
        for m in ["mtp", "ptp", "disk", "mtp+serial+adb", "ethernet+mtp+adb"] {
            let p = Profile::parse(m).unwrap();
            assert!(needs_password(&p, false));
            assert!(!needs_password(&p, true));
        }
        for m in ["serial", "adb", "charge", "audio+midi", "webcam+audio"] {
            assert!(!needs_password(&Profile::parse(m).unwrap(), false));
        }
    }
    #[test]
    fn lock_drops_active_trust_but_retains_cable_authorization() {
        let mut state = Session {
            files: true,
            owner: Some(seat()),
            resume: Profile::parse("mtp+adb").unwrap(),
            authenticated: true,
            pending: Some([0; 524]),
            reboot: Some("normal"),
            ..Session::default()
        };
        state.stop();
        assert!(
            state.files
                && state.pending.is_none()
                && !state.authenticated
                && state.reboot.is_none()
        );
        let mut other = seat();
        other.partner.1 += 1;
        if !state.owner.as_ref().unwrap().same(&other) {
            state = Session::default()
        }
        assert!(!state.files && state.owner.is_none() && state.once.is_none());
    }
    #[test]
    fn missing_state_is_not_unlock() {
        assert!(flags("Active=yes\nOtherLockedHint=no", "LockedHint").is_err());
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;
    #[test]
    fn relock_keeps_the_same_transfer() {
        assert_eq!(transition(false, true, true, false), Transition::Continue);
        assert_eq!(transition(true, true, true, false), Transition::Keep);
        assert_eq!(transition(true, false, true, false), Transition::Unlock);
        assert_eq!(transition(false, false, true, false), Transition::Keep);
    }
    #[test]
    fn optional_pause_rebinds_only_after_unlock() {
        assert_eq!(transition(false, true, true, true), Transition::Pause);
        assert_eq!(transition(true, true, false, true), Transition::Keep);
        assert_eq!(transition(true, false, false, true), Transition::Resume);
        assert_eq!(transition(false, true, false, false), Transition::Keep);
    }
    #[test]
    fn old_defaults_and_manual_stop_do_not_autostart() {
        let mut v = json!({"default":"mtp+adb"});
        assert!(automatic(&v, false, true).unwrap().is_none());
        v["automatic"] = json!("mtp+adb");
        assert!(automatic(&v, true, true).unwrap().is_none());
        assert!(automatic(&v, false, false).unwrap().is_none());
        let p = automatic(&v, false, true).unwrap().unwrap();
        assert!(p.has("adb") && needs_password(&p, false));
        v["automatic"] = json!("charge");
        assert!(automatic(&v, false, true).unwrap().is_none());
    }
}
