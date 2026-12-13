// SPDX-License-Identifier: MIT

use std::ffi::{CString, OsStr, OsString};
use std::fs::{self, DirBuilder, File};
use std::io::{self, Read, Write};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const GENERATED: &str = "uke-display-ddc";
const ENVIRONMENT: &str = "uke-display-ddc.env";
const CONFIG: &str = "ddcutil/ddcutilrc";

fn is_uke(sysfs: &Path) -> bool {
    let Ok(file) = File::open(sysfs.join("firmware/devicetree/base/compatible")) else { return false; };
    let mut compatible = Vec::new();
    file.take(4097).read_to_end(&mut compatible).is_ok() && compatible.len() <= 4096
        && compatible.split(|&byte| byte == 0).any(|name| name == b"xiaomi,uke")
}

fn load_options(sysfs: &Path) -> String {
    let mut options = String::from(" --disable-early-permission-checks");
    let Ok(entries) = fs::read_dir(sysfs.join("class/i2c-dev")) else { return options; };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_unstable_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let Some(number) = name.to_str().and_then(|name| name.strip_prefix("i2c-")) else { continue; };
        if !number.bytes().all(|byte| byte.is_ascii_digit()) || number.parse::<u8>().is_err() { continue; }
        let Ok(device) = fs::canonicalize(entry.path().join("device")) else { continue; };
        if device.ancestors().any(|parent| {
            fs::canonicalize(parent.join("driver")).is_ok_and(|driver| {
                matches!(driver.file_name().and_then(OsStr::to_str), Some("geni_i2c" | "i2c-qcom-cci"))
            })
        }) {
            options.push_str(" --ignore-bus ");
            options.push_str(number);
        }
    }
    options
}

fn write_atomic(destination: &Path, content: &[u8]) -> io::Result<()> {
    // Both products are written inside existing private runtime directories.
    let parent = destination.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut name = CString::new(parent.join(".uke-ddc.XXXXXX").as_os_str().as_bytes())?.into_bytes_with_nul();
    let fd = unsafe { libc::mkostemp(name.as_mut_ptr().cast(), libc::O_CLOEXEC) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    let mut file = unsafe { File::from_raw_fd(fd) };
    name.pop();
    let temporary = PathBuf::from(OsString::from_vec(name));
    let result = file.write_all(content).and_then(|()| fs::rename(&temporary, destination));
    if result.is_err() { let _ = fs::remove_file(&temporary); }
    result
}

fn environment(output: &Path, inherited: &[u8]) -> io::Result<Vec<u8>> {
    let bytes = output.as_os_str().as_bytes();
    let value = bytes.iter().chain(b":").chain(inherited);
    let mut content = b"XDG_CONFIG_DIRS=\"".to_vec();
    for &byte in value {
        if matches!(byte, b'\n' | b'\r') { return Err(io::ErrorKind::InvalidInput.into()); }
        if matches!(byte, b'\\' | b'"') { content.push(b'\\'); }
        content.push(byte);
    }
    content.extend(b"\"\n");
    Ok(content)
}

fn configure(sysfs: &Path, runtime: &Path, config_home: &Path, config_dirs: &OsStr) -> io::Result<()> {
    let output = runtime.join(GENERATED);
    let environment_file = runtime.join(ENVIRONMENT);
    let inherited = config_dirs.as_bytes();
    let inherited = inherited.strip_prefix(output.as_os_str().as_bytes()).and_then(|rest| rest.strip_prefix(b":"))
        .unwrap_or(inherited);
    let administrator_config = inherited.split(|&byte| byte == b':').any(|directory| {
        let directory = Path::new(OsStr::from_bytes(directory));
        directory.is_absolute() && directory.join(CONFIG).is_file()
    });
    if config_home.join(CONFIG).is_file() || administrator_config {
        return match fs::remove_file(environment_file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
    }
    let environment = environment(&output, inherited)?;
    DirBuilder::new().recursive(true).mode(0o700).create(output.join("ddcutil"))?;
    let config = format!("[libddcutil]\noptions ={}\n", load_options(sysfs));
    write_atomic(&output.join(CONFIG), config.as_bytes())?;
    write_atomic(&environment_file, &environment)
}

fn run() -> io::Result<()> {
    let sysfs = std::env::args_os().nth(1).filter(|path| !path.is_empty()).map_or_else(|| PathBuf::from("/sys"), PathBuf::from);
    if !is_uke(&sysfs) { return Ok(()); }
    let get = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let runtime = get("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or(io::ErrorKind::NotFound)?;
    let config_home = get("XDG_CONFIG_HOME").map(PathBuf::from)
        .or_else(|| get("HOME").map(|home| PathBuf::from(home).join(".config"))).ok_or(io::ErrorKind::NotFound)?;
    let config_dirs = get("XDG_CONFIG_DIRS").unwrap_or_else(|| OsString::from("/etc/xdg"));
    configure(&sysfs, &runtime, &config_home, &config_dirs)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Cannot prepare Uke display DDC settings: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, MetadataExt};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let template = std::env::temp_dir().join("uke-ddc-test.XXXXXX");
            let mut name = CString::new(template.as_os_str().as_bytes()).unwrap().into_bytes_with_nul();
            assert!(!unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) }.is_null());
            name.pop();
            Self(PathBuf::from(OsString::from_vec(name)))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn fixture_bus(sys: &Path, bus: &str, driver: &str) {
        let load = sys.join("drivers").join(driver);
        fs::create_dir_all(&load).unwrap();
        let bridge = sys.join("devices").join(bus);
        let device = bridge.join("adapter");
        fs::create_dir_all(&device).unwrap();
        symlink(load, bridge.join("driver")).unwrap();
        let entry = sys.join("class/i2c-dev").join(format!("i2c-{bus}"));
        fs::create_dir_all(&entry).unwrap();
        symlink(device, entry.join("device")).unwrap();
    }

    #[test]
    fn excludes_internal_geni_and_camera_cci_buses_but_keeps_display_aux() {
        let fixture = Fixture::new();
        let sys = fixture.0.join("sys");
        let board = sys.join("firmware/devicetree/base");
        fs::create_dir_all(&board).unwrap();
        assert!(!is_uke(&sys));
        fs::write(board.join("compatible"), b"xiaomi,ukex\0qcom,sm7675\0").unwrap();
        assert!(!is_uke(&sys));
        fs::write(board.join("compatible"), b"xiaomi,uke\0qcom,sm7675\0").unwrap();
        assert!(is_uke(&sys));
        for (bus, driver) in [("2", "geni_i2c"), ("19", "geni_i2c"), ("7", "i2c_external"),
            ("8", "i2c-qcom-cci"), ("9", "msm-dp-display"), ("256", "geni_i2c"),
            ("0bad", "geni_i2c"), ("255", "geni_i2c")] {
            fixture_bus(&sys, bus, driver);
        }
        assert_eq!(load_options(&sys), " --disable-early-permission-checks --ignore-bus 19 --ignore-bus 2 --ignore-bus 255 --ignore-bus 8");
    }

    #[test]
    fn keeps_explicit_configuration_precedence_and_private_output_files() {
        let fixture = Fixture::new();
        let sys = fixture.0.join("sys");
        let runtime = fixture.0.join("run space");
        let home = fixture.0.join("home");
        let administrator = fixture.0.join("admin");
        let generated = runtime.join(GENERATED);
        let env = runtime.join(ENVIRONMENT);
        fs::create_dir_all(home.join("ddcutil")).unwrap();
        fs::create_dir_all(administrator.join("ddcutil")).unwrap();
        let mut inherited = generated.clone().into_os_string();
        inherited.push(":relative:");
        inherited.push(administrator.as_os_str());
        configure(&sys, &runtime, &home, &inherited).unwrap();
        let generated_config = generated.join(CONFIG);
        assert_eq!(fs::read(&generated_config).unwrap(), b"[libddcutil]\noptions = --disable-early-permission-checks\n");
        assert_eq!(fs::metadata(&generated_config).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&env).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read(&env).unwrap(), environment(&generated, inherited.as_bytes().splitn(2, |&byte| byte == b':').nth(1).unwrap()).unwrap());
        fs::write(administrator.join(CONFIG), b"admin setting\n").unwrap();
        configure(&sys, &runtime, &home, &inherited).unwrap();
        assert!(!env.exists());
        assert_eq!(fs::read(administrator.join(CONFIG)).unwrap(), b"admin setting\n");
        fs::remove_file(administrator.join(CONFIG)).unwrap();
        fs::write(home.join(CONFIG), b"user setting\n").unwrap();
        configure(&sys, &runtime, &home, &inherited).unwrap();
        assert!(!env.exists());
        assert_eq!(fs::read(home.join(CONFIG)).unwrap(), b"user setting\n");
    }

    #[test]
    fn preserves_environment_file_escaping_and_rejects_newline_injection() {
        assert_eq!(environment(Path::new("/a/\"x\\y"), b"/etc/xdg").unwrap(),
                   b"XDG_CONFIG_DIRS=\"/a/\\\"x\\\\y:/etc/xdg\"\n");
        assert!(environment(Path::new("/a"), b"/etc/xdg\nOther=true").is_err());
    }
}
