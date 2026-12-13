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
const INITRD_TARGET: &std::ffi::CStr = c"/usr/lib/systemd/system/uke-early-charge.target";
const LINK: &std::ffi::CStr = c"default.target";
const INITRD_LINK: &std::ffi::CStr = c"initrd.target";
const ROOT_MOUNT: &std::ffi::CStr = c"sysroot.mount";
const HANDOFF: &[u8] = b"format=2\nmode=charger\n";
const PAYLOADS: &[(&str, bool)] = &[
    ("usr/libexec/uke-offline-charge", true),
    ("usr/lib/systemd/system/uke-offline-charge.target", false),
    ("usr/lib/systemd/system/uke-offline-charge.service", false),
    ("usr/lib/systemd/system-generators/uke-offline-target-generator", true),
];
const INITRD_PAYLOADS: &[(&str, bool)] = &[
    ("usr/libexec/uke-offline-charge", true),
    ("usr/libexec/uke-early-charge-switch-root", true),
    ("usr/lib/systemd/system/uke-early-charge.target", false),
    ("usr/lib/systemd/system/uke-early-charge.service", false),
    ("usr/lib/systemd/system-generators/uke-offline-target-generator", true),
];

fn trusted_payloads(root: &Path, owner: u32, paths: &[(&str, bool)]) -> bool {
    paths.iter().all(|(path, executable)| {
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

fn install_link(
    fd: std::os::fd::RawFd,
    name: &std::ffi::CStr,
    target: &std::ffi::CStr,
    owner: u32,
) -> Result<bool, &'static str> {
    if unsafe { libc::symlinkat(target.as_ptr(), fd, name.as_ptr()) } == 0 {
        return Ok(true);
    }
    if io::Error::last_os_error().raw_os_error() == Some(libc::EEXIST) {
        let mut stat = MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstatat(fd, name.as_ptr(), stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } == 0 {
            let stat = unsafe { stat.assume_init() };
            if stat.st_uid == owner && stat.st_mode & libc::S_IFMT == libc::S_IFLNK {
                let mut contents = [0u8; 256];
                let length = unsafe { libc::readlinkat(fd, name.as_ptr(), contents.as_mut_ptr().cast(), contents.len()) };
                if length == target.to_bytes().len() as isize && &contents[..length as usize] == target.to_bytes() {
                    return Ok(false);
                }
            }
        }
    }
    Err("charger_default_target_collision")
}

fn generate_target(root: &Path, early: &Path, owner: u32) -> Result<bool, &'static str> {
    let initrd = root.join("etc/initrd-release").is_file();
    let (link, target) = if initrd {
        if !offline_boot::admit_initrd_charger(root, owner)? || !trusted_payloads(root, owner, INITRD_PAYLOADS) {
            return Ok(false);
        }
        (INITRD_LINK, INITRD_TARGET)
    } else {
        if offline_boot::mode(root)? != Mode::Charger || offline_boot::trusted_continue(root, owner)
            || !trusted_payloads(root, owner, PAYLOADS) || !trusted_handoff(root, owner)
        {
            return Ok(false);
        }
        (LINK, TARGET)
    };
    let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(early).map_err(|_| "charger_generator_directory_unavailable")?;
    if !directory.metadata().is_ok_and(|stat| stat.is_dir() && stat.uid() == owner && stat.mode() & 0o022 == 0) {
        return Err("charger_generator_directory_untrusted");
    }
    let fd = directory.as_raw_fd();
    // The directory handle keeps all accesses pinned to the verified directory.
    let created_mask = initrd && install_link(fd, ROOT_MOUNT, c"/dev/null", owner)?;
    match install_link(fd, link, target, owner) {
        Ok(_) => Ok(true),
        Err(error) => {
            if created_mask {
                unsafe { libc::unlinkat(fd, ROOT_MOUNT.as_ptr(), 0); }
            }
            Err(error)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let [_, _, early, _] = args.as_slice() else { return ExitCode::from(2) };
    if unsafe { libc::geteuid() } != 0 {
        return ExitCode::from(69);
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

    #[test]
    fn chooses_the_initrd_target_before_root_and_preserves_explicit_recovery() {
        let fixture = Fixture::new();
        fixture.write("etc/initrd-release", b"ID=fedora\n", 0o644);
        fixture.write("proc/self/mountinfo", b"1 0 0:1 / / rw - rootfs rootfs rw\n", 0o644);
        for (path, executable) in INITRD_PAYLOADS {
            fixture.write(path, b"embedded test fixture\n", if *executable { 0o755 } else { 0o644 });
        }
        fixture.write("proc/cmdline", b"rdinit=/usr/lib/systemd/systemd androidboot.mode=charger\n", 0o644);
        fixture.write("proc/bootconfig", b"rdinit = \"/usr/lib/systemd/systemd\"\n", 0o644);
        fs::remove_file(fixture.root.join("run/uke-offline-charge")).unwrap();
        assert_eq!(fixture.generate(), Ok(true));
        assert_eq!(fixture.generate(), Ok(true));
        let link = fixture.early.join("initrd.target");
        assert_eq!(fs::read_link(&link).unwrap(), Path::new(OsStr::from_bytes(INITRD_TARGET.to_bytes())));
        assert_eq!(fs::read_link(fixture.early.join("sysroot.mount")).unwrap(), Path::new("/dev/null"));
        fs::remove_file(&link).unwrap();
        fs::remove_file(fixture.early.join("sysroot.mount")).unwrap();
        fixture.write("proc/cmdline", b"androidboot.mode=charger rd.break=pre-mount\n", 0o644);
        assert_eq!(fixture.generate(), Ok(false));
        fixture.write("proc/cmdline", b"androidboot.mode=charger rdinit=/init-recovery\n", 0o644);
        assert_eq!(fixture.generate(), Ok(false));
        fixture.write("proc/cmdline", b"androidboot.mode=charger\n", 0o644);
        fixture.write("proc/bootconfig", b"rd.systemd.unit = \"emergency.target\"\n", 0o644);
        assert_eq!(fixture.generate(), Ok(false));
        fixture.write("proc/bootconfig", b"", 0o644);
        fixture.write("proc/self/mountinfo", b"2 1 8:32 / /sysroot rw - ext4 /dev/root rw\n", 0o644);
        assert_eq!(fixture.generate(), Ok(false));
        fixture.write("proc/self/mountinfo", b"1 0 0:1 / / rw - rootfs rootfs rw\n", 0o644);
        symlink("/usr/lib/systemd/system/graphical.target", &link).unwrap();
        assert_eq!(fixture.generate(), Err("charger_default_target_collision"));
        assert!(!fixture.early.join("sysroot.mount").is_symlink());
        fs::remove_file(&link).unwrap();
        fixture.write(offline_boot::INITRD_CONTINUE, b"format=1\naction=normal-boot\n", 0o600);
        assert_eq!(fixture.generate(), Ok(false));
        fs::remove_file(fixture.root.join("etc/initrd-release")).unwrap();
        fixture.write("run/uke-offline-charge", HANDOFF, 0o600);
        assert_eq!(fixture.generate(), Ok(false));
    }

    #[test]
    fn cold_usb_is_initrd_only_and_never_reuses_an_older_trigger() {
        let fixture = Fixture::new();
        fixture.write("etc/initrd-release", b"ID=fedora\n", 0o644);
        fixture.write("proc/self/mountinfo", b"1 0 0:1 / / rw - rootfs rootfs rw\n", 0o644);
        for (path, executable) in INITRD_PAYLOADS {
            fixture.write(path, b"embedded fixture\n", if *executable { 0o755 } else { 0o644 });
        }
        fixture.write("proc/cmdline", b"rdinit=/usr/lib/systemd/systemd", 0o644);
        fixture.write("proc/bootconfig", b"androidboot.hardware = \"qcom\"\n", 0o644);
        let dt = "sys/firmware/devicetree/base";
        fixture.write(&format!("{dt}/chosen/bootargs"), b"bootconfig\0", 0o644);
        let log = format!("{dt}/soc/pmic-pon-log");
        fixture.write(&format!("{log}/compatible"), b"qcom,pmic-pon-log\0", 0o444);
        fixture.write(&format!("{log}/nvmem-names"), b"pon_log0\0pon_log1\0", 0o444);
        fixture.write(&format!("{log}/nvmem"), &[0,0,0,1, 0,0,0,2], 0o644);
        let mut banks = [[0u8; 192]; 2];
        let events = [
            [4,6,0,0x84], [4,7,0,4], [5,3,0,1], [5,5,0,2], [5,1,0x71,0xc2],
            [1,13,0,0], [1,5,0,2], [1,15,0,3], [1,8,0,0], [3,14,0,0],
        ];
        for (i, byte) in events.into_iter().flatten().enumerate() {
            banks[(100+i)/117][75+(100+i)%117] = byte;
        }
        banks[0][69..72].copy_from_slice(&[1,98,1]);
        let paths = ["sys/bus/nvmem/devices/spmi_sdam9", "sys/bus/nvmem/devices/spmi_sdam4"];
        for (i, path) in paths.iter().enumerate() {
            let node = format!("{dt}/soc/qcom,spmi@c42d000/qcom,pmk8550@0/sdam@7{}00", i+4);
            fixture.write(&format!("{node}/phandle"), &[0,0,0,i as u8+1], 0o444);
            fixture.write(&format!("{path}/nvmem"), &banks[i], 0o600);
            symlink(fixture.root.join(node), fixture.root.join(path).join("of_node")).unwrap();
        }
        let header = format!("{}/nvmem", paths[0]);
        let tail = format!("{}/nvmem", paths[1]);
        assert_eq!(offline_boot::mode(&fixture.root), Ok(Mode::Normal));
        for arg in ["androidboot.mode=normal", "androidboot.mode=recovery", "rd.break", "systemd.unit=rescue.target"] {
            fixture.write("proc/cmdline", arg.as_bytes(), 0o644);
            assert_eq!(fixture.generate(), Ok(false));
        }
        fixture.write("proc/cmdline", b"rdinit=/usr/lib/systemd/systemd", 0o644);
        assert_eq!(fixture.generate(), Ok(true));
        assert_eq!(fs::read_link(fixture.early.join("sysroot.mount")).unwrap(), Path::new("/dev/null"));
        assert_eq!(fs::read_link(fixture.early.join("initrd.target")).unwrap(), Path::new(OsStr::from_bytes(INITRD_TARGET.to_bytes())));
        let admitted = || offline_boot::admit_initrd_charger(&fixture.root, fixture.owner).unwrap();
        assert!(admitted());
        fixture.write("proc/bootconfig", b"androidboot.mode = \"normal\"\n", 0o644);
        assert!(!admitted());
        fixture.write("proc/bootconfig", b"androidboot.hardware = \"qcom\"\n", 0o644);
        fixture.write(&format!("{log}/nvmem"), &[0,0,0,2, 0,0,0,1], 0o644);
        assert!(!admitted());
        fixture.write(&format!("{log}/nvmem"), &[0,0,0,1, 0,0,0,2], 0o644);
        for (offset, byte) in [(77, 0x87), (92, 1), (95, 7)] {
            let mut other = banks[1];
            other[offset] = byte;
            fixture.write(&tail, &other, 0o600);
            assert!(!admitted());
        }
        fixture.write(&tail, &banks[1], 0o600);
        for cursor in [[1,102,1], [1,74,0], [1,192,1], [1,98,2], [0,98,1]] {
            let mut other = banks[0];
            other[69..72].copy_from_slice(&cursor);
            fixture.write(&header, &other, 0o600);
            assert!(!admitted());
        }
        fixture.write(&header, &banks[0], 0o600);
        fixture.write(offline_boot::INITRD_CONTINUE, b"format=1\naction=normal-boot\n", 0o600);
        assert!(!admitted());
        fs::remove_file(fixture.root.join(offline_boot::INITRD_CONTINUE)).unwrap();
        fs::remove_file(fixture.root.join("etc/initrd-release")).unwrap();
        assert_eq!(fixture.generate(), Ok(false));
    }
}
