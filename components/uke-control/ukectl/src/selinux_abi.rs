// SPDX-License-Identifier: GPL-2.0-or-later
// Transaction-only SELinux ABI compatibility against the original Fedora store.

mod compose;

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::os::fd::FromRawFd;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROFILES: [&str; 3] = ["targeted", "minimum", "mls"];
const MODULE: &str = "uke_kernel_compat";

fn require(condition: bool, reason: &'static str) -> io::Result<()> {
    condition.then_some(()).ok_or_else(|| io::Error::other(reason))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Capture,
    Stage,
    Finish,
    Clean,
}

#[derive(Debug)]
struct Options {
    root: PathBuf,
    profile: Option<&'static str>,
    phase: Phase,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Options, u8> {
    let mut root = PathBuf::from("/");
    let mut profile = None;
    while let Some(option) = args.next() {
        let phase = match option.to_str() {
            Some("--root") => {
                root = PathBuf::from(args.next().ok_or(1u8)?);
                continue;
            }
            Some("--profile") => {
                let value = args.next().ok_or(1u8)?;
                profile = Some(PROFILES.into_iter().find(|&candidate| value == candidate).ok_or(1u8)?);
                continue;
            }
            Some("capture") => Phase::Capture,
            Some("stage") => Phase::Stage,
            Some("finish") => Phase::Finish,
            Some("clean") => Phase::Clean,
            _ => return Err(2),
        };
        return if args.next().is_none() { Ok(Options { root, profile, phase }) } else { Err(1) };
    }
    Err(1)
}

fn status(command: &mut Command, reason: &str) -> io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other(reason.to_owned()))
    }
}

fn output(command: &mut Command, reason: &'static str) -> io::Result<Output> {
    let result = command.output()?;
    require(result.status.success(), reason)?;
    Ok(result)
}

fn tool(name: &str) -> Command {
    let mut child = Command::new(name);
    child.env("LC_ALL", "C");
    child
}

fn present(path: &Path) -> io::Result<Option<Metadata>> {
    match path.symlink_metadata() {
        Ok(metadata) => {
            require(!metadata.is_symlink(), "symbolic link refused in SELinux policy store")?;
            Ok(Some(metadata))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn open_regular(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    require(file.metadata()?.is_file(), "expected a regular SELinux policy file")?;
    Ok(file)
}

fn new_output(path: &Path) -> io::Result<File> {
    OpenOptions::new().write(true).create(true).truncate(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
}

fn create_directory(path: &Path, mode: u32) -> io::Result<Metadata> {
    if let Some(metadata) = present(path)? {
        require(metadata.is_dir(), "expected a SELinux state directory")?;
        return Ok(metadata);
    }
    match DirBuilder::new().mode(mode).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    present(path)?.filter(|metadata| metadata.is_dir()).ok_or_else(|| io::Error::other("expected a SELinux state directory"))
}

struct Temporary {
    path: PathBuf,
    directory: bool,
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if self.directory {
            let _ = fs::remove_dir_all(&self.path);
        } else {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Temporary {
    fn work(parent: &Path) -> io::Result<Self> {
        let mut bytes = parent.join("uke-selinux-work.XXXXXXXX").into_os_string().into_vec();
        bytes.push(0);
        if unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        bytes.pop();
        Ok(Self { path: PathBuf::from(OsString::from_vec(bytes)), directory: true })
    }

    fn capture(parent: &Path, profile: &str) -> io::Result<(Self, File)> {
        let mut bytes = parent.join(format!("{profile}.capture.XXXXXXXX")).into_os_string().into_vec();
        bytes.push(0);
        let raw = unsafe { libc::mkostemp(bytes.as_mut_ptr().cast(), libc::O_CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        bytes.pop();
        Ok((Self { path: PathBuf::from(OsString::from_vec(bytes)), directory: false }, unsafe { File::from_raw_fd(raw) }))
    }
}

fn unpack_cil(source: File, target: &Path) -> io::Result<()> {
    let mut source = BufReader::new(source);
    let mut destination = new_output(target)?;
    if source.fill_buf()?.starts_with(b"BZh") {
        let mut source = source.into_inner();
        source.rewind()?;
        status(tool("bzip2").arg("-dc").stdin(source).stdout(destination), "cannot unpack SELinux CIL")?;
    } else {
        io::copy(&mut source, &mut destination)?;
    }
    Ok(())
}

fn profile_from_config(config: &str) -> Option<&'static str> {
    let mut profiles = config.lines().filter_map(|line| {
        let mut parts = line.split('=');
        if parts.next()?.trim() != "SELINUXTYPE" { return None; }
        let value = parts.next()?.split('#').next()?;
        Some(value.chars().filter(|character| !character.is_ascii_whitespace() && !matches!(character, '\'' | '"')).collect::<String>())
    });
    let profile = profiles.next()?;
    if profiles.next().is_some() {
        return None;
    }
    PROFILES.into_iter().find(|&candidate| profile == candidate)
}

struct Store {
    root: PathBuf,
    run: PathBuf,
    state: PathBuf,
    uid: libc::uid_t,
    offline: bool,
}

impl Store {
    fn open(root: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        let offline = root != Path::new("/");
        let uid = unsafe { libc::geteuid() };
        let metadata = root.metadata()?;
        require(if offline { metadata.is_dir() && metadata.uid() == uid } else { uid == 0 }, "unowned SELinux policy root")?;
        let run = root.join("run");
        let state = run.join("uke-selinux-migration");
        Ok(Self { root, run, state, uid, offline })
    }

    fn state(&self, create: bool) -> io::Result<bool> {
        if create {
            create_directory(&self.run, 0o755)?;
            create_directory(&self.state, 0o700)?;
        } else {
            present(&self.run)?;
        }
        if let Some(metadata) = present(&self.state)? {
            require(metadata.is_dir() && metadata.uid() == self.uid && metadata.mode() & 0o7777 == 0o700,
                "SELinux state directory must be owner-only")?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn checkpoint(&self, profile: &str) -> PathBuf {
        self.state.join(format!("{profile}.before.35"))
    }

    fn profile(&self, profile: &str) -> PathBuf {
        self.root.join("var/lib/selinux").join(profile)
    }

    fn active(&self) -> io::Result<Option<&'static str>> {
        if self.offline || !tool("selinuxenabled").status().is_ok_and(|exit| exit.success()) {
            return Ok(None);
        }
        let config = fs::read_to_string("/etc/selinux/config")?;
        profile_from_config(&config).map(Some).ok_or_else(|| io::Error::other("unrecognized SELinux profile"))
    }

    fn capture(&self, profile: &str) -> io::Result<()> {
        let path = self.profile(profile).join("active/policy.kern");
        if !path.symlink_metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Ok(());
        }
        let mut source = open_regular(&path)?;
        self.state(true)?;
        let target = self.checkpoint(profile);
        if let Some(existing) = present(&target)? {
            require(existing.uid() == self.uid && existing.is_file(), "unowned SELinux policy checkpoint")?;
        }
        let (temporary, mut file) = Temporary::capture(&self.state, profile)?;
        io::copy(&mut source, &mut file)?;
        file.sync_all()?;
        fs::rename(&temporary.path, target)
    }

    fn clean(&self) -> io::Result<()> {
        if !self.state(false)? {
            return Ok(());
        }
        for profile in PROFILES {
            let path = self.checkpoint(profile);
            if let Some(file) = present(&path)? {
                require(file.is_file() && file.uid() == self.uid, "unowned SELinux policy checkpoint")?;
                fs::remove_file(path)?;
            }
        }
        let _ = fs::remove_dir(&self.state);
        Ok(())
    }

    fn semodule(&self, profile: &str) -> Command {
        let mut command = tool("semodule");
        command.arg("-n").arg("-p").arg(&self.root).args(["-s", profile]);
        command
    }

    fn guard_module(&self, profile: &str, installed: &Path, work: &Path) -> io::Result<bool> {
        let modules = output(self.semodule(profile).arg("--list-modules=full"), "cannot list SELinux policy modules")?;
        let listing = String::from_utf8_lossy(&modules.stdout);
        for line in listing.lines() {
            let mut fields = line.split_ascii_whitespace();
            let priority = fields.next();
            if fields.next() == Some(MODULE) {
                require(priority == Some("400"), "conflicting SELinux ABI module priority")?;
            }
        }
        let Some(directory) = present(installed)? else { return Ok(false) };
        require(directory.is_dir() && directory.uid() == self.uid, "existing SELinux ABI module is not Control-managed")?;
        let mut language = String::new();
        open_regular(&installed.join("lang_ext"))?.read_to_string(&mut language)?;
        require(language.trim_end_matches('\n') == "cil", "invalid SELinux ABI module format")?;
        let decoded = work.join("installed.cil");
        unpack_cil(open_regular(&installed.join("cil"))?, &decoded)?;
        let mut first = String::new();
        BufReader::new(open_regular(&decoded)?).read_line(&mut first)?;
        require(first.trim_end_matches('\n') == compose::MARKER, "existing SELinux ABI module is not Control-managed")?;
        Ok(true)
    }

    fn link(&self, phase: Phase, profile: &str, active: Option<&str>, work: &Path) -> io::Result<bool> {
        let store = self.profile(profile);
        let base = store.join("active/modules/100/base/cil");
        if !base.symlink_metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Ok(false);
        }
        for directory in [&store, &store.join("active"), &store.join("active/modules")] {
            present(directory)?;
        }
        let installed = store.join("active/modules/400").join(MODULE);
        let mut has_module = self.guard_module(profile, &installed, work)?;
        let base_cil = work.join("base.cil");
        unpack_cil(open_regular(&base)?, &base_cil)?;
        let current = store.join("active/policy.kern");
        let capture = self.checkpoint(profile);
        let mut body = current.clone();
        if phase == Phase::Stage {
            if self.state(false)? && present(&capture)?.is_some_and(|metadata| metadata.is_file() && metadata.uid() == self.uid) {
                body = capture;
            } else if !self.offline && active == Some(profile) && tool("selinuxenabled").status().is_ok_and(|exit| exit.success()) {
                body = PathBuf::from("/sys/fs/selinux/policy");
            }
        }
        for _ in 0..2 {
            open_regular(&body)?;
            let linked = work.join("body.cil");
            let log = new_output(&work.join("decompile.log"))?;
            let diagnostics = log.try_clone()?;
            status(tool("checkpolicy").args(["-b", "-M", "-C", "-o"]).arg(&linked).arg(&body)
                .stdout(log).stderr(diagnostics), &format!("cannot inspect linked SELinux policy for {profile}"))?;
            let candidate = work.join(format!("{MODULE}.cil"));
            let mut writer = BufWriter::new(new_output(&candidate)?);
            compose::compose(BufReader::new(open_regular(&base_cil)?), BufReader::new(open_regular(&linked)?), &mut writer)?;
            writer.flush()?;
            let mut rules = BufReader::new(open_regular(&candidate)?).lines();
            let mut has_rules = false;
            for line in &mut rules {
                if line?.trim_start().starts_with('(') {
                    has_rules = true;
                    break;
                }
            }
            if has_rules {
                status(self.semodule(profile).args(["-X", "400", "-i"]).arg(&candidate), "cannot install SELinux ABI compatibility")?;
                has_module = true;
            } else if has_module {
                status(self.semodule(profile).args(["-X", "400", "-r", MODULE]), "cannot remove empty SELinux ABI compatibility")?;
                has_module = false;
            }
            body = current.clone();
        }
        if phase == Phase::Finish {
            status(self.semodule(profile).arg("-B"), "cannot finish the SELinux store rebuild")?;
        }
        Ok(true)
    }
}

fn execute(options: Options) -> io::Result<()> {
    let store = Store::open(&options.root)?;
    let profiles = || PROFILES.into_iter().filter(|&profile| options.profile.is_none_or(|selected| selected == profile));
    match options.phase {
        Phase::Clean => store.clean(),
        Phase::Capture => {
            for profile in profiles() {
                store.capture(profile)?;
            }
            Ok(())
        }
        Phase::Stage | Phase::Finish => {
            create_directory(&store.run, 0o755)?;
            let work = Temporary::work(&store.run)?;
            let active = store.active()?;
            let mut handled = false;
            for profile in profiles() {
                handled |= store.link(options.phase, profile, active, &work.path)? && active == Some(profile);
            }
            if options.phase == Phase::Finish {
                if !store.offline && tool("selinuxenabled").status().is_ok_and(|exit| exit.success()) {
                    require(handled, "active SELinux policy store is unavailable")?;
                    let before = output(&mut tool("getenforce"), "cannot read SELinux enforcement")?;
                    status(&mut tool("load_policy"), "cannot reload the active SELinux policy")?;
                    let after = output(&mut tool("getenforce"), "cannot read SELinux enforcement")?;
                    require(before.stdout == after.stdout, "SELinux enforcement changed")?;
                }
                store.clean()?;
            }
            Ok(())
        }
    }
}

pub fn run(args: impl Iterator<Item = OsString>) -> u8 {
    match parse(args) {
        Ok(options) => {
            let phase = options.phase;
            match execute(options) {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("SELinux integration failed in phase {phase:?}: {error}");
                    1
                }
            }
        }
        Err(code) => {
            if code == 2 {
                eprintln!("Invalid SELinux integration argument");
            }
            code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_original_transaction_routes_and_profile_set() {
        let args = ["--root", "/fixture", "--profile", "minimum", "stage"];
        let parsed = parse(args.into_iter().map(OsString::from)).unwrap();
        assert_eq!(parsed.phase, Phase::Stage);
        assert_eq!(parsed.root, Path::new("/fixture"));
        assert_eq!(parsed.profile, Some("minimum"));
        assert!(parse(["stage", "capture"].into_iter().map(OsString::from)).is_err());
        assert_eq!(profile_from_config(" SELINUXTYPE = 'targeted' # known\n"), Some("targeted"));
        assert_eq!(profile_from_config("SELINUXTYPE=mls\nSELINUXTYPE=targeted\n"), None);
    }

    #[test]
    fn checkpoint_replace_and_cleanup_preserve_foreign_files() {
        let fixture = Temporary::work(&std::env::temp_dir()).unwrap();
        let store = Store::open(&fixture.path).unwrap();
        let binary = store.profile("targeted").join("active/policy.kern");
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(&binary, b"old").unwrap();
        store.capture("targeted").unwrap();
        let saved = store.checkpoint("targeted");
        assert_eq!(fs::read(&saved).unwrap(), b"old");
        assert_eq!(saved.metadata().unwrap().mode() & 0o777, 0o600);
        fs::write(&binary, b"new").unwrap();
        store.capture("targeted").unwrap();
        assert_eq!(fs::read(&saved).unwrap(), b"new");
        let unrelated = store.state.join("unrelated");
        fs::write(&unrelated, b"keep").unwrap();
        store.clean().unwrap();
        assert!(!saved.exists());
        assert_eq!(fs::read(unrelated).unwrap(), b"keep");
    }
}
