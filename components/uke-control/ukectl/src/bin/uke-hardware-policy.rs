// SPDX-License-Identifier: MIT

use std::ffi::{CStr, OsStr};
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const BOARD: &str = "/sys/firmware/devicetree/base/compatible";
const CPU_TREE: &str = "/sys/devices/system/cpu";
const DSC: &str = "/sys/module/msm/parameters/uke_dsi_dsc_sharing";
const CONFIG: &str = "/etc/uke-control";
const STATE: &str = "/run/uke-control-cpu-sleep";
const CPU_SLEEP: &CStr = c"cpu-sleep";
const DSC_SHARING: &CStr = c"dsi-dsc-sharing";
const OFFLINE: &CStr = c"offline";
const JOURNAL_BOUND: u64 = 999 * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Failure(u8, &'static str);

const DENIED: Failure = Failure(77, "Hardware policy requires its authorized caller");
const DISABLED: Failure = Failure(1, "");
const USAGE: Failure = Failure(64, "Invalid hardware policy command");
const BAD_CAPACITY: Failure = Failure(65, "Invalid CPU capacity");
const BAD_JOURNAL: Failure = Failure(65, "Invalid CPU restore journal");
const IO: Failure = Failure(1, "Unable to read or publish hardware policy state");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preference { On, Off }

impl Preference {
    fn parse(value: &[u8]) -> Option<Self> {
        match value { b"on" => Some(Self::On), b"off" => Some(Self::Off), _ => None }
    }

    fn bytes(self) -> &'static [u8] {
        match self { Self::On => b"on\n", Self::Off => b"off\n" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command { Preflight, Offline, Restore, Loader, Set(&'static CStr, Preference) }

fn parse(arguments: &[&[u8]]) -> Result<Command, Failure> {
    match arguments {
        [b"cpu-preflight"] => Ok(Command::Preflight),
        [b"cpu-offline"] => Ok(Command::Offline),
        [b"cpu-restore"] => Ok(Command::Restore),
        [b"dsc-loader"] => Ok(Command::Loader),
        [b"cpu", value] => Preference::parse(value).map(|choice| Command::Set(CPU_SLEEP, choice)).ok_or(USAGE),
        [b"dsc", value] => Preference::parse(value).map(|choice| Command::Set(DSC_SHARING, choice)).ok_or(USAGE),
        _ => Err(USAGE),
    }
}

fn systemd_caller(pkexec: bool, id: Option<&OsStr>) -> bool {
    !pkexec && id.is_some_and(|id| {
        let id = id.as_bytes();
        id.len() == 32 && id.iter().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn board_is_uke(bytes: &[u8]) -> bool {
    let names = || bytes.split(|&byte| byte == 0);
    names().any(|name| name == b"xiaomi,uke") && names().any(|name| name == b"qcom,sm7675")
}

fn without_newlines(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().rposition(|&byte| byte != b'\n').map_or(0, |index| index + 1);
    &bytes[..end]
}

fn decimal(bytes: &[u8], digits: usize) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > digits || bytes[0] == b'0' || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

fn bounded(file: File, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

struct Store { directory: File, uid: u32 }

impl Store {
    fn open(path: &Path, uid: u32, mode: u32) -> io::Result<Self> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(path)?;
        let info = file.metadata()?;
        if info.uid() != uid || info.mode() & 0o7777 != mode {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Self { directory: file, uid })
    }

    fn lock(&self) -> Result<(), Failure> {
        // systemd serializes the normal lifecycle. This lock also excludes overlapping helpers.
        if unsafe { libc::flock(self.directory.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Failure(1, "Hardware policy state is busy"));
        }
        Ok(())
    }

    fn child(&self, name: &CStr, flags: libc::c_int, mode: libc::mode_t) -> io::Result<File> {
        // The filename is fixed and the directory descriptor is pinned by the caller.
        let fd = unsafe { libc::openat(self.directory.as_raw_fd(), name.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC, mode) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    fn read(&self, name: &CStr, mode: u32, limit: u64) -> io::Result<Option<Vec<u8>>> {
        let file = match self.child(name, libc::O_RDONLY | libc::O_NONBLOCK, 0) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let info = file.metadata()?;
        if !info.is_file() || info.uid() != self.uid || info.mode() & 0o7777 != mode || info.nlink() != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        bounded(file, limit).map(Some)
    }

    fn remove(&self, name: &CStr) -> io::Result<()> {
        if unsafe { libc::unlinkat(self.directory.as_raw_fd(), name.as_ptr(), 0) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
    }

    fn publish(&self, name: &CStr, mode: u32, data: &[u8]) -> io::Result<()> {
        // The directory lock covers this private temporary name, including an interrupted write.
        let temporary = c".uke-hardware-policy.next";
        self.remove(temporary)?;
        let mut file = self.child(temporary, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)?;
        let fd = self.directory.as_raw_fd();
        let result = file.write_all(data).and_then(|()| file.set_permissions(Permissions::from_mode(mode)))
            .and_then(|()| file.sync_all()).and_then(|()| {
                // Both names are relative to the same trusted directory descriptor.
                if unsafe { libc::renameat(fd, temporary.as_ptr(), fd, name.as_ptr()) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                self.directory.sync_all()
            });
        if result.is_err() { let _ = self.remove(temporary); }
        result
    }
}

fn saved(path: &Path, name: &CStr, uid: u32) -> Option<Preference> {
    let store = Store::open(path, uid, 0o755).ok()?;
    let bytes = store.read(name, 0o644, 32).ok()??;
    Preference::parse(without_newlines(&bytes))
}

fn save(path: &Path, name: &CStr, uid: u32, value: Preference) -> Result<(), Failure> {
    match DirBuilder::new().mode(0o755).create(path) {
        Ok(()) => fs::set_permissions(path, Permissions::from_mode(0o755)).map_err(|_| IO)?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(_) => return Err(IO),
    }
    let store = Store::open(path, uid, 0o755).map_err(|_| DENIED)?;
    store.lock()?;
    store.publish(name, 0o644, value.bytes()).map_err(|_| IO)?;
    if store.read(name, 0o644, 32).map_err(|_| IO)?.as_deref() != Some(value.bytes()) {
        return Err(IO);
    }
    Ok(())
}

trait Cpu {
    fn online(&self, index: u32) -> Option<bool>;
    fn capacity(&self, index: u32) -> Option<Vec<u8>>;
    fn indices(&self) -> io::Result<Vec<u32>>;
    fn write_online(&mut self, index: u32, online: bool) -> io::Result<()>;
}

struct SysCpu(&'static Path);

impl SysCpu {
    fn property(&self, index: u32, property: &str) -> PathBuf {
        self.0.join(format!("cpu{index}")).join(property)
    }

    fn read(&self, index: u32, property: &str) -> Option<Vec<u8>> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.property(index, property)).ok()?;
        bounded(file, 32).ok()
    }
}

impl Cpu for SysCpu {
    fn online(&self, index: u32) -> Option<bool> {
        match without_newlines(&self.read(index, "online")?) {
            b"1" => Some(true), b"0" => Some(false), _ => None,
        }
    }

    fn capacity(&self, index: u32) -> Option<Vec<u8>> { self.read(index, "cpu_capacity") }

    fn indices(&self) -> io::Result<Vec<u32>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.0)? { names.push(entry?.file_name()); }
        names.sort_unstable();
        Ok(names.iter().filter_map(|name| decimal(name.as_bytes().strip_prefix(b"cpu")?, 3)).collect())
    }

    fn write_online(&mut self, index: u32, online: bool) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.property(index, "online"))?;
        let attrs = file.metadata()?;
        let mut format = MaybeUninit::<libc::statfs>::uninit();
        // This privileged write is allowed only to the original kernel sysfs attribute.
        if !attrs.is_file() || attrs.uid() != 0 || attrs.mode() & 0o022 != 0
            || unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) } != 0
            || unsafe { format.assume_init() }.f_type != libc::SYSFS_MAGIC
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let bytes = if online { b"1\n" } else { b"0\n" };
        loop {
            match file.write(bytes) {
                Ok(2) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
                _ => return Err(io::ErrorKind::WriteZero.into()),
            }
        }
    }
}

fn supported_cpu(cpu: &impl Cpu) -> bool {
    cpu.online(0) == Some(true) && cpu.capacity(0).is_some()
        && cpu.online(3).is_some() && cpu.capacity(3).is_some()
}

fn restore(store: &Store, cpu: &mut impl Cpu) -> Result<(), Failure> {
    let Some(bytes) = store.read(OFFLINE, 0o600, JOURNAL_BOUND).map_err(|_| BAD_JOURNAL)? else { return Ok(()); };
    let mut failed = false;
    if !bytes.is_empty() {
        let rows = bytes.strip_suffix(b"\n").ok_or(BAD_JOURNAL)?;
        let indices = rows.split(|&byte| byte == b'\n').map(|row| decimal(row, 3).ok_or(BAD_JOURNAL))
            .collect::<Result<Vec<_>, _>>()?;
        for index in indices {
            if cpu.online(index) != Some(true)
                && (cpu.write_online(index, true).is_err() || cpu.online(index) != Some(true))
            {
                eprintln!("Uke CPU hotplug could not restore CPU {index}");
                failed = true;
            }
        }
    }
    if failed { return Err(Failure(1, "CPU restore journal preserved for retry")); }
    store.remove(OFFLINE).and_then(|()| store.directory.sync_all()).map_err(|_| IO)
}

fn offline(store: &Store, cpu: &mut impl Cpu) -> Result<bool, Failure> {
    let floor = cpu.capacity(0).and_then(|data| decimal(without_newlines(&data), 5)).ok_or(BAD_CAPACITY)?;
    restore(store, cpu)?;
    let mut candidates = Vec::new();
    for index in cpu.indices().map_err(|_| IO)? {
        if cpu.online(index) == Some(true) {
            let value = cpu.capacity(index).and_then(|data| decimal(without_newlines(&data), 5)).ok_or(BAD_CAPACITY)?;
            if value > floor { candidates.push(index); }
        }
    }
    let mut journal = String::new();
    for index in candidates {
        if cpu.online(index) != Some(true) { continue; }
        journal.push_str(&format!("{index}\n"));
        if store.publish(OFFLINE, 0o600, journal.as_bytes()).is_err() {
            restore(store, cpu)?;
            return Err(IO);
        }
        if cpu.write_online(index, false).is_err() || cpu.online(index) != Some(false) {
            eprintln!("Uke CPU hotplug failed at CPU {index}, restoring CPUs");
            restore(store, cpu)?;
            return Err(Failure(1, ""));
        }
    }
    Ok(!journal.is_empty())
}

fn run(command: Command) -> Result<(), Failure> {
    // The ownership comparisons use the effective identity, so an unprivileged caller cannot modify hardware state.
    let uid = unsafe { libc::geteuid() };
    let service = || systemd_caller(std::env::var_os("PKEXEC_UID").is_some(), std::env::var_os("INVOCATION_ID").as_deref());
    let applicable = || File::open(BOARD).and_then(|file| bounded(file, 4096)).is_ok_and(|bytes| board_is_uke(&bytes));
    let supported = |cpu: &SysCpu| applicable() && supported_cpu(cpu);
    let config = Path::new(CONFIG);
    let mut cpu = SysCpu(Path::new(CPU_TREE));
    match command {
        Command::Preflight => {
            if uid != 0 || saved(config, CPU_SLEEP, 0) != Some(Preference::On) || !supported(&cpu) {
                return Err(DISABLED);
            }
        }
        Command::Offline => {
            if !service() { return Err(DISABLED); }
            if uid != 0 { return Err(DENIED); }
            if !supported(&cpu) { return Err(DISABLED); }
            let store = Store::open(Path::new(STATE), uid, 0o700).map_err(|_| IO)?;
            store.lock()?;
            if offline(&store, &mut cpu)? { println!("Uke CPU hotplug suspended with efficiency cores online"); }
        }
        Command::Restore => {
            if uid != 0 || !service() { return Err(DENIED); }
            let store = match Store::open(Path::new(STATE), uid, 0o700) {
                Ok(store) => store,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(_) => return Err(IO),
            };
            store.lock()?;
            restore(&store, &mut cpu)?;
        }
        Command::Loader => {
            if !applicable() { return Err(DISABLED); }
            match saved(config, DSC_SHARING, 0) {
                Some(Preference::On) => println!("1"),
                Some(Preference::Off) => println!("0"),
                None => return Err(DISABLED),
            }
        }
        Command::Set(key, value) => {
            if key == CPU_SLEEP && !supported(&cpu) || key == DSC_SHARING && (!applicable() || File::open(DSC).is_err()) {
                return Err(DISABLED);
            }
            if uid != 0 { return Err(DENIED); }
            save(config, key, uid, value)?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    let tokens: Vec<_> = words.iter().map(|word| word.as_bytes()).collect();
    match parse(&tokens).and_then(run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure(status, message)) => {
            if !message.is_empty() { eprintln!("{message}"); }
            ExitCode::from(status)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::os::unix::fs::symlink;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let template = std::env::temp_dir().join("uke-hardware-policy.XXXXXX");
            let mut name = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
            // mkdtemp initializes the provided buffer and creates a private directory.
            let path = unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) };
            assert!(!path.is_null());
            let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
            Self(PathBuf::from(OsStr::from_bytes(bytes)))
        }

        fn store(&self) -> Store {
            Store::open(&self.0, unsafe { libc::geteuid() }, 0o700).unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    struct FakeCpu {
        online: BTreeMap<u32, bool>,
        writes: Vec<(u32, bool)>,
        invalid_capacity: Option<u32>,
        failed_offline: Option<u32>,
        failed_restore: Option<u32>,
    }

    impl FakeCpu {
        fn new() -> Self {
            Self { online: (0..8).map(|index| (index, index != 4)).collect(), writes: Vec::new(),
                invalid_capacity: None, failed_offline: None, failed_restore: None }
        }
    }

    impl Cpu for FakeCpu {
        fn online(&self, index: u32) -> Option<bool> { self.online.get(&index).copied() }

        fn capacity(&self, index: u32) -> Option<Vec<u8>> {
            self.online.contains_key(&index).then(|| {
                if Some(index) == self.invalid_capacity { return b"junk\n".to_vec(); }
                if index < 3 { b"385\n".to_vec() } else { b"874\n".to_vec() }
            })
        }

        fn indices(&self) -> io::Result<Vec<u32>> { Ok(self.online.keys().copied().filter(|index| *index != 0).collect()) }

        fn write_online(&mut self, index: u32, online: bool) -> io::Result<()> {
            self.writes.push((index, online));
            if online && Some(index) == self.failed_restore { return Err(io::ErrorKind::PermissionDenied.into()); }
            let value = self.online.get_mut(&index).ok_or(io::ErrorKind::NotFound)?;
            *value = online;
            if !online && Some(index) == self.failed_offline { return Err(io::ErrorKind::WriteZero.into()); }
            Ok(())
        }
    }

    #[test]
    fn admits_only_exact_policy_and_service_arguments() {
        assert_eq!(parse(&[b"cpu-preflight"]), Ok(Command::Preflight));
        assert_eq!(parse(&[b"cpu-offline"]), Ok(Command::Offline));
        assert_eq!(parse(&[b"cpu-restore"]), Ok(Command::Restore));
        assert_eq!(parse(&[b"dsc-loader"]), Ok(Command::Loader));
        assert_eq!(parse(&[b"dsc", b"on"]), Ok(Command::Set(DSC_SHARING, Preference::On)));
        assert_eq!(parse(&[b"cpu", b"off"]), Ok(Command::Set(CPU_SLEEP, Preference::Off)));
        assert_eq!(parse(&[b"cpu off"]), Err(USAGE));
        assert_eq!(parse(&[b"dsc", b"1"]), Err(USAGE));
        assert_eq!(parse(&[b"cpu-offline", b"--force"]), Err(USAGE));
        let invocation = OsStr::new("0123456789abcdef0123456789abcdef");
        assert!(systemd_caller(false, Some(invocation)));
        assert!(!systemd_caller(true, Some(invocation)));
        assert!(!systemd_caller(false, None));
        assert!(!systemd_caller(false, Some(OsStr::new("0123456789abcdef0123456789abcdeF"))));
        assert!(board_is_uke(b"xiaomi,uke\0qcom,sm7675\0"));
        assert!(!board_is_uke(b"xiaomi,uke\0qcom,sm7675x\0"));
    }

    #[test]
    fn saves_both_preferences_at_legacy_modes_and_rejects_untrusted_reads() {
        let scratch = Scratch::new();
        let config = scratch.0.join("config");
        let uid = unsafe { libc::geteuid() };
        assert_eq!(saved(&config, CPU_SLEEP, uid), None);
        save(&config, CPU_SLEEP, uid, Preference::On).unwrap();
        save(&config, DSC_SHARING, uid, Preference::Off).unwrap();
        assert_eq!(fs::metadata(&config).unwrap().mode() & 0o7777, 0o755);
        assert_eq!(fs::metadata(config.join("cpu-sleep")).unwrap().mode() & 0o7777, 0o644);
        assert_eq!(saved(&config, CPU_SLEEP, uid), Some(Preference::On));
        assert_eq!(saved(&config, DSC_SHARING, uid), Some(Preference::Off));
        save(&config, DSC_SHARING, uid, Preference::On).unwrap();
        assert_eq!(saved(&config, DSC_SHARING, uid), Some(Preference::On));
        let saved_cpu = config.join("cpu-sleep");
        let guard = scratch.0.join("protected");
        fs::write(&guard, b"untouched\n").unwrap();
        fs::remove_file(&saved_cpu).unwrap();
        symlink(&guard, &saved_cpu).unwrap();
        assert_eq!(saved(&config, CPU_SLEEP, uid), None);
        save(&config, CPU_SLEEP, uid, Preference::Off).unwrap();
        assert_eq!(fs::read(&guard).unwrap(), b"untouched\n");
        fs::set_permissions(saved_cpu, Permissions::from_mode(0o664)).unwrap();
        assert_eq!(saved(&config, CPU_SLEEP, uid), None);
        assert_eq!(saved(&config, DSC_SHARING, uid ^ 1), None);
    }

    #[test]
    fn offlines_only_previously_online_capacity_candidates_then_restores_them() {
        let scratch = Scratch::new();
        let store = scratch.store();
        store.lock().unwrap();
        assert!(scratch.store().lock().is_err());
        let mut cpu = FakeCpu::new();
        assert!(supported_cpu(&cpu));
        assert_eq!(offline(&store, &mut cpu), Ok(true));
        assert_eq!(cpu.writes, [(3, false), (5, false), (6, false), (7, false)]);
        assert_eq!(store.read(OFFLINE, 0o600, JOURNAL_BOUND).unwrap().unwrap(), b"3\n5\n6\n7\n");
        restore(&store, &mut cpu).unwrap();
        assert_eq!(cpu.writes[4..], [(3, true), (5, true), (6, true), (7, true)]);
        assert_eq!(cpu.online, FakeCpu::new().online);
        assert!(!scratch.0.join("offline").exists());
        restore(&store, &mut cpu).unwrap();
        assert_eq!(cpu.writes.len(), 8);
    }

    #[test]
    fn retries_an_incomplete_rollback_and_retains_the_exact_journal() {
        let scratch = Scratch::new();
        let store = scratch.store();
        store.lock().unwrap();
        let mut cpu = FakeCpu::new();
        cpu.failed_offline = Some(5);
        cpu.failed_restore = Some(3);
        assert!(offline(&store, &mut cpu).is_err());
        assert_eq!(cpu.writes, [(3, false), (5, false), (3, true), (5, true)]);
        assert_eq!(store.read(OFFLINE, 0o600, JOURNAL_BOUND).unwrap().unwrap(), b"3\n5\n");
        assert_eq!(cpu.online(3), Some(false));
        assert_eq!(cpu.online(5), Some(true));
        cpu.failed_restore = None;
        restore(&store, &mut cpu).unwrap();
        assert_eq!(cpu.writes.last(), Some(&(3, true)));
        assert_eq!(cpu.online, FakeCpu::new().online);
        assert!(!scratch.0.join("offline").exists());
    }

    #[test]
    fn validates_all_capacity_and_restore_input_before_attempting_writes() {
        let scratch = Scratch::new();
        let store = scratch.store();
        store.lock().unwrap();
        let mut cpu = FakeCpu::new();
        cpu.invalid_capacity = Some(7);
        assert_eq!(offline(&store, &mut cpu), Err(BAD_CAPACITY));
        assert!(cpu.writes.is_empty());
        cpu.online.insert(3, false);
        for invalid in [b"3\n0\n".as_slice(), b"3\n07\n", b"3\n7", b"3\n1000\n", b"3\n7\n\n"] {
            store.publish(OFFLINE, 0o600, invalid).unwrap();
            assert_eq!(restore(&store, &mut cpu), Err(BAD_JOURNAL));
            assert!(cpu.writes.is_empty());
            assert_eq!(fs::read(scratch.0.join("offline")).unwrap(), invalid);
        }
    }
}
