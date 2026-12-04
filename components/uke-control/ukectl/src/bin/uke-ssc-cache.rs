// SPDX-License-Identifier: GPL-3.0-or-later
// Port of the SSC32 cache helper carried by the Uke FastRPC provider.

use std::ffi::{CStr, CString, OsStr};
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const PERSIST: &str = "mnt/vendor/persist/sensors/registry";
const CONFIG: &str = "usr/share/uke-sensors/odm";
const PROFILE: &str = "usr/share/uke-sensors/sns_reg.conf";
const PLUGIN: &str = "usr/lib/firmware/qcom/uke/sensors/sns_tppe.so";
const CACHED_CONFIG: &str = "sensors/config";
const CACHED_PROFILE: &str = "sensors/sns_reg.conf";
const CACHED_PLUGIN: &str = "dsp/adsp/sns_tppe.so";
const SOC_FIELDS: [&str; 6] = [
    "hw_platform", "platform_subtype", "platform_subtype_id", "platform_version", "soc_id",
    "revision",
];

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(info) => Ok(Some(info)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn owned_directory(path: &Path, forbidden: u32) -> bool {
    // geteuid has no arguments and cannot fail.
    let uid = unsafe { libc::geteuid() };
    fs::symlink_metadata(path).is_ok_and(|info| {
        info.is_dir() && info.uid() == uid && info.mode() & forbidden == 0
    })
}

fn exclusive_lock(base: &Path) -> io::Result<File> {
    let check = || {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(base.join("registry.lock"))?;
        let info = file.metadata()?;
        let uid = unsafe { libc::geteuid() };
        if !info.is_file() || info.uid() != uid || info.nlink() != 1 || info.mode() & 0o077 != 0 {
            return Err(invalid("Invalid SSC registry lock"));
        }
        // The returned File keeps this lock held until the transaction finishes.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(file)
    };
    check().map_err(|_| {
        invalid("SSC cache requires a private lock and stopped file-service readers")
    })
}

fn read_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Unsupported SSC input file type"));
    }
    Ok(file)
}

fn streams_match(mut left: impl BufRead, mut right: impl BufRead) -> io::Result<bool> {
    loop {
        let a = left.fill_buf()?;
        let b = right.fill_buf()?;
        let count = a.len().min(b.len());
        if count == 0 {
            return Ok(a.is_empty() && b.is_empty());
        }
        if a[..count] != b[..count] {
            return Ok(false);
        }
        left.consume(count);
        right.consume(count);
    }
}

fn same_input(source: &Path, cached: &Path) -> io::Result<bool> {
    let (Some(a), Some(b)) = (metadata(source)?, metadata(cached)?) else {
        return Ok(false);
    };
    if a.is_dir() && b.is_dir() {
        let mut count = 0;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            if !same_input(&entry.path(), &cached.join(entry.file_name()))? {
                return Ok(false);
            }
            count += 1;
        }
        for entry in fs::read_dir(cached)? {
            entry?;
            if count == 0 {
                return Ok(false);
            }
            count -= 1;
        }
        return Ok(count == 0);
    }
    if !a.is_file() || !b.is_file() || a.len() != b.len() {
        return Ok(false);
    }
    streams_match(BufReader::new(read_file(source)?), BufReader::new(read_file(cached)?))
}

struct Inputs {
    config: PathBuf,
    plugin: PathBuf,
    oem: bool,
}

fn default_inputs(root: &Path) -> Inputs {
    let packaged = Inputs { config: root.join(CONFIG), plugin: root.join(PLUGIN), oem: false };
    let resources = root.join("run/uke-oem-resources");
    let selected = resources.join("selected");
    let config = selected.join("odm");
    let plugin = selected.join("sns_tppe.so");
    if owned_directory(&resources, 0o022)
        && owned_directory(&selected, 0o022)
        && same_input(&packaged.config, &config).unwrap_or(false)
        && same_input(&packaged.plugin, &plugin).unwrap_or(false)
    {
        return Inputs { config, plugin, oem: true };
    }
    packaged
}

fn copy_input(source: &Path, destination: &Path) -> io::Result<()> {
    let info = fs::symlink_metadata(source)?;
    if info.is_dir() {
        // The top-level staging directory already exists and is private.
        match fs::create_dir(destination) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(destination)?.is_dir() => (),
            Err(error) => return Err(error),
        }
        fs::set_permissions(destination, Permissions::from_mode(0o700))?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            copy_input(&entry.path(), &destination.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if !info.is_file() {
        return Err(invalid("Unsupported SSC input file type"));
    }
    let mut input = BufReader::new(read_file(source)?);
    let output = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(destination)?;
    output.set_permissions(Permissions::from_mode(0o600))?;
    let mut output = BufWriter::new(output);
    io::copy(&mut input, &mut output)?;
    output.flush()?;
    drop(output);
    // Sysfs attributes may report a different size from their readable bytes.
    if !streams_match(BufReader::new(read_file(source)?), BufReader::new(read_file(destination)?))? {
        return Err(invalid("SSC cache input comparison failed"));
    }
    Ok(())
}

fn complete_generation(state: &Path) -> bool {
    let directory = |name: &str| fs::symlink_metadata(state.join(name)).is_ok_and(|info| info.is_dir());
    let file = |name: &str| fs::symlink_metadata(state.join(name)).is_ok_and(|info| info.is_file());
    fs::symlink_metadata(state).is_ok_and(|info| info.is_dir())
        && ["sensors", "sensors/persist", CACHED_CONFIG, "dsp", "dsp/adsp"]
            .into_iter()
            .all(directory)
        && ["sensors/persist/sns_reg_version", "sensors/config/json.lst", CACHED_PLUGIN]
            .into_iter()
            .all(file)
}

fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| invalid("Invalid SSC cache path"))
}

struct Staging(PathBuf);

impl Staging {
    fn new(base: &Path) -> io::Result<Self> {
        let mut buffer = c_path(&base.join(".seed.XXXXXX"))?.into_bytes_with_nul();
        // mkdtemp replaces the six trailing X bytes in this writable C string.
        let result = unsafe { libc::mkdtemp(buffer.as_mut_ptr().cast()) };
        if result.is_null() {
            return Err(io::Error::last_os_error());
        }
        let name = unsafe { CStr::from_ptr(result) };
        Ok(Self(PathBuf::from(OsStr::from_bytes(name.to_bytes()))))
    }

    fn publish(&self, state: &Path, existing: bool) -> io::Result<()> {
        if !existing {
            return fs::rename(&self.0, state);
        }
        let staging = c_path(&self.0)?;
        let current = c_path(state)?;
        // Both paths are under the same locked RAM cache. Exchange keeps state visible.
        if unsafe {
            libc::renameat2(libc::AT_FDCWD, staging.as_ptr(), libc::AT_FDCWD,
                            current.as_ptr(), libc::RENAME_EXCHANGE)
        } != 0 {
            return Err(invalid("Cannot atomically refresh the SSC cache generation"));
        }
        fs::remove_dir_all(&self.0)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn seed(root: &Path, base: &Path) -> io::Result<()> {
    if !owned_directory(base, 0o022) {
        return Err(invalid("SSC cache base must be an owned directory without shared write access"));
    }
    let _lock = exclusive_lock(base)?;
    let inputs = default_inputs(root);
    let origin = if inputs.oem { "verified OEM reference" } else { "packaged fallback" };
    eprintln!("SSC default inputs: {origin}");
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let name = entry.file_name();
        let bytes = name.as_bytes();
        if bytes.starts_with(b".seed.") && bytes.len() == 12 {
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }

    let state = base.join("state");
    let existing = metadata(&state)?.is_some();
    if existing {
        if !complete_generation(&state) {
            return Err(invalid("Incomplete existing SSC state"));
        }
        if same_input(&inputs.config, &state.join(CACHED_CONFIG))?
            && same_input(&root.join(PROFILE), &state.join(CACHED_PROFILE))?
            && same_input(&inputs.plugin, &state.join(CACHED_PLUGIN))?
        {
            return Ok(());
        }
    }

    let legacy = root.join("run/uke-ssc");
    let legacy_state = legacy.join("state");
    let importing = !existing && base != legacy.as_path() && metadata(&legacy_state)?.is_some();
    let _legacy_lock = if importing {
        if !owned_directory(&legacy, 0o077) || !owned_directory(&legacy_state, 0o077) {
            return Err(invalid("Legacy SSC cache must be an owned private directory"));
        }
        let lock = exclusive_lock(&legacy)?;
        if !complete_generation(&legacy_state) {
            return Err(invalid("Cannot migrate an incomplete legacy SSC generation"));
        }
        Some(lock)
    } else {
        None
    };

    let staging = Staging::new(base)?;
    let generation = &staging.0;
    if existing || importing {
        copy_input(if existing { &state } else { &legacy_state }, generation)?;
        fs::remove_dir_all(generation.join(CACHED_CONFIG))?;
    } else {
        fs::create_dir(generation.join("sensors"))?;
        fs::create_dir_all(generation.join("dsp/adsp"))?;
        fs::create_dir(generation.join("socinfo"))?;
        copy_input(&root.join(PERSIST), &generation.join("sensors/persist"))?;
    }
    copy_input(&inputs.config, &generation.join(CACHED_CONFIG))?;
    copy_input(&root.join(PROFILE), &generation.join(CACHED_PROFILE))?;
    copy_input(&inputs.plugin, &generation.join(CACHED_PLUGIN))?;
    for name in SOC_FIELDS {
        copy_input(&root.join("sys/devices/soc0").join(name), &generation.join("socinfo").join(name))?;
    }
    if !complete_generation(generation) {
        return Err(invalid("Required SSC registry/configuration is absent"));
    }
    staging.publish(&state, existing)
}

fn main() -> ExitCode {
    match seed(Path::new("/"), Path::new("/run/uke-ssc/fedora")) {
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
    use std::os::unix::fs::symlink;

    fn write(path: impl AsRef<Path>, value: &[u8]) {
        let path = path.as_ref();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }

    struct Fixture {
        root: Staging,
        legacy: PathBuf,
        base: PathBuf,
    }

    const REGISTRY: &str = "sensors/persist/registry/calibration";
    const VERSION: &str = "sensors/persist/sns_reg_version";

    impl Fixture {
        fn new() -> Self {
            let root = Staging::new(&std::env::temp_dir()).unwrap();
            let legacy = root.0.join("run/uke-ssc");
            let base = legacy.join("fedora");
            fs::create_dir_all(&base).unwrap();
            for path in [&legacy, &base] {
                fs::set_permissions(path, Permissions::from_mode(0o700)).unwrap();
            }
            write(root.0.join(PERSIST).join("registry/calibration"), b"public factory vector");
            write(root.0.join(PERSIST).join("sns_reg_version"), b"1");
            write(root.0.join(CONFIG).join("json.lst"), b"public config");
            write(root.0.join(PROFILE), b"public profile");
            write(root.0.join(PLUGIN), b"public DSP fixture");
            for name in SOC_FIELDS {
                write(root.0.join("sys/devices/soc0").join(name), b"public SoC field");
            }
            Self { root, legacy, base }
        }

        fn seed(&self) -> io::Result<()> {
            seed(&self.root.0, &self.base)
        }

        fn legacy_seed(&self) {
            seed(&self.root.0, &self.legacy).unwrap();
        }

        fn assert_factory_unchanged(&self) {
            assert_eq!(fs::read(self.root.0.join(PERSIST).join("registry/calibration")).unwrap(),
                       b"public factory vector");
        }

        fn assert_no_staging(&self) {
            assert!(fs::read_dir(&self.base).unwrap().all(|entry| {
                !entry.unwrap().file_name().as_bytes().starts_with(b".seed.")
            }));
        }
    }

    #[test]
    fn preserves_factory_legacy_and_independent_warm_generations() {
        let f = Fixture::new();
        let state = f.base.join("state");
        let legacy = f.legacy.join("state");
        f.seed().unwrap();
        assert_eq!(fs::read(state.join(REGISTRY)).unwrap(), b"public factory vector");
        assert_eq!(fs::metadata(state.join(REGISTRY)).unwrap().mode() & 0o777, 0o600);
        fs::remove_dir_all(&state).unwrap();

        f.legacy_seed();
        write(legacy.join(REGISTRY), b"public accepted RAM change");
        write(legacy.join("sensors/persist/runtime-only"), b"public parent-level state");
        f.seed().unwrap();
        assert!(same_input(&state, &legacy).unwrap());

        write(state.join(REGISTRY), b"public new RAM change");
        write(legacy.join(REGISTRY), b"public later old change");
        let before = fs::metadata(&state).unwrap().ino();
        f.seed().unwrap();
        assert_eq!(fs::metadata(&state).unwrap().ino(), before);
        let config = f.root.0.join(CONFIG);
        write(config.join("json.lst"), b"public replacement config");
        f.seed().unwrap();
        assert_ne!(fs::metadata(&state).unwrap().ino(), before);
        assert_eq!(fs::read(state.join(REGISTRY)).unwrap(), b"public new RAM change");
        assert_eq!(fs::read(legacy.join(REGISTRY)).unwrap(), b"public later old change");
        assert_eq!(fs::read(state.join("sensors/persist/runtime-only")).unwrap(), b"public parent-level state");
        assert!(same_input(&config, &state.join(CACHED_CONFIG)).unwrap());
        f.assert_no_staging();

        fs::remove_dir_all(&state).unwrap();
        write(legacy.join(REGISTRY), b"public rollback session change");
        f.seed().unwrap();
        assert_eq!(fs::read(state.join(REGISTRY)).unwrap(), b"public rollback session change");
        f.assert_factory_unchanged();
    }

    #[test]
    fn refuses_live_readers_unsafe_paths_and_incomplete_generations() {
        let f = Fixture::new();
        f.legacy_seed();
        let legacy = f.legacy.join("state");
        let reader = File::open(f.legacy.join("registry.lock")).unwrap();
        assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) }, 0);
        assert!(f.seed().unwrap_err().to_string().contains("stopped file-service readers"));
        drop(reader);
        let reader = File::open(f.base.join("registry.lock")).unwrap();
        assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) }, 0);
        assert!(f.seed().unwrap_err().to_string().contains("stopped file-service readers"));
        drop(reader);

        let lock = f.base.join("registry.lock");
        let extra_link = f.base.join("other-link");
        fs::hard_link(&lock, &extra_link).unwrap();
        assert!(f.seed().is_err());
        fs::remove_file(extra_link).unwrap();
        fs::set_permissions(&legacy, Permissions::from_mode(0o740)).unwrap();
        assert!(f.seed().unwrap_err().to_string().contains("owned private directory"));
        fs::set_permissions(&legacy, Permissions::from_mode(0o700)).unwrap();

        let saved = legacy.join("saved-version");
        fs::rename(legacy.join(VERSION), &saved).unwrap();
        assert!(f.seed().unwrap_err().to_string().contains("incomplete legacy"));
        symlink(&saved, legacy.join(VERSION)).unwrap();
        assert!(f.seed().unwrap_err().to_string().contains("incomplete legacy"));
        fs::remove_file(legacy.join(VERSION)).unwrap();
        fs::rename(saved, legacy.join(VERSION)).unwrap();
        let link = legacy.join("sensors/persist/registry/foreign");
        symlink(f.root.0.join(PROFILE), &link).unwrap();
        assert!(f.seed().unwrap_err().to_string().contains("Unsupported SSC input"));
        assert!(!f.base.join("state").exists());
        f.assert_no_staging();
        fs::remove_file(link).unwrap();
        f.seed().unwrap();

        let state = f.base.join("state");
        let parked = f.base.join("parked");
        fs::rename(&state, &parked).unwrap();
        symlink(&parked, &state).unwrap();
        assert!(f.seed().unwrap_err().to_string().contains("Incomplete existing SSC state"));
        assert!(fs::symlink_metadata(state).unwrap().is_symlink());
        assert!(complete_generation(&parked));
    }

    #[test]
    fn refresh_failure_keeps_the_old_generation_and_cleans_staging() {
        let f = Fixture::new();
        f.seed().unwrap();
        let state = f.base.join("state");
        let before = fs::metadata(&state).unwrap().ino();
        let old_config = fs::read(state.join(CACHED_CONFIG).join("json.lst")).unwrap();
        let source = f.root.0.join(CONFIG).join("json.lst");
        write(source, b"public replacement config");
        // A missing SoC attribute fails after both the old state and new config are staged.
        let field = f.root.0.join("sys/devices/soc0/revision");
        fs::remove_file(&field).unwrap();
        assert!(f.seed().is_err());
        assert_eq!(fs::metadata(&state).unwrap().ino(), before);
        assert_eq!(fs::read(state.join(CACHED_CONFIG).join("json.lst")).unwrap(), old_config);
        f.assert_no_staging();
        f.assert_factory_unchanged();

        let stale = f.base.join(".seed.ABCDEF");
        symlink(&state, &stale).unwrap();
        write(field, b"public replacement SoC field");
        f.seed().unwrap();
        assert!(metadata(&stale).unwrap().is_none());
        assert_eq!(fs::read(state.join("socinfo/revision")).unwrap(), b"public replacement SoC field");
        f.assert_no_staging();
    }

    #[test]
    fn oem_defaults_require_identical_owned_plain_inputs() {
        let f = Fixture::new();
        let selected = f.root.0.join("run/uke-oem-resources/selected");
        let config = selected.join("odm");
        let plugin = selected.join("sns_tppe.so");
        assert!(!default_inputs(&f.root.0).oem);
        write(config.join("json.lst"), b"public config");
        write(&plugin, b"public DSP fixture");
        for path in [selected.parent().unwrap(), selected.as_path()] {
            fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
        }
        assert!(default_inputs(&f.root.0).oem);

        let extra = config.join("extra");
        write(&extra, b"public extra entry");
        assert!(!default_inputs(&f.root.0).oem);
        fs::remove_file(extra).unwrap();
        write(&plugin, b"public DSP Fixture");
        assert!(!default_inputs(&f.root.0).oem);
        write(&plugin, b"public DSP fixture");
        fs::set_permissions(&selected, Permissions::from_mode(0o775)).unwrap();
        assert!(!default_inputs(&f.root.0).oem);
        fs::set_permissions(&selected, Permissions::from_mode(0o755)).unwrap();
        fs::remove_file(&plugin).unwrap();
        symlink(f.root.0.join(PLUGIN), plugin).unwrap();
        assert!(!default_inputs(&f.root.0).oem);
        f.seed().unwrap();
        assert_eq!(fs::read(f.base.join("state").join(CACHED_PLUGIN)).unwrap(), b"public DSP fixture");
    }

    #[test]
    fn compares_all_bytes_across_different_read_boundaries() {
        let payload = b"registry\0binary\x01\xffpayload";
        let left = || BufReader::with_capacity(7, &payload[..]);
        assert!(streams_match(left(), BufReader::with_capacity(4, &payload[..])).unwrap());
        assert!(!streams_match(left(), BufReader::with_capacity(4, &payload[..payload.len() - 1])).unwrap());
    }
}
