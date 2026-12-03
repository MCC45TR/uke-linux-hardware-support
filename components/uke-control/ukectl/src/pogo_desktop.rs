// SPDX-License-Identifier: MIT

use std::cell::Cell;
use std::ffi::{CStr, CString, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::bus::{Bus, Message};

const LED: &str = "uke-pogo::kbd_backlight";
const DEVICE_TREE_NODE: &str =
    "firmware/devicetree/base/soc/qcom,qupv3_0_geni_se@ac0000/i2c@a8c000/nanosic@4c";
const DRIVER: &str = "bus/i2c/drivers/hid-nanosic-uke";
const UPOWER: &CStr = c"org.freedesktop.UPower";
const UPOWER_PATH: &CStr = c"/org/freedesktop/UPower";
const BACKLIGHT: &CStr = c"org.freedesktop.UPower.KbdBacklight";
const BACKLIGHT_PATH: &CStr = c"/org/freedesktop/UPower/KbdBacklight";
const BACKLIGHT_CHILD: &str = "/org/freedesktop/UPower/KbdBacklight/";
const POWERDEVIL: &CStr = c"org.kde.Solid.PowerManagement";
const POWERDEVIL_PATH: &CStr = c"/org/kde/Solid/PowerManagement";
const POWERDEVIL_ACTION: &CStr = c"org.kde.Solid.PowerManagement.Actions.KeyboardBrightnessControl";
const POWERDEVIL_ACTION_PATH: &CStr =
    c"/org/kde/Solid/PowerManagement/Actions/KeyboardBrightnessControl";
const CALL_TIMEOUT: Duration = Duration::from_millis(1500);
const SETTLING_INTERVAL: Duration = Duration::from_millis(500);
const MAX_ATTEMPTS: u8 = 20;

fn attached(sysfs: &Path, read: impl Fn(&Path) -> Option<Vec<u8>>) -> Option<PathBuf> {
    let led = fs::canonicalize(sysfs.join("class/leds").join(LED)).ok()?;
    let client = fs::canonicalize(led.join("device")).ok()?;
    if !client.starts_with(sysfs)
        || led != client.join("leds").join(LED)
        || fs::canonicalize(client.join("of_node")).ok()? != sysfs.join(DEVICE_TREE_NODE)
        || fs::canonicalize(client.join("driver")).ok()? != sysfs.join(DRIVER)
        || read(&led.join("max_brightness"))?.as_slice() != b"100\n"
        || !read(&client.join("bridge_health"))?.starts_with(b"attached=1\n")
    {
        return None;
    }
    Some(led)
}

fn read_sysfs(path: &Path) -> Option<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let mut format = MaybeUninit::<libc::statfs>::uninit();
    // fstatfs initializes format on success.
    if !file.metadata().ok()?.is_file()
        || unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
        || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(1024).read_to_end(&mut bytes).ok()?;
    (!bytes.is_empty() && bytes.len() < 1024).then_some(bytes)
}

fn supported_board(bytes: &[u8]) -> bool {
    let mut compatible = bytes.split_inclusive(|byte| *byte == 0);
    compatible.clone().any(|value| value == b"xiaomi,uke\0")
        && compatible.any(|value| value == b"qcom,sm7675\0")
}

#[derive(Default)]
struct Observation {
    pogo: bool,
    upower_ready: bool,
    powerdevil_running: bool,
    powerdevil_supported: bool,
    upower_max: i32,
    powerdevil_max: i32,
}

#[derive(Default)]
struct Refresh {
    previous: Option<bool>,
    managed: bool,
    attempted: bool,
}

impl Refresh {
    fn decide(&mut self, state: &Observation) -> bool {
        if self.previous != Some(state.pogo) {
            self.previous = Some(state.pogo);
            self.attempted = false;
            self.managed |= state.pogo;
        }
        if !self.managed || self.attempted || !state.upower_ready || !state.powerdevil_running {
            return false;
        }
        let supported = state.upower_max > 0;
        let stale = state.powerdevil_supported != supported
            || (supported && state.powerdevil_max != state.upower_max);
        if stale {
            self.attempted = true;
        } else if !state.pogo {
            self.managed = false;
        }
        stale
    }
}

fn call(
    bus: Option<&Bus>,
    service: &CStr,
    path: &CStr,
    interface: &CStr,
    method: &CStr,
    arguments: &[&CStr],
) -> Option<Message> {
    bus?.call_bounded(service, path, interface, method, arguments,
        Instant::now() + CALL_TIMEOUT, CALL_TIMEOUT)
}

fn brightness(reply: Option<Message>) -> Option<i32> {
    let mut reply = reply?;
    if !reply.signature_is(c"i") {
        return None;
    }
    let brightness = reply.basic(b'i')?.as_i64()?;
    (0..=10_000).contains(&brightness).then_some(brightness as i32)
}

fn kbd_objects(system: Option<&Bus>) -> Option<Vec<CString>> {
    let mut reply = call(system, UPOWER, UPOWER_PATH, UPOWER, c"EnumerateKbdBacklights", &[])?;
    if !reply.signature_is(c"ao") || !reply.enter(b'a', c"o").ok()? {
        return None;
    }
    let mut objects = Vec::new();
    while let Some(path) = reply.string_up_to(b'o', 1024) {
        if objects.len() == 32 {
            return None;
        }
        objects.push(CString::new(path).ok()?);
    }
    reply.exit().ok()?;
    Some(objects)
}

fn native_path(system: Option<&Bus>, object: &CStr) -> Option<PathBuf> {
    let mut reply = call(system, UPOWER, object, c"org.freedesktop.DBus.Properties", c"Get",
        &[BACKLIGHT, c"NativePath"])?;
    if !reply.signature_is(c"v") || !reply.enter(b'v', c"s").ok()? {
        return None;
    }
    let path = reply.string_up_to(b's', 4096)?;
    reply.exit().ok()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

struct Monitor<'a> {
    system: Option<&'a Bus>,
    session: Option<&'a Bus>,
    own_native: Option<PathBuf>,
    refresh: Refresh,
}

impl Monitor<'_> {
    fn observe(&mut self, sysfs: &Path) -> Observation {
        self.observe_attachment(attached(sysfs, read_sysfs))
    }

    fn observe_attachment(&mut self, led: Option<PathBuf>) -> Observation {
        let mut state = Observation::default();
        if let Some(led) = led {
            state.pogo = true;
            self.own_native = Some(led);
        }

        if let Some(maximum) = brightness(call(
            self.system, UPOWER, BACKLIGHT_PATH, BACKLIGHT, c"GetMaxBrightness", &[],
        )) {
            state.upower_max = maximum;
            if let Some(objects) = kbd_objects(self.system) {
                // Keep the admitted path until UPower removes the corresponding object.
                let own = self.own_native.as_ref().is_some_and(|own| {
                    objects.iter().any(|object| {
                        native_path(self.system, object)
                            .is_some_and(|path| path.as_os_str() == own.as_os_str())
                    })
                });
                state.upower_ready = own == state.pogo && (!state.pogo || maximum >= 100);
            }
        }

        let supported = call(self.session, POWERDEVIL, POWERDEVIL_PATH, POWERDEVIL, c"isActionSupported",
            &[c"KeyboardBrightnessControl"])
            .filter(|reply| reply.signature_is(c"b"))
            .and_then(|mut reply| reply.basic(b'b'))
            .and_then(|value| value.as_bool());
        if let Some(supported) = supported {
            state.powerdevil_running = true;
            state.powerdevil_supported = supported;
            if supported {
                match brightness(call(self.session, POWERDEVIL, POWERDEVIL_ACTION_PATH, POWERDEVIL_ACTION,
                    c"keyboardBrightnessMax", &[])) {
                    Some(maximum) => state.powerdevil_max = maximum,
                    None => state.powerdevil_running = false,
                }
            }
        }
        state
    }

    fn refresh_if_stale(&mut self, state: &Observation) {
        if self.refresh.decide(state) {
            let reply = call(self.session, c"org.freedesktop.systemd1", c"/org/freedesktop/systemd1",
                c"org.freedesktop.systemd1.Manager", c"TryRestartUnit",
                &[c"plasma-powerdevil.service", c"replace"]);
            if reply.is_some() {
                println!("Pogo backlight changed; existing PowerDevil service re-detect requested");
            } else {
                println!("PowerDevil re-detect request failed; no hardware operation attempted");
            }
        }
    }

    fn run(&mut self, sysfs: &Path, system: &Bus, session: &Bus) -> io::Result<()> {
        system.set_timeout(CALL_TIMEOUT)?;
        session.set_timeout(CALL_TIMEOUT)?;
        let wake = Rc::new(Cell::new(true));
        let path_change = |wake: Rc<Cell<bool>>| move |message: &mut Message| {
            if message.signature_is(c"o") && message.string_up_to(b'o', 1024)
                .is_some_and(|path| path.starts_with(BACKLIGHT_CHILD))
            {
                wake.set(true);
            }
        };
        let owner_change = |wake: Rc<Cell<bool>>| move |message: &mut Message| {
            if message.signature_is(c"sss") {
                wake.set(true);
            }
        };
        let _added = system.subscribe(c"type='signal',sender='org.freedesktop.UPower',path='/org/freedesktop/UPower',interface='org.freedesktop.UPower',member='DeviceAdded'",
            path_change(Rc::clone(&wake)))?;
        let _removed = system.subscribe(c"type='signal',sender='org.freedesktop.UPower',path='/org/freedesktop/UPower',interface='org.freedesktop.UPower',member='DeviceRemoved'",
            path_change(Rc::clone(&wake)))?;
        let _upower_owner = system.subscribe(c"type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.freedesktop.UPower'",
            owner_change(Rc::clone(&wake)))?;
        let _powerdevil_owner = session.subscribe(c"type='signal',sender='org.freedesktop.DBus',path='/org/freedesktop/DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.kde.Solid.PowerManagement'",
            owner_change(Rc::clone(&wake)))?;
        let mut deadline = None;
        let mut attempts = 0;
        loop {
            // Both buses get service before polling again, even during a burst of messages.
            let mut pending = false;
            for bus in [system, session] {
                for step in 0..32 {
                    if !bus.process()? {
                        break;
                    }
                    pending |= step == 31;
                }
            }
            if wake.replace(false) {
                attempts = 0;
                deadline = Some(Instant::now() + SETTLING_INTERVAL);
            }
            if deadline.is_some_and(|when| when <= Instant::now()) {
                let state = self.observe(sysfs);
                self.refresh_if_stale(&state);
                attempts += 1;
                deadline = (attempts < MAX_ATTEMPTS).then(|| Instant::now() + SETTLING_INTERVAL);
                continue;
            }
            if pending {
                continue;
            }
            let mut fds = [system.poll_fd()?, session.poll_fd()?];
            let timeout = deadline.map_or(-1, |when| {
                when.saturating_duration_since(Instant::now()).as_millis().max(1) as i32
            });
            // An idle monitor waits indefinitely for an event from one of the two buses.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
    }
}

pub fn run(arguments: &[OsString]) -> u8 {
    let [mode] = arguments else { return 2; };
    let bridge_condition = mode == "--bridge-attached";
    if !bridge_condition && mode != "--check" && mode != "--monitor" {
        return 2;
    }
    let sysfs = Path::new("/sys");
    let identity = read_sysfs(&sysfs.join("firmware/devicetree/base/compatible"));
    if !identity.as_deref().is_some_and(supported_board) {
        return if bridge_condition { 255 } else { 0 };
    }
    if bridge_condition {
        return if attached(sysfs, read_sysfs).is_some() { 0 } else { 255 };
    }
    let kde = std::env::var_os("XDG_CURRENT_DESKTOP").is_some_and(|desktops| {
        desktops.as_bytes().split(|byte| *byte == b':').any(|desktop| desktop == b"KDE")
    });
    if !kde {
        return 0;
    }
    let system = Bus::open(false);
    let session = Bus::open(true);
    let mut monitor = Monitor {
        system: system.as_ref(),
        session: session.as_ref(),
        own_native: None,
        refresh: Refresh::default(),
    };
    if mode == "--check" {
        let state = monitor.observe(sysfs);
        println!("pogo_backlight={} upower_ready={} upower_max={} powerdevil_running={} powerdevil_supported={}",
            u8::from(state.pogo), u8::from(state.upower_ready), state.upower_max,
            u8::from(state.powerdevil_running), u8::from(state.powerdevil_supported));
        return 0;
    }
    let (Some(system), Some(session)) = (&system, &session) else {
        eprintln!("Pogo backlight monitor needs the system and session buses");
        return 1;
    };
    if let Err(error) = monitor.run(sysfs, system, session) {
        eprintln!("Pogo backlight monitor lost a bus connection: {error}");
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bus::Argument;
    use std::io::{BufRead, BufReader};
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::symlink;
    use std::process::{Child, Command, Stdio};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let template = std::env::temp_dir().join("uke-pogo-desktop.XXXXXX");
            let mut name = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
            assert!(!unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) }.is_null());
            name.pop();
            Self(PathBuf::from(OsString::from_vec(name)))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn admits_the_exact_board_led_driver_and_attached_bridge() {
        let fixture = Scratch::new();
        let sysfs = fixture.0.as_path();
        let client = sysfs.join("devices/platform/pogo");
        let led = client.join("leds").join(LED);
        let class = sysfs.join("class/leds");
        let driver = sysfs.join(DRIVER);
        let node = sysfs.join(DEVICE_TREE_NODE);
        for directory in [&led, &class, &driver, &node] {
            fs::create_dir_all(directory).unwrap();
        }
        symlink(&client, led.join("device")).unwrap();
        symlink(&driver, client.join("driver")).unwrap();
        symlink(&node, client.join("of_node")).unwrap();
        let probe = || attached(sysfs, |path| fs::read(path).ok());
        assert!(probe().is_none());
        symlink(&led, class.join(LED)).unwrap();
        fs::write(led.join("max_brightness"), b"100\n").unwrap();
        assert!(probe().is_none());
        fs::write(client.join("bridge_health"), b"attached=1\nframes=0\n").unwrap();
        assert_eq!(probe().as_deref(), Some(led.as_path()));
        fs::write(client.join("bridge_health"), b"attached=0\n").unwrap();
        assert!(probe().is_none());
        fs::write(client.join("bridge_health"), b"attached=1\n").unwrap();
        fs::write(led.join("max_brightness"), b"100").unwrap();
        assert!(probe().is_none());
        fs::write(led.join("max_brightness"), b"255\n").unwrap();
        assert!(probe().is_none());
        fs::write(led.join("max_brightness"), b"100\n").unwrap();
        fs::remove_file(client.join("driver")).unwrap();
        symlink(sysfs, client.join("driver")).unwrap();
        assert!(probe().is_none());
        fs::remove_file(client.join("driver")).unwrap();
        symlink(driver, client.join("driver")).unwrap();
        fs::remove_file(client.join("of_node")).unwrap();
        symlink(sysfs, client.join("of_node")).unwrap();
        assert!(probe().is_none());
        assert!(read_sysfs(&led.join("max_brightness")).is_none());
        assert!(supported_board(b"xiaomi,uke\0qcom,sm7675\0"));
        assert!(!supported_board(b"xiaomi,uke\0qcom,sm7675"));
        assert!(!supported_board(b"xiaomi,other\0qcom,sm7675\0"));
    }

    #[test]
    fn refreshes_once_per_attachment_edge_and_leaves_other_keyboards_alone() {
        let mut refresh = Refresh::default();
        let mut state = Observation {
            upower_ready: true,
            powerdevil_running: true,
            ..Observation::default()
        };
        assert!(!refresh.decide(&state));

        state.pogo = true;
        state.upower_ready = false;
        assert!(!refresh.decide(&state));
        state.upower_ready = true;
        state.upower_max = 100;
        assert!(refresh.decide(&state));
        assert!(!refresh.decide(&state));
        state.powerdevil_supported = true;
        state.powerdevil_max = 100;
        assert!(!refresh.decide(&state));

        state.pogo = false;
        state.upower_ready = false;
        assert!(!refresh.decide(&state));
        state.upower_ready = true;
        state.upower_max = 0;
        state.powerdevil_running = false;
        assert!(!refresh.decide(&state));
        state.powerdevil_running = true;
        assert!(refresh.decide(&state));
        assert!(!refresh.decide(&state));

        state.pogo = true;
        state.upower_max = 100;
        state.powerdevil_supported = false;
        state.powerdevil_max = 0;
        assert!(refresh.decide(&state));
        state.pogo = false;
        state.upower_max = 50;
        state.powerdevil_supported = true;
        state.powerdevil_max = 50;
        assert!(!refresh.decide(&state));
        state.powerdevil_supported = false;
        assert!(!refresh.decide(&state));
    }

    #[test]
    #[ignore = "requires UPower, PowerDevil and systemd stubs on private D-Bus"]
    fn private_bus_checks_native_paths_and_restarts_only_the_existing_unit() {
        struct Fixture(Child);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        assert!(std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap().starts_with("unix:path=/tmp/"));
        let executable = std::env::var_os("UKE_POGO_DESKTOP_FIXTURE").unwrap();
        let mut fixture = Fixture(Command::new(executable).stdout(Stdio::piped()).spawn().unwrap());
        let mut ready = String::new();
        BufReader::new(fixture.0.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready, "ready\n");

        let bus = Bus::open(true).unwrap();
        let mut monitor = Monitor {
            system: Some(&bus),
            session: Some(&bus),
            own_native: None,
            refresh: Refresh::default(),
        };
        let count = || {
            bus.call_activating(UPOWER, UPOWER_PATH, UPOWER, c"RefreshCount", &[], "Missing fixture count")
                .unwrap().unsigned().unwrap()
        };
        let native = PathBuf::from("/sys/devices/fixture/leds/uke-pogo::kbd_backlight");
        let state = monitor.observe_attachment(Some(native.clone()));
        assert!(state.pogo && state.upower_ready && state.powerdevil_running);
        assert!(!state.powerdevil_supported);
        assert_eq!(state.upower_max, 100);
        monitor.refresh_if_stale(&state);
        monitor.refresh_if_stale(&state);
        assert_eq!(count(), 1);
        let state = monitor.observe_attachment(Some(native));
        assert!(state.powerdevil_supported);
        assert_eq!(state.powerdevil_max, 100);
        monitor.refresh_if_stale(&state);
        assert_eq!(count(), 1);

        bus.call_activating(UPOWER, UPOWER_PATH, UPOWER, c"DetachWithOtherKeyboard", &[],
            "Could not detach fixture keyboard").unwrap();
        let state = monitor.observe_attachment(None);
        assert!(!state.pogo);
        assert!(state.upower_ready && state.powerdevil_supported);
        assert_eq!((state.upower_max, state.powerdevil_max), (50, 100));
        monitor.refresh_if_stale(&state);
        let state = monitor.observe_attachment(None);
        assert!(state.powerdevil_supported);
        assert_eq!((state.upower_max, state.powerdevil_max), (50, 50));
        monitor.refresh_if_stale(&state);
        assert_eq!(count(), 2);

        bus.call_activating(UPOWER, UPOWER_PATH, UPOWER, c"FailBrightness", &[Argument::Boolean(true)],
            "Could not change fixture brightness reply").unwrap();
        let state = monitor.observe_attachment(None);
        assert!(!state.upower_ready);
        monitor.refresh_if_stale(&state);
        assert_eq!(count(), 2);
        println!("Rust pogo desktop native wire: no activation, native paths and existing-unit refresh passed");
    }
}

#[cfg(feature = "pogo-auth-runtime")]
pub(crate) fn authentication_bridge_attached() -> bool {
    let sysfs = Path::new("/sys");
    read_sysfs(&sysfs.join("firmware/devicetree/base/compatible"))
        .is_some_and(|identity| supported_board(&identity))
        && attached(sysfs, read_sysfs).is_some()
}
