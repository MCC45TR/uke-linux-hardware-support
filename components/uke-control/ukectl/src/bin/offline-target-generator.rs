// SPDX-License-Identifier: MIT

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::ExitCode;
use ukectl::offline_boot::{self, Mode};

const TARGET: &std::ffi::CStr = c"/usr/lib/systemd/system/uke-offline-charge.target";
const LINK: &std::ffi::CStr = c"default.target";
const HANDOFF: &[u8] = b"format=2\nmode=charger\n";
const PAYLOADS: &[(&str, bool)] = &[
    ("usr/libexec/uke-offline-charge", true),
    ("usr/lib/systemd/system/uke-offline-charge.target", false),
    ("usr/lib/systemd/system/uke-offline-charge.service", false),
    ("usr/lib/systemd/system-generators/uke-offline-target-generator", true),
];

fn trusted_payloads(root: &Path, owner: u32) -> bool {
    PAYLOADS.iter().all(|(path, executable)| {
        fs::symlink_metadata(root.join(path)).is_ok_and(|stat| {
            stat.is_file() && stat.uid() == owner && stat.mode() & 0o022 == 0
                && (!*executable || stat.mode() & 0o111 != 0)
        })
    })
}

fn trusted_handoff(root: &Path, owner: u32) -> bool {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(root.join("run/uke-offline-charge"));
    let Ok(file) = file else { return false };
    let regular = file.metadata().is_ok_and(|stat| {
        stat.is_file() && stat.uid() == owner && stat.mode() & 0o077 == 0 && stat.len() == HANDOFF.len() as u64
    });
    let mut bytes = Vec::with_capacity(HANDOFF.len() + 1);
    regular && file.take((HANDOFF.len() + 1) as u64).read_to_end(&mut bytes).is_ok() && bytes == HANDOFF
}

fn generate_target(root: &Path, early: &Path, owner: u32) -> Result<bool, &'static str> {
    if offline_boot::mode(root)? != Mode::Charger || !trusted_payloads(root, owner) || !trusted_handoff(root, owner) {
        return Ok(false);
    }
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(early).map_err(|_| "charger_generator_directory_unavailable")?;
    if !directory.metadata().is_ok_and(|stat| stat.is_dir() && stat.uid() == owner && stat.mode() & 0o022 == 0) {
        return Err("charger_generator_directory_untrusted");
    }
    let fd = directory.as_raw_fd();
    // The directory handle keeps all accesses pinned to the verified directory.
    if unsafe { libc::symlinkat(TARGET.as_ptr(), fd, LINK.as_ptr()) } == 0 {
        return Ok(true);
    }
    if io::Error::last_os_error().raw_os_error() == Some(libc::EEXIST) {
        let mut stat = MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstatat(fd, LINK.as_ptr(), stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } == 0 {
            // fstatat initialized the record on success.
            let stat = unsafe { stat.assume_init() };
            if stat.st_uid == owner && stat.st_mode & libc::S_IFMT == libc::S_IFLNK {
                let mut contents = [0u8; 256];
                let length = unsafe { libc::readlinkat(fd, LINK.as_ptr(), contents.as_mut_ptr().cast(), contents.len()) };
                if length == TARGET.to_bytes().len() as isize && &contents[..length as usize] == TARGET.to_bytes() {
                    return Ok(true);
                }
            }
        }
    }
    Err("charger_default_target_collision")
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let [_, _, early, _] = args.as_slice() else { return ExitCode::from(2) };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(69);
    }
    if unsafe { libc::access(c"/etc/initrd-release".as_ptr(), libc::F_OK) } == 0 {
        return ExitCode::SUCCESS;
    }
    match generate_target(Path::new("/"), Path::new(early), 0) {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Uke charger target was not generated: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::PathBuf;

    struct Fixture {
        root: PathBuf,
        early: PathBuf,
        owner: u32,
    }

    impl Fixture {
        fn new() -> Self {
            let mut name = std::env::temp_dir().join("uke-offline-target-XXXXXX")
                .into_os_string().as_bytes().to_vec();
            name.push(0);
            // mkdtemp creates a private directory and terminates the supplied path.
            let path = unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) };
            assert!(!path.is_null());
            let root = PathBuf::from(OsStr::from_bytes(unsafe { CStr::from_ptr(path) }.to_bytes()));
            let early = root.join("run/systemd/generator.early");
            fs::create_dir_all(&early).unwrap();
            let fixture = Self { root, early, owner: unsafe { libc::geteuid() } };
            fixture.write("sys/firmware/devicetree/base/compatible", b"xiaomi,uke\0qcom,sm7675\0", 0o644);
            fixture.write("proc/cmdline", b"androidboot.mode=charger\n", 0o644);
            fixture.write("run/uke-offline-charge", HANDOFF, 0o600);
            for (path, executable) in PAYLOADS {
                fixture.write(path, b"private fixture; never executed\n", if *executable { 0o755 } else { 0o644 });
            }
            let normal = fixture.root.join("etc/systemd/system/default.target");
            fs::create_dir_all(normal.parent().unwrap()).unwrap();
            symlink("/usr/lib/systemd/system/graphical.target", normal).unwrap();
            fixture
        }

        fn write(&self, path: &str, data: &[u8], mode: u32) {
            let path = self.root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, data).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }

        fn generate(&self) -> Result<bool, &'static str> {
            let result = generate_target(&self.root, &self.early, self.owner);
            assert_eq!(fs::read_link(self.root.join("etc/systemd/system/default.target")).unwrap(),
                       Path::new("/usr/lib/systemd/system/graphical.target"));
            result
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn accepts_trusted_charger_boot_and_repeated_generation() {
        let fixture = Fixture::new();
        assert_eq!(fixture.generate(), Ok(true));
        assert_eq!(fixture.generate(), Ok(true));
        assert_eq!(fs::read_link(fixture.early.join("default.target")).unwrap(),
                   Path::new(OsStr::from_bytes(TARGET.to_bytes())));

        let fixture = Fixture::new();
        fixture.write("proc/cmdline", b"-- androidboot.mode=normal\n", 0o644);
        fixture.write("proc/bootconfig", b"androidboot.mode = \"charger\"\n", 0o644);
        assert_eq!(fixture.generate(), Ok(true));
    }

    #[test]
    fn refuses_inconsistent_mode_untrusted_payload_and_handoff() {
        for (path, data, mode) in [
            ("proc/cmdline", b"root=PARTLABEL=userdata\n".as_slice(), 0o644),
            ("proc/bootconfig", b"androidboot.mode=normal\n", 0o644),
            ("sys/firmware/devicetree/base/compatible", b"xiaomi,uke\0other-soc", 0o644),
            ("run/uke-offline-charge", HANDOFF, 0o640),
            ("run/uke-offline-charge", b"format=2\nmode=normal\n", 0o600),
            ("usr/libexec/uke-offline-charge", b"fixture", 0o775),
            ("usr/lib/systemd/system-generators/uke-offline-target-generator", b"fixture", 0o644),
        ] {
            let fixture = Fixture::new();
            fixture.write(path, data, mode);
            assert_eq!(fixture.generate(), Ok(false), "{path}");
            assert!(fs::symlink_metadata(fixture.early.join("default.target")).is_err());
        }
        let fixture = Fixture::new();
        let handoff = fixture.root.join("run/uke-offline-charge");
        fs::remove_file(&handoff).unwrap();
        symlink("/dev/null", &handoff).unwrap();
        assert_eq!(fixture.generate(), Ok(false));
    }

    #[test]
    fn preserves_foreign_links_and_refuses_untrusted_output_directory() {
        let fixture = Fixture::new();
        let link = fixture.early.join("default.target");
        symlink("/usr/lib/systemd/system/graphical.target", &link).unwrap();
        assert_eq!(fixture.generate(), Err("charger_default_target_collision"));
        assert_eq!(fs::read_link(link).unwrap(), Path::new("/usr/lib/systemd/system/graphical.target"));
        fs::set_permissions(&fixture.early, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(fixture.generate(), Err("charger_generator_directory_untrusted"));
    }
}
