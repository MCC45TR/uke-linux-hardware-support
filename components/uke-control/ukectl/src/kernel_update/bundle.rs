// SPDX-License-Identifier: MIT
// Admit only installed, RPM-owned kernel bundle files with matching payloads.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CString, OsString};
use std::fs::{self, File};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::install_profile::{stored::Directory, Profile};
use crate::managed_firmware::unstable_release;
use crate::sha256::{sha256, Hash};

use super::boot_image::{inspect, BOOT_CAPACITY};
use super::package::{installed_files, normal_publication, Groups};
use super::policy_store::fields;
use super::record::digest;
use super::transaction::{release_token, require};

type Result<T> = std::result::Result<T, String>;
const INVENTORY_LIMIT: usize = 4 * 1024 * 1024;
const TOUCH_MODULE: &str = "kernel/drivers/media/spi/nt36532-uke/nt36532-uke-thp.ko.zst";

fn userdata_bundle_target(target: &[u8]) -> Result<&str> {
    let release = std::str::from_utf8(target).ok()
        .and_then(|target| target.strip_prefix("kernel-updates/")?.strip_suffix("/userdata.img"))
        .filter(|release| release_token(release));
    release.ok_or_else(|| "Exact userdata profile link required".into())
}

pub(super) fn selected_userdata_bundle(root: &Path) -> Result<PathBuf> {
    const TRUST: &str = "Trusted default profile link required";
    let dir = Directory::open(root, false).map_err(|error| error.to_string())?;
    let link = c"default-boot.img";
    let identity = || {
        let mut stat = MaybeUninit::<libc::stat>::uninit();
        require(unsafe { libc::fstatat(dir.raw_fd(), link.as_ptr(), stat.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } == 0, TRUST)?;
        let stat = unsafe { stat.assume_init() };
        require(stat.st_mode & libc::S_IFMT == libc::S_IFLNK && stat.st_uid == 0, TRUST)?;
        Ok::<_, &'static str>((stat.st_dev, stat.st_ino))
    };
    let before = identity()?;
    let mut target = [0u8; 256];
    let size = unsafe { libc::readlinkat(dir.raw_fd(), link.as_ptr(), target.as_mut_ptr().cast(), target.len()) };
    require(size > 0 && size < target.len() as isize && identity()? == before, TRUST)?;
    let release = userdata_bundle_target(&target[..size as usize])?;
    Ok(root.join("kernel-updates").join(release))
}

#[derive(Debug)]
pub(crate) struct Manifest<'a> {
    pub(crate) release: &'a str,
    pub(crate) root_selector: Option<&'a str>,
    pub(crate) private_color: bool,
    pub(crate) touch_client: Option<&'a str>,
    linux_image: &'a str,
    userdata_image: &'a str,
    linux_kernel: &'a str,
    userdata_kernel: &'a str,
    modules: &'a str,
}

impl<'a> Manifest<'a> {
    pub(crate) fn parse(input: &'a [u8]) -> Result<Self> {
        let values = fields(input, false).map_err(|error| error.to_string())?;
        let get = |key: &'static [u8]| -> Result<Option<&'a str>> {
            values.get(key).map(|bytes| std::str::from_utf8(bytes).map_err(|_| "Malformed update manifest".into())).transpose()
        };
        let needed = |key| get(key)?.ok_or_else(|| "Missing manifest field".to_owned());
        if values.keys().any(|&key| !matches!(key, b"format" | b"kernel_release" | b"linux_image_sha256"
            | b"userdata_image_sha256" | b"linux_kernel_sha256" | b"userdata_kernel_sha256" | b"modules_sha256"
            | b"root_selector_capability" | b"touch_client_sha256" | b"o82_private_color"))
        {
            return Err("Unexpected update manifest fields".into());
        }
        let root_selector = get(b"root_selector_capability")?;
        require(matches!(root_selector, None | Some("uke-elfnote-v1" | "uke-elfnote-v2")), "Unknown root selector capability")?;
        let release = needed(b"kernel_release")?;
        require(needed(b"format")? == "1" && release_token(release), "Unsupported bundle format")?;
        let private_color = match get(b"o82_private_color")? {
            None => false,
            Some("5") if unstable_release(release) || normal_publication(release) => true,
            Some("5") => return Err("Private-color preparation requires a canonical unstable kernel".into()),
            Some(_) => return Err("Unsupported private-color preparation marker".into()),
        };
        Ok(Self {
            release, root_selector, private_color,
            touch_client: get(b"touch_client_sha256")?,
            linux_image: needed(b"linux_image_sha256")?,
            userdata_image: needed(b"userdata_image_sha256")?,
            linux_kernel: needed(b"linux_kernel_sha256")?,
            userdata_kernel: needed(b"userdata_kernel_sha256")?,
            modules: needed(b"modules_sha256")?,
        })
    }
}

fn module_inventory(text: &[u8]) -> Result<BTreeMap<&str, &str>> {
    require(!text.is_empty() && text.len() < INVENTORY_LIMIT, "Missing or oversized module inventory")?;
    let text = std::str::from_utf8(text).map_err(|_| "Malformed module digest row")?;
    let mut result = BTreeMap::new();
    for row in text.split_terminator('\n') {
        let hash = row.get(..64).filter(|hash| digest(hash)).ok_or("Malformed module digest row")?;
        let path = row.get(64..).and_then(|tail| tail.strip_prefix("  ")).filter(|path| !path.is_empty())
            .ok_or("Malformed module digest row")?;
        require(path.starts_with("kernel/") && !path.contains("..")
            && path.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._+-/".contains(&byte))
            && path.len() > 7 && (path.ends_with(".ko.zst") || path.ends_with(".ko")), "Unsafe module path")?;
        require(result.insert(path, hash).is_none(), "Duplicate module entry")?;
    }
    require(!result.is_empty(), "Empty module set")?;
    Ok(result)
}

pub(super) fn trusted_file(path: &Path) -> io::Result<File> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    Directory::open(parent, false)?.file(&CString::new(name.as_encoded_bytes())?, libc::O_RDONLY)
}

pub(super) fn trusted_bytes(file: File, maximum: usize) -> Result<Vec<u8>> {
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    require(size > 0 && size <= maximum as u64, "File size outside boot-update bounds")?;
    let mut data = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut data).map_err(|_| "Incomplete file or block read")?;
    require(size == data.len() as u64, "Incomplete file or block read")?;
    Ok(data)
}

pub(super) fn installed_image(modules: &Path, release: &str) -> Result<Vec<u8>> {
    require(release_token(release), "Running kernel identity unavailable")?;
    let image = trusted_file(&modules.join(release).join("vmlinuz")).map_err(|error| error.to_string())?;
    trusted_bytes(image, BOOT_CAPACITY)
}

fn source_hash(path: &Path, equals: Option<&[u8]>) -> Result<String> {
    let mut file = trusted_file(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    require(size > 0 && size <= BOOT_CAPACITY as u64, "File size outside boot-update bounds")?;
    if let Some(bytes) = equals {
        require(bytes.len() as u64 == size, "A shared root-selecting Image is required")?;
    }
    let mut offset = 0;
    let mut hash = Hash::new()?;
    let mut buffer = [0u8; 65536];
    while offset < size as usize {
        let count = (size as usize - offset).min(buffer.len());
        let bytes = &mut buffer[..count];
        file.read_exact(bytes).map_err(|_| "Incomplete file or block read")?;
        if let Some(expected) = equals {
            require(expected[offset..offset + count] == *bytes, "A shared root-selecting Image is required")?;
        }
        hash.update(bytes)?;
        offset += count;
    }
    require(file.read(&mut buffer[..1]).map_err(|_| "Incomplete file or block read")? == 0,
        "File size outside boot-update bounds")?;
    hash.finish()
}

fn collect_modules(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut stack = vec![root.join("kernel")];
    let mut actual = BTreeSet::new();
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            require(!kind.is_symlink(), "Module symlink refused")?;
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                actual.insert(path.strip_prefix(root).expect("module walk remains under the selected release").to_owned());
            }
        }
    }
    Ok(actual)
}

fn native_elf(bytes: &[u8]) -> bool {
    bytes.len() >= 64 && bytes[..7] == [0x7f, b'E', b'L', b'F', 2, 1, 1]
        && matches!(bytes[16], 2 | 3) && bytes[17..20] == [0, 183, 0]
}

pub(super) struct Validated {
    pub(super) release: String,
    pub(super) image: Vec<u8>,
    pub(super) root_selector: Option<String>,
    pub(super) private_color: bool,
}

// The caller holds the shared slot lock and has verified the running
// image and approval. Check the installed default link and RPMs as well.
pub(crate) fn verify_active(release: &str) -> Result<()> {
    let root = Path::new("/usr/lib/senemos");
    let selected = selected_userdata_bundle(root)?;
    require(selected == root.join("kernel-updates").join(release), "Kernel receipt differs from the selected boot profile")?;
    let signed = validate(&selected, Path::new("/usr/lib/modules"), Profile::Userdata, release, false, super::package::rpm)?;
    require(signed.release == release, "Kernel receipt differs from the installed boot bundle")?;
    Ok(())
}

pub(super) fn validate(
    bundle: &Path,
    modules: &Path,
    profile: Profile,
    running: &str,
    development: bool,
    query: impl FnMut(&[OsString]) -> Result<Vec<u8>>,
) -> Result<Validated> {
    let read = |path: &Path, ceiling| trusted_bytes(trusted_file(path).map_err(|error| error.to_string())?, ceiling);
    let raw_manifest = read(&bundle.join("manifest"), 8191)?;
    let manifest = Manifest::parse(&raw_manifest)?;
    require(bundle.file_name().and_then(|path| path.to_str()) == Some(manifest.release),
        "Bundle manifest differs from the reviewed kernel release")?;
    require(development || modules.join(running).join("kernel").is_dir(), "Keep the running kernel modules installed for rollback")?;
    let inventory = read(&bundle.join("modules.sha256"), INVENTORY_LIMIT - 1)?;
    let inventory_hash = sha256(&inventory)?;
    require(inventory_hash == manifest.modules, "Module inventory digest mismatch")?;
    let expected = module_inventory(&inventory)?;
    let module_root = modules.join(manifest.release);
    let actual = collect_modules(&module_root)?;
    require(actual.len() == expected.len(), "Module set differs from build inventory")?;
    let mut module_files = BTreeMap::new();
    for (&file, &identity) in &expected {
        let path = module_root.join(file);
        if !actual.contains(Path::new(file)) || source_hash(&path, None)? != identity {
            return Err(format!("Module bytes differ: {file}"));
        }
        module_files.insert(path, identity.to_owned());
    }
    require(expected.contains_key(TOUCH_MODULE) == manifest.touch_client.is_some(),
        "Kernel THP transport and client inventory must be paired")?;
    if let Some(hash) = manifest.touch_client {
        let path = module_root.join("uke/uke-touch-capture");
        let file = trusted_file(&path).map_err(|error| error.to_string())?;
        require(file.metadata().is_ok_and(|meta| meta.mode() & 0o100 != 0), "Kernel THP client is not executable")?;
        let bytes = trusted_bytes(file, BOOT_CAPACITY)?;
        require(native_elf(&bytes), "Kernel THP client must be AArch64 ELF")?;
        require(digest(hash) && sha256(&bytes)? == hash, "Kernel THP client digest differs")?;
        module_files.insert(path, hash.to_owned());
    }

    let path = bundle.join(format!("{}.img", profile.name()));
    let bytes = read(&path, BOOT_CAPACITY)?;
    let (payload, wrapper) = inspect(&bytes)?;
    let (image_hash, kernel_hash, command) = match profile {
        Profile::Linux => (manifest.linux_image, manifest.linux_kernel, ""),
        Profile::Userdata => (manifest.userdata_image, manifest.userdata_kernel, "senemos.root=userdata"),
    };
    require(wrapper.format() == command, "Package wrapper does not match its root profile")?;
    let boot_hash = sha256(&bytes)?;
    require(digest(image_hash) && boot_hash == image_hash && sha256(payload)? == kernel_hash, "Boot or embedded Image digest mismatch")?;
    let banner = format!("Linux version {} ", manifest.release);
    require(payload.windows(banner.len()).any(|part| part == banner.as_bytes()), "Embedded Image release differs")?;
    let selector = b"root=PARTLABEL=linux ";
    require(payload.windows(selector.len()).any(|part| part == selector), "Embedded root selector differs")?;
    let core = module_root.join("vmlinuz");
    let core_hash = source_hash(&core, (profile == Profile::Userdata).then_some(payload))?;
    require(core_hash == manifest.linux_kernel, "Installed core Image does not match the boot/module bundle")?;
    require(profile != Profile::Userdata || manifest.linux_kernel == manifest.userdata_kernel, "A shared root-selecting Image is required")?;
    let dtb = module_root.join("dtb/qcom/sm7675-xiaomi-uke.dtb");
    let dtb_hash = source_hash(&dtb, None)?;
    let groups: Groups = [
        ("-boot".into(), [
            (bundle.join("manifest"), sha256(&raw_manifest)?),
            (bundle.join("modules.sha256"), inventory_hash),
            (path, boot_hash),
        ].into_iter().collect()),
        ("-core".into(), [(core, core_hash)].into_iter().collect()),
        ("-dtbs".into(), [(dtb, dtb_hash)].into_iter().collect()),
        ("-modules".into(), module_files),
    ].into_iter().collect();
    installed_files(&groups, manifest.release, query)?;
    Ok(Validated { release: manifest.release.into(), image: bytes,
        root_selector: manifest.root_selector.map(str::to_owned), private_color: manifest.private_color })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn manifest(release: &str) -> String {
        format!(
            "format=1\nkernel_release={release}\nlinux_image_sha256={HASH}\nuserdata_image_sha256={HASH}\n\
             linux_kernel_sha256={HASH}\nuserdata_kernel_sha256={HASH}\nmodules_sha256={HASH}\n"
        )
    }

    #[test]
    fn accepts_only_published_private_color_markers_and_root_selector_formats() {
        for release in ["7.3.6-48-unstable", "7.3.6-48", "7.4.11-senemos"] {
            let text = format!("{}o82_private_color=5\nroot_selector_capability=uke-elfnote-v2\n", manifest(release));
            let meta = Manifest::parse(text.as_bytes()).unwrap();
            assert_eq!(meta.release, release);
            assert!(meta.private_color);
            assert_eq!(meta.root_selector, Some("uke-elfnote-v2"));
        }
        let outside = format!("{}o82_private_color=5\n", manifest("7.3.6-01-unstable"));
        assert!(Manifest::parse(outside.as_bytes()).is_err());
        let duplicate = format!("{}format=1\n", manifest("7.3.6-48"));
        assert!(Manifest::parse(duplicate.as_bytes()).is_err());
        let invalid = format!("{}root_selector_capability=unreviewed\n", manifest("7.3.6-48"));
        assert!(Manifest::parse(invalid.as_bytes()).is_err());
    }

    #[test]
    fn accepts_only_exact_relative_userdata_bundle_targets() {
        assert_eq!(userdata_bundle_target(b"kernel-updates/7.3.6-48-unstable/userdata.img"), Ok("7.3.6-48-unstable"));
        for forged in [
            b"/kernel-updates/7.3.6-48-unstable/userdata.img".as_slice(),
            b"kernel-updates/../userdata.img", b"kernel-updates/7.3.6-48-unstable/linux.img",
            b"kernel-updates//7.3.6-48-unstable/userdata.img", b"kernel-updates/7.3.6-48-unstable/userdata.img\0",
        ] {
            assert!(userdata_bundle_target(forged).is_err());
        }
    }

    #[test]
    fn refuses_untrusted_module_paths_duplicate_rows_and_wrong_touch_client_elf() {
        let good = format!("{HASH}  kernel/test.ko.zst\n");
        assert_eq!(module_inventory(good.as_bytes()).unwrap()["kernel/test.ko.zst"], HASH);
        assert!(module_inventory(format!("{good}{good}").as_bytes()).is_err());
        assert!(module_inventory(format!("{HASH}  kernel/../escape.ko\n").as_bytes()).is_err());
        assert!(module_inventory(format!("{HASH}  kernel/helper\n").as_bytes()).is_err());
        let mut elf = [0u8; 64];
        elf[..7].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1, 1]);
        elf[16..20].copy_from_slice(&[3, 0, 183, 0]);
        assert!(native_elf(&elf));
        elf[18] = 62;
        assert!(!native_elf(&elf));
    }
}
