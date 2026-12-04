// SPDX-License-Identifier: MIT

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const TRACEFS_MAGIC: libc::c_long = 0x7472_6163;
const INSTANCE: &str = "uke_shutdown";

struct Probe {
    event: &'static str,
    symbol: &'static [u8],
    definition: &'static [u8],
}

const PROBES: [Probe; 3] = [
    Probe {
        event: "role",
        symbol: b"usb_role_switch_set_role",
        definition: b"p:uke_shutdown/role usb_role_switch_set_role role=$arg2:u32\n",
    },
    Probe {
        event: "mode",
        symbol: b"dwc3_set_mode",
        definition: b"p:uke_shutdown/mode dwc3:dwc3_set_mode mode=$arg2:u32\n",
    },
    Probe {
        event: "host_exit",
        symbol: b"dwc3_host_exit",
        definition: b"p:uke_shutdown/host_exit dwc3:dwc3_host_exit\n",
    },
];

fn supported_board(data: &[u8]) -> bool {
    let mut device = false;
    let mut chip = false;
    for value in data.split(|&byte| byte == 0) {
        device |= value == b"xiaomi,uke";
        chip |= value == b"qcom,sm7675";
    }
    device && chip
}

fn owned_probe(line: &[u8]) -> bool {
    let Some((first, rest)) = line.split_first() else { return false };
    if !matches!(*first, b'p' | b'r') {
        return false;
    }
    let offset = rest.iter().take_while(|byte| byte.is_ascii_digit()).count();
    rest[offset..].starts_with(b":uke_shutdown/")
}

fn ensure_probes_available(probes: impl BufRead, functions: impl BufRead) -> io::Result<()> {
    for line in probes.split(b'\n') {
        if owned_probe(&line?) {
            return Err(io::Error::other("Existing Uke probe definitions preserved"));
        }
    }
    let mut found = [false; PROBES.len()];
    for line in functions.split(b'\n') {
        let line = line?;
        let symbol = line.split(|&byte| byte == b' ').next().unwrap_or_default();
        for (seen, probe) in found.iter_mut().zip(&PROBES) {
            *seen |= symbol == probe.symbol;
        }
        if found.iter().all(|&present| present) {
            return Ok(());
        }
    }
    let missing = found.iter().position(|&present| !present).unwrap();
    Err(io::Error::other(format!(
        "Required trace symbol unavailable: {}",
        String::from_utf8_lossy(PROBES[missing].symbol),
    )))
}

fn control(path: &Path, data: &[u8], append: bool) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.custom_flags(libc::O_NOFOLLOW);
    if append {
        options.append(true);
    } else {
        options.write(true).truncate(true);
    }
    let mut file = options.open(path)?;
    if file.write(data)? != data.len() {
        return Err(io::Error::new(io::ErrorKind::WriteZero, "Incomplete trace control write"));
    }
    Ok(())
}

struct Session {
    probe_control: PathBuf,
    instance: PathBuf,
    owned: usize,
}

impl Session {
    fn create(root: &Path) -> io::Result<Self> {
        let instance = root.join("instances").join(INSTANCE);
        match instance.symlink_metadata() {
            Ok(_) => return Err(io::Error::other("Existing Uke trace instance preserved")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        let probe_control = root.join("kprobe_events");
        let probes = BufReader::new(File::open(&probe_control)?);
        let functions = BufReader::new(File::open(root.join("available_filter_functions"))?);
        ensure_probes_available(probes, functions)?;
        fs::create_dir(&instance)?;
        Ok(Self { probe_control, instance, owned: 0 })
    }

    fn setup(&mut self) -> io::Result<File> {
        control(&self.instance.join("tracing_on"), b"0\n", false)?;
        control(&self.instance.join("buffer_size_kb"), b"64\n", false)?;
        control(&self.instance.join("trace_clock"), b"mono\n", false)?;
        for probe in &PROBES {
            control(&self.probe_control, probe.definition, true)?;
            self.owned += 1;
        }
        for probe in &PROBES {
            let path = self.instance.join("events").join(INSTANCE).join(probe.event);
            control(&path.join("trigger"), b"stacktrace:32\n", false)?;
            control(&path.join("enable"), b"1\n", false)?;
        }
        control(&self.instance.join("tracing_on"), b"1\n", false)?;
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(self.instance.join("trace_pipe"))
    }

    fn cleanup(self) -> io::Result<()> {
        let mut first = None;
        let mut record = |result: io::Result<()>| {
            if let Err(error) = result {
                first.get_or_insert(error);
            }
        };
        record(control(&self.instance.join("tracing_on"), b"0\n", false));
        let enable = self.instance.join("events").join(INSTANCE).join("enable");
        if enable.is_file() {
            record(control(&enable, b"0\n", false));
        }
        record(fs::remove_dir(&self.instance));
        for probe in &PROBES[..self.owned] {
            let remove = format!("-:{INSTANCE}/{}\n", probe.event);
            record(control(&self.probe_control, remove.as_bytes(), true));
        }
        first.map_or(Ok(()), Err)
    }
}

fn termination_fd() -> io::Result<OwnedFd> {
    let mut mask = MaybeUninit::<libc::sigset_t>::uninit();
    unsafe {
        libc::sigemptyset(mask.as_mut_ptr());
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::sigaddset(mask.as_mut_ptr(), signal);
        }
        if libc::sigprocmask(libc::SIG_BLOCK, mask.as_ptr(), std::ptr::null_mut()) < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::signalfd(-1, mask.as_ptr(), libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

fn print_trace(mut trace: File, termination: &OwnedFd, mut output: impl Write) -> io::Result<()> {
    let mut watchers = [
        libc::pollfd { fd: termination.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        libc::pollfd { fd: trace.as_raw_fd(), events: libc::POLLIN, revents: 0 },
    ];
    let mut bytes = [0; 8192];
    output.write_all(b"Uke shutdown trace ready: isolated buffer, three probes, at most 96 stack traces; no USB control writes\n")?;
    output.flush()?;
    loop {
        let ready = unsafe { libc::poll(watchers.as_mut_ptr(), watchers.len() as libc::nfds_t, -1) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if watchers[0].revents & libc::POLLIN != 0 {
            return Ok(());
        }
        if watchers.iter().any(|fd| fd.revents & (libc::POLLERR | libc::POLLNVAL) != 0) {
            return Err(io::Error::other("Trace pipe or termination descriptor failed"));
        }
        match trace.read(&mut bytes) {
            Ok(0) => return Ok(()),
            Ok(length) => {
                output.write_all(&bytes[..length])?;
                output.flush()?;
            }
            Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) => (),
            Err(error) => return Err(error),
        }
    }
}

fn run() -> io::Result<()> {
    if std::env::args_os().len() != 1 {
        return Err(io::Error::other("The Uke shutdown trace accepts no arguments"));
    }
    let mut filesystem = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::statfs(c"/sys/kernel/tracing".as_ptr(), filesystem.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    if unsafe { filesystem.assume_init() }.f_type != TRACEFS_MAGIC
        || !supported_board(&fs::read("/sys/firmware/devicetree/base/compatible")?)
    {
        return Err(io::Error::other("Uke shutdown trace needs tracefs on the fitted Uke board"));
    }
    let termination = termination_fd()?;
    let mut session = Session::create(Path::new("/sys/kernel/tracing"))?;
    let result = session.setup().and_then(|trace| print_trace(trace, &termination, io::stdout().lock()));
    let cleanup = session.cleanup();
    result.and(cleanup)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FUNCTIONS: &[u8] = b"usb_role_switch_set_role\ndwc3_set_mode [dwc3]\ndwc3_host_exit [dwc3]\n";

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            use std::os::unix::ffi::OsStringExt;

            let mut template = std::env::temp_dir().join("uke-shutdown-trace.XXXXXX").into_os_string().into_vec();
            template.push(0);
            let path = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
            assert!(!path.is_null());
            template.pop();
            Self(PathBuf::from(std::ffi::OsString::from_vec(template)))
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn admits_exact_board_and_preserves_existing_or_foreign_probe_namespaces() {
        assert!(supported_board(b"xiaomi,uke\0qcom,sm7675\0qcom,cliffs\0"));
        assert!(!supported_board(b"xiaomi,uke\0qcom,sm7675-subtype\0"));
        assert!(ensure_probes_available(b"p:foreign/role usb_role_switch_set_role\n".as_slice(), FUNCTIONS).is_ok());
        for line in [b"p:uke_shutdown/foreign".as_slice(), b"r128:uke_shutdown/owned"] {
            assert!(ensure_probes_available(line, FUNCTIONS).is_err());
        }
        let missing = b"usb_role_switch_set_role_suffix\ndwc3_set_mode [dwc3]\ndwc3_host_exit\n";
        assert!(ensure_probes_available(&[][..], missing.as_slice()).is_err());
    }

    #[test]
    fn cleans_all_owned_definitions_after_a_partial_setup_and_keeps_the_foreign_record() {
        let root = Temp::new();
        let probes = root.0.join("kprobe_events");
        let instance = root.0.join("instances").join(INSTANCE);
        fs::create_dir_all(instance.parent().unwrap()).unwrap();
        fs::write(&probes, b"p:foreign/unrelated usb_role_switch_set_role\n").unwrap();
        fs::write(root.0.join("available_filter_functions"), FUNCTIONS).unwrap();
        let mut session = Session::create(&root.0).unwrap();
        assert!(Session::create(&root.0).is_err());
        for control in ["tracing_on", "buffer_size_kb", "trace_clock"] {
            File::create(instance.join(control)).unwrap();
        }
        assert!(session.setup().is_err());
        assert_eq!(session.owned, 3);
        assert_eq!(fs::read(instance.join("buffer_size_kb")).unwrap(), b"64\n");
        assert_eq!(fs::read(instance.join("trace_clock")).unwrap(), b"mono\n");
        // Pseudo-files disappear with a tracefs instance. The fixture's regular
        // files make rmdir fail and exercise the remaining cleanup on that path.
        assert!(session.cleanup().is_err());
        assert_eq!(fs::read(instance.join("tracing_on")).unwrap(), b"0\n");
        let log = fs::read_to_string(probes).unwrap();
        assert!(log.starts_with("p:foreign/unrelated "));
        for probe in &PROBES {
            assert_eq!(log.lines().filter(|line| *line == format!("-:{INSTANCE}/{}", probe.event)).count(), 1);
        }
    }

    #[test]
    fn copies_a_finite_trace_and_prefers_a_ready_stop_descriptor() {
        let root = Temp::new();
        let trace = root.0.join("trace_pipe");
        fs::write(&trace, b"synthetic trace event\n").unwrap();
        for initial in [0, 1] {
            let raw = unsafe { libc::eventfd(initial, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
            assert!(raw >= 0);
            let stop = unsafe { OwnedFd::from_raw_fd(raw) };
            let mut output = Vec::new();
            print_trace(File::open(&trace).unwrap(), &stop, &mut output).unwrap();
            let output = String::from_utf8(output).unwrap();
            assert!(output.starts_with("Uke shutdown trace ready"));
            assert_eq!(output.contains("synthetic trace event"), initial == 0);
        }
    }
}
