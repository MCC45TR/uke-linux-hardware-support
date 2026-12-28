// SPDX-License-Identifier: MIT
use adw::glib;
#[path = "../audio.rs"]
mod audio;
use audio::names;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::ExitCode,
};
const HEADER: &str = "# Uke Control audio priorities v1\n";
type Result<T> = io::Result<T>;
fn translated(english: &'static str, turkish: &'static str) -> &'static str {
    if glib::language_names()
        .first()
        .is_some_and(|s| s.as_str().starts_with("tr"))
    {
        turkish
    } else {
        english
    }
}
fn invalid() -> io::Error {
    io::Error::other(translated(
        "Check the selected values and permissions. Existing or modified files are preserved.",
        "Seçtiğiniz değerleri ve izinleri denetleyin. Var olan veya değiştirilmiş dosyalar korunur.",
    ))
}
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn check_revision(path: &Path, expected: &str) -> Result<EmptyLists> {
    let (before, style) = current(path)?;
    if before["audio_revision"] != expected {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(style)
}
fn audio_error(error: io::Error) -> io::Error {
    match error.kind() {
        io::ErrorKind::InvalidInput => io::Error::other(translated(
            "Audio priorities changed. Open them again before saving. Existing files are preserved.",
            "Ses öncelikleri değişti. Kaydetmeden önce yeniden açın. Var olan dosyalar korunur.",
        )),
        io::ErrorKind::AlreadyExists | io::ErrorKind::WouldBlock => io::Error::other(translated(
            "Audio priorities are locked. Try again later. Existing files are preserved.",
            "Ses öncelikleri kilitli. Daha sonra yeniden deneyin. Var olan dosyalar korunur.",
        )),
        _ => invalid(),
    }
}
fn digest(s: &str) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, s.as_bytes())
        .unwrap()
        .to_string()
}
fn list(v: &Value, capture: bool) -> Result<String> {
    let names = audio::devices(v, capture).ok_or_else(invalid)?;
    if names.is_empty() {
        return Ok("[]".into());
    }
    let lines: Vec<_> = names.iter().map(|s| format!("        \"{s}\"")).collect();
    Ok(format!("[\n{}\n    ]", lines.join(",\n")))
}
// Qt and GTK wrote the same v1 fields but used different empty arrays.
// Preserve the existing writer's format and reject every other byte change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EmptyLists {
    Multiline,
    Compact,
}
fn encode(p: &Value, style: EmptyLists) -> Result<String> {
    let devices = |names: &Value, capture| -> Result<String> {
        let text = list(names, capture)?;
        if text == "[]" && style == EmptyLists::Multiline {
            Ok("[\n    ]".into())
        } else {
            Ok(text)
        }
    };
    let delay = |v: &Value| {
        v["delay-ms"]
            .as_u64()
            .filter(|n| *n <= 5000)
            .ok_or_else(invalid)
    };
    let c = &p["uke.capture-return"];
    let wait = c["wait-for-idle"].as_bool().ok_or_else(invalid)?;
    Ok(format!(
        r#"{HEADER}"uke.capture-fallback": {},
    "uke.capture-return": {{
        "delay-ms": {},
        "wait-for-idle": {wait}
    }},
    "uke.playback-fallback": {},
    "uke.playback-return": {{
        "delay-ms": {}
    }}
"#,
        devices(&p["uke.capture-fallback"], true)?,
        delay(c)?,
        devices(&p["uke.playback-fallback"], false)?,
        delay(&p["uke.playback-return"])?
    ))
}
fn read(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    require(meta.is_file() && meta.nlink() == 1 && meta.len() <= 65536)?;
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    let opened = f.metadata()?;
    require(opened.ino() == meta.ino() && opened.dev() == meta.dev() && opened.nlink() == 1)?;
    let mut s = String::new();
    f.take(65537).read_to_string(&mut s)?;
    require(s.len() <= 65536)?;
    Ok(s)
}
fn decode(bytes: &str) -> Result<(Value, EmptyLists)> {
    let body = bytes.strip_prefix(HEADER).ok_or_else(invalid)?;
    let policy = serde_json::from_str(&format!("{{{body}}}"))?;
    for style in [EmptyLists::Multiline, EmptyLists::Compact] {
        if encode(&policy, style)? == bytes {
            return Ok((policy, style));
        }
    }
    Err(invalid())
}
fn current(path: &Path) -> Result<(Value, EmptyLists)> {
    let bytes = match read(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok((json!({"audio_revision":digest("")}), EmptyLists::Multiline))
        }
        Err(e) => return Err(e),
    };
    let (p, style) = decode(&bytes)?;
    Ok((json!({"audio_revision":digest(&bytes),"settings":p}), style))
}
struct Lock {
    path: PathBuf,
    file: fs::File,
}
impl Lock {
    fn acquire(path: &Path) -> Result<Self> {
        fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
        let mut lock = path.as_os_str().to_os_string();
        lock.push(".lock");
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&lock)?;
        Ok(Self {
            path: lock.into(),
            file,
        })
    }
    fn held(&self) -> bool {
        let (Ok(path), Ok(file)) = (self.path.symlink_metadata(), self.file.metadata()) else {
            return false;
        };
        path.ino() == file.ino() && path.dev() == file.dev()
    }
    fn write(&mut self, path: &Path, s: &str, expected: Option<&str>) -> Result<()> {
        require(self.held() && self.file.metadata()?.nlink() == 1)?;
        self.file.write_all(s.as_bytes())?;
        self.file.sync_all()?;
        require(self.held() && self.file.metadata()?.nlink() == 1)?;
        if let Some(revision) = expected {
            check_revision(path, revision)?;
            fs::rename(&self.path, path)?;
            Ok(())
        } else {
            fs::hard_link(&self.path, path)
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if self.held() {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn save_audio(path: &Path, revision: &str, settings: &Value) -> Result<()> {
    let dir = path.parent().ok_or_else(invalid)?;
    fs::create_dir_all(dir)?;
    // Share the Control advisory lock in addition to GTK's exclusive file.
    let guard = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path.with_extension("conf.guard"))?;
    let meta = guard.metadata()?;
    require(meta.is_file() && meta.nlink() == 1)?;
    guard.try_lock().map_err(io::Error::from)?;
    let mut lock = Lock::acquire(path)?;
    let style = check_revision(path, revision)?;
    let next = encode(settings, style)?;
    if digest(&next) == revision {
        return Ok(());
    }
    lock.write(path, &next, Some(revision))?;
    let _ = fs::File::open(dir).and_then(|directory| directory.sync_all());
    Ok(())
}
fn audio(a: &[&str]) -> Result<()> {
    require(Path::new("/usr/share/wireplumber/scripts/uke-playback-fallback.lua").is_file())?;
    let path =
        glib::user_config_dir().join("wireplumber/wireplumber.conf.d/99-uke-audio-fallback.conf");
    if a.is_empty() {
        println!("{}", current(&path)?.0);
        return Ok(());
    }
    let [revision, out, input, od, id, wait] = a else {
        return Err(invalid());
    };
    let n = |s: &str| s.parse::<u32>().map_err(|_| invalid());
    let p = json!({"uke.playback-fallback":names(out),"uke.capture-fallback":names(input),"uke.playback-return":{"delay-ms":n(od)?},"uke.capture-return":{"delay-ms":n(id)?,"wait-for-idle":wait.parse::<bool>().map_err(|_|invalid())?}});
    save_audio(&path, revision, &p)?;
    println!("{}", translated(
        "Audio priorities saved. Sign in again to apply them.",
        "Ses öncelikleri kaydedildi. Değişiklikleri uygulamak için oturumu kapatıp yeniden açın.",
    ));
    Ok(())
}
fn quote(s: &str) -> Result<String> {
    let mut out = String::from("\"");
    for ch in s.chars() {
        require(!ch.is_control())?;
        if ch == '%' {
            out.push('%')
        }
        if matches!(ch, '"' | '\\' | '$' | '`') {
            out.push('\\')
        }
        out.push(ch)
    }
    out.push('"');
    Ok(out)
}
fn shortcut(a: &[&str]) -> Result<()> {
    let [op, profile @ .., app] = a else {
        return Err(invalid());
    };
    require(
        matches!(*op, "create" | "remove") && Path::new(app).is_absolute() && !app.ends_with('/'),
    )?;
    let (prefix, title) = match profile {
        ["cpu", n @ ("5" | "10" | "20" | "30" | "40"), t @ ("100" | "500" | "1000" | "2000" | "5000")] => {
            (
                format!("/usr/bin/ukectl cpu-boost run {n} {t} -- "),
                format!("CPU {n}% {t} ms"),
            )
        }
        ["thp", p @ ("advised" | "off")] => (
            format!("/usr/bin/ukectl thp run {p} -- "),
            format!("THP {p}"),
        ),
        ["FEX"] => ("/usr/bin/FEX ".into(), "FEX FEX".into()),
        ["Vulkan"] => ("/usr/bin/uke-fex-vulkan -- ".into(), "FEX Vulkan".into()),
        _ => return Err(invalid()),
    };
    let name = format!(
        "{} ({title})",
        Path::new(app)
            .file_name()
            .ok_or_else(invalid)?
            .to_string_lossy()
    );
    let exec = format!("{prefix}{}", quote(app)?);
    let dest = glib::user_data_dir().join(format!(
        "applications/org.uke.Gtk.{}.desktop",
        digest(&exec)
    ));
    let file = glib::KeyFile::new();
    for (key, value) in [
        ("Type", "Application"),
        ("Name", &name),
        ("Exec", &exec),
        ("Icon", "applications-system"),
        ("Categories", "Utility;"),
    ] {
        file.set_string("Desktop Entry", key, value)
    }
    let text = file.to_data();
    let mut lock = Lock::acquire(&dest)?;
    if *op == "remove" {
        require(read(&dest)? == text.as_str())?;
        fs::remove_file(dest)?;
        println!("Removed menu shortcut.");
    } else {
        let app = Path::new(app);
        require(app.is_file())?;
        if profile.len() > 1 {
            require(app.metadata()?.permissions().mode() & 0o111 != 0)?
        } else {
            fs::File::open(app)?;
        }
        require(
            fs::metadata(prefix.split_whitespace().next().unwrap())?
                .permissions()
                .mode()
                & 0o111
                != 0,
        )?;
        lock.write(&dest, &text, None)?;
        println!("Added {name} to the applications menu.");
    }
    Ok(())
}
fn check() -> Result<()> {
    require(quote("/x a%")? == "\"/x a%%\"")?;
    require(list(&names("one,two"), false)? == "[\n        \"one\",\n        \"two\"\n    ]")?;
    for s in ["a,a", "mic.monitor", "bad name", "-flag", "a,"] {
        require(list(&names(s), true).is_err())?
    }
    for playback in ["-", "A,B"] {
        for capture in ["-", "C"] {
            let policy = json!({
                "uke.playback-fallback": names(playback),
                "uke.capture-fallback": names(capture),
                "uke.playback-return": {"delay-ms": 150},
                "uke.capture-return": {"delay-ms": 200, "wait-for-idle": true},
            });
            let text = encode(&policy, EmptyLists::Multiline)?;
            let compact = text.replace("[\n    ]", "[]");
            require(encode(&policy, EmptyLists::Compact)? == compact)?;
            for bytes in [&text, &compact] {
                let (decoded, layout) = decode(bytes)?;
                require(decoded == policy && encode(&decoded, layout)? == *bytes)?;
                require(decode(&format!("{bytes} ")).is_err())?;
                require(decode(&format!("{bytes},\"other\":true")).is_err())?;
            }
            if playback == "-" && capture == "-" {
                require(decode(&text.replacen("[\n    ]", "[]", 1)).is_err())?;
            }
        }
    }
    Ok(())
}
#[test]
fn inputs() {
    check().unwrap()
}
#[test]
fn preserve_user_files_and_observe_both_locks() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("uke-gtk-audio-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("audio.conf");
    let guard = path.with_extension("conf.guard");
    let lock = path.with_extension("conf.lock");
    let link = dir.join("other.conf");
    let mut policy = json!({
        "uke.playback-fallback": [],
        "uke.capture-fallback": ["mic"],
        "uke.playback-return": {"delay-ms": 5000},
        "uke.capture-return": {"delay-ms": 0, "wait-for-idle": false},
    });
    assert_eq!(current(&path)?.0["audio_revision"], digest(""));
    assert!(!path.exists() && !lock.exists() && !guard.exists());
    for style in [EmptyLists::Compact, EmptyLists::Multiline] {
        let original = encode(&policy, style)?;
        fs::write(&path, &original)?;
        let revision = digest(&original);
        let inode = path.metadata()?.ino();
        assert_eq!(current(&path)?.0["audio_revision"], revision);
        assert_eq!(path.metadata()?.ino(), inode);
        fs::write(&lock, "occupied")?;
        assert!(save_audio(&path, &revision, &policy).is_err());
        assert_eq!(fs::read_to_string(&lock)?, "occupied");
        fs::remove_file(&lock)?;
        let held = fs::File::open(&guard)?;
        held.lock()?;
        assert!(save_audio(&path, &revision, &policy).is_err());
        drop(held);
        assert!(save_audio(&path, &digest(""), &policy).is_err());
        fs::hard_link(&path, &link)?;
        assert!(save_audio(&path, &revision, &policy).is_err());
        fs::remove_file(&link)?;
        save_audio(&path, &revision, &policy)?;
        assert_eq!(fs::read_to_string(&path)?, original);
        assert_eq!(path.metadata()?.ino(), inode);
        policy["uke.capture-return"]["delay-ms"] = json!(120);
        save_audio(&path, &revision, &policy)?;
        assert_eq!(fs::read_to_string(&path)?, encode(&policy, style)?);
        policy["uke.capture-return"]["delay-ms"] = json!(0);
    }
    fs::write(&path, "# user")?;
    assert!(save_audio(&path, &digest("# user"), &policy).is_err());
    assert_eq!(fs::read_to_string(&path)?, "# user");
    fs::remove_file(&path)?;
    std::os::unix::fs::symlink(&link, &path)?;
    assert!(save_audio(&path, &digest(""), &policy).is_err());
    assert!(path.is_symlink() && !link.exists());
    fs::remove_file(path)?;
    fs::remove_file(guard)?;
    fs::remove_dir(dir)
}
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let a = args.iter().map(String::as_str).collect::<Vec<_>>();
    let result = match &a[..] {
        ["--self-test"] => check(),
        _ if unsafe { libc::geteuid() } == 0 => Err(invalid()),
        ["audio", args @ ..] => audio(args).map_err(audio_error),
        ["shortcut", args @ ..] => shortcut(args),
        _ => return 64.into(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
