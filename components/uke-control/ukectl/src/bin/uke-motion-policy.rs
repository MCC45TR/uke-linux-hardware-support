// SPDX-License-Identifier: MIT

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus, Output, Stdio};

#[path = "uke-motion-policy/erase.rs"]
mod erase;

const MODULE: &str = "uke_control_motion";
const MARKER: &[u8] = b"; uke-control managed Motion1 policy v1";
const PROFILES: [&str; 3] = ["targeted", "minimum", "mls"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Install,
    Remove,
}

#[derive(Debug)]
struct Options {
    root: PathBuf,
    profile: Option<&'static str>,
    action: Action,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ArgumentError {
    Invalid,
    Missing,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Options, ArgumentError> {
    let mut args = args.into_iter();
    let mut root = PathBuf::from("/");
    let mut profile = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--root") => root = args.next().ok_or(ArgumentError::Missing)?.into(),
            Some("--profile") => {
                let value = args.next().ok_or(ArgumentError::Missing)?;
                profile = PROFILES.into_iter().find(|&candidate| value == candidate);
                if profile.is_none() {
                    return Err(ArgumentError::Missing);
                }
            }
            Some("install" | "remove") => {
                if args.next().is_some() {
                    return Err(ArgumentError::Missing);
                }
                let action = if arg == "install" { Action::Install } else { Action::Remove };
                return Ok(Options { root, profile, action });
            }
            _ => return Err(ArgumentError::Invalid),
        }
    }
    Err(ArgumentError::Missing)
}

fn regular(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::Error::other(format!("Expected a regular policy file at {}", path.display())))
    }
}

fn directory(path: &Path) -> io::Result<Metadata> {
    let metadata = path.symlink_metadata()?;
    if metadata.is_dir() {
        Ok(metadata)
    } else {
        Err(io::Error::other(format!("Expected a policy directory at {}", path.display())))
    }
}

fn refuse_symlink(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Ok(metadata) if metadata.is_symlink() => {
            Err(io::Error::other(format!("Refusing a symbolic link at {}", path.display())))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn first_line(mut reader: impl BufRead) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader.read_until(b'\n', &mut line)?;
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    Ok(line)
}

#[derive(Debug)]
struct CommandFailure {
    program: OsString,
    status: ExitStatus,
}

impl fmt::Display for CommandFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} failed with {}", self.program.to_string_lossy(), self.status)
    }
}

impl std::error::Error for CommandFailure {}

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C");
    command
}

fn checked(command: &mut Command) -> io::Result<Output> {
    let output = command.output()?;
    io::stderr().lock().write_all(&output.stderr)?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(io::Error::other(CommandFailure {
            program: command.get_program().to_owned(),
            status: output.status,
        }))
    }
}

fn installed_marker(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = BufReader::new(regular(path)?);
    if file.fill_buf()?.starts_with(b"BZh") {
        use std::io::Seek;
        let mut file = file.into_inner();
        file.rewind()?;
        let output = checked(command("bzip2").arg("-dc").stdin(Stdio::from(file)))?;
        return first_line(output.stdout.as_slice());
    }
    first_line(file)
}

fn active_profile(contents: &str) -> Option<&'static str> {
    let mut matching = contents.lines().filter_map(|line| {
        let mut parts = line.split('=');
        if parts.next()?.trim() != "SELINUXTYPE" {
            return None;
        }
        let value = parts.next()?;
        let value = value.split_once('#').map_or(value, |(before, _)| before);
        Some(value.chars().filter(|character| {
            !character.is_ascii_whitespace() && !matches!(character, '"' | '\'')
        }).collect::<String>())
    });
    let value = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    PROFILES.into_iter().find(|&candidate| value == candidate)
}

fn module_state(listing: &[u8]) -> io::Result<bool> {
    let mut disabled = false;
    for line in listing.split(|&byte| byte == b'\n') {
        let mut columns = line.split(|byte| byte.is_ascii_whitespace()).filter(|part| !part.is_empty());
        let (priority, name) = (columns.next(), columns.next());
        if name != Some(MODULE.as_bytes()) {
            continue;
        }
        if priority != Some(b"400") {
            return Err(io::Error::other("Refusing a conflicting Motion policy priority"));
        }
        disabled |= columns.last() == Some(b"disabled");
    }
    Ok(disabled)
}

fn semodule(root: &Path, profile: &str, reload: bool) -> Command {
    let mut command = command("timeout");
    command.args(["-k", "15s", "300s", "semodule"]);
    if !reload {
        command.arg("-n");
    }
    command.arg("-p").arg(root).args(["-s", profile]);
    command
}

fn run(options: Options) -> io::Result<()> {
    let root = options.root.canonicalize()?;
    let offline = root != Path::new("/");
    let owner = unsafe { libc::geteuid() };
    if (offline && directory(&root)?.uid() != owner) || (!offline && owner != 0) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Unowned Motion policy root"));
    }

    let run = root.join("run");
    refuse_symlink(&run)?;
    if !run.is_dir() {
        DirBuilder::new().mode(0o755).create(&run)?;
    }
    let active = if !offline && command("selinuxenabled").status().is_ok_and(|status| status.success()) {
        let config = fs::read_to_string("/etc/selinux/config")?;
        Some(active_profile(&config).ok_or_else(|| io::Error::other("Unrecognized SELinux profile"))?)
    } else {
        None
    };

    let payload = root.join(format!("usr/share/selinux/packages/{MODULE}.cil"));
    if options.action == Action::Install {
        let file = regular(&payload)?;
        if file.metadata()?.uid() != owner || first_line(BufReader::new(file))? != MARKER {
            return Err(io::Error::other("Unowned Motion policy payload"));
        }
    }
    for profile in PROFILES.into_iter().filter(|&profile| options.profile.is_none_or(|selected| selected == profile)) {
        let store = root.join("var/lib/selinux").join(profile);
        let active_store = store.join("active");
        let modules = active_store.join("modules");
        if !modules.join("100/base/cil").is_file() {
            continue;
        }
        let priority = modules.join("400");
        for path in [&store, &active_store, &modules, &priority] {
            refuse_symlink(path)?;
        }
        let list = checked(semodule(&root, profile, false).arg("--list-modules=full"))?;
        let disabled = module_state(&list.stdout)?;
        let installed = priority.join(MODULE);
        refuse_symlink(&installed)?;
        let present = installed.exists();
        if present {
            if directory(&installed)?.uid() != owner {
                return Err(io::Error::other("Unowned installed Motion policy module"));
            }
            let mut language = Vec::new();
            regular(&installed.join("lang_ext"))?.read_to_end(&mut language)?;
            while language.last() == Some(&b'\n') {
                language.pop();
            }
            if language != b"cil" {
                return Err(io::Error::other("Unrecognized installed Motion policy module format"));
            }
            if installed_marker(&installed.join("cil"))? != MARKER {
                return Err(io::Error::other("Refusing a foreign Motion policy module"));
            }
        }
        let mut transaction = semodule(&root, profile, false);
        match options.action {
            Action::Install => {
                transaction.args(["-X", "400", "-i"]).arg(&payload);
                if present && disabled {
                    transaction.args(["-d", MODULE]);
                }
            }
            Action::Remove if present => {
                transaction.args(["-X", "400", "-r", MODULE]);
            }
            Action::Remove => continue,
        }
        io::stdout().lock().write_all(&checked(&mut transaction)?.stdout)?;
        if active == Some(profile) {
            let original = checked(&mut command("getenforce"))?.stdout;
            let result = checked(semodule(&root, profile, true).arg("-B"))?;
            io::stdout().lock().write_all(&result.stdout)?;
            if checked(&mut command("getenforce"))?.stdout != original {
                return Err(io::Error::other("SELinux enforcement changed during the reload"));
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [action] = args.as_slice() {
        if action == "--stage-rpm-erase" || action == "--finish-rpm-erase" {
            let result = if action == "--stage-rpm-erase" {
                erase::stage()
            } else {
                erase::finish(|| run(Options { root: PathBuf::from("/"), profile: None, action: Action::Remove }))
            };
            return match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("Motion policy erase: {error}");
                    ExitCode::FAILURE
                }
            };
        }
    }
    match parse(args) {
        Ok(options) => match run(options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                error.get_ref()
                    .and_then(|cause| cause.downcast_ref::<CommandFailure>())
                    .and_then(|failure| failure.status.code())
                    .and_then(|code| u8::try_from(code).ok())
                    .map_or(ExitCode::FAILURE, ExitCode::from)
            }
        },
        Err(ArgumentError::Invalid) => {
            eprintln!("Invalid Motion policy argument");
            ExitCode::from(2)
        }
        Err(ArgumentError::Missing) => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_existing_policy_routes_and_profile_set() {
        let args = ["--root", "/target", "--profile", "mls", "remove"];
        let parsed = parse(args.map(OsString::from)).unwrap();
        assert_eq!(parsed.root, Path::new("/target"));
        assert_eq!(parsed.profile, Some("mls"));
        assert_eq!(parsed.action, Action::Remove);
        assert_eq!(parse([OsString::from("changes")]).unwrap_err(), ArgumentError::Invalid);
        assert_eq!(parse(["--profile", "foreign", "install"].map(OsString::from)).unwrap_err(), ArgumentError::Missing);
        assert_eq!(parse(["install", "extra"].map(OsString::from)).unwrap_err(), ArgumentError::Missing);
    }

    #[test]
    fn preserves_user_disable_and_refuses_conflicting_priority_or_duplicate_profiles() {
        assert_eq!(active_profile("  SELINUXTYPE = 'targeted' # stock\n"), Some("targeted"));
        assert_eq!(active_profile("SELINUXTYPE=mls\nSELINUXTYPE=targeted\n"), None);
        assert!(module_state(b"400 uke_control_motion cil disabled\n100 different pp\n").unwrap());
        assert!(!module_state(b"400 uke_control_motion cil\n").unwrap());
        assert!(module_state(b"400 uke_control_motion cil\n500 uke_control_motion cil\n").is_err());
    }
}
