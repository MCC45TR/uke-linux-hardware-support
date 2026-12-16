// SPDX-License-Identifier: MIT
use adw::glib;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::ExitCode,
};
const HEADER: &str = "# Uke Control audio priorities v1\n";
type Result<T> = io::Result<T>;
fn invalid() -> io::Error {
    io::Error::other(
        "Check the selected values and permissions. Existing or modified files are preserved.",
    )
}
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn digest(s: &str) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, s.as_bytes())
        .unwrap()
        .to_string()
}
fn list(v: &Value, capture: bool) -> Result<String> {
    let names = v.as_array().ok_or_else(invalid)?;
    require(names.len() <= 32)?;
    if names.is_empty() {
        return Ok("[]".into());
    }
    let mut seen = HashSet::new();
    let mut lines = vec![];
    for item in names {
        let s = item.as_str().ok_or_else(invalid)?;
        require(
            !s.is_empty()
                && s.len() <= 256
                && !s.starts_with('-')
                && !(capture && s.ends_with(".monitor"))
                && seen.insert(s)
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b)),
        )?;
        lines.push(format!("        \"{s}\""));
    }
    Ok(format!("[\n{}\n    ]", lines.join(",\n")))
}
fn names(csv: &str) -> Value {
    if csv == "-" {
        json!([])
    } else {
        json!(csv.split(',').collect::<Vec<_>>())
    }
}
fn encode(p: &Value) -> Result<String> {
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
        list(&p["uke.capture-fallback"], true)?,
        delay(c)?,
        list(&p["uke.playback-fallback"], false)?,
        delay(&p["uke.playback-return"])?
    ))
}
fn read(path: &Path) -> Result<String> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)?;
    require(f.metadata()?.is_file())?;
    let mut s = String::new();
    f.take(65537).read_to_string(&mut s)?;
    require(s.len() <= 65536)?;
    Ok(s)
}
fn current(path: &Path) -> Result<Value> {
    let bytes = match read(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(json!({"audio_revision":digest("")}))
        }
        Err(e) => return Err(e),
    };
    let body = bytes.strip_prefix(HEADER).ok_or_else(invalid)?;
    let p = serde_json::from_str(&format!("{{{body}}}"))?;
    require(encode(&p)? == bytes)?;
    Ok(json!({"audio_revision":digest(&bytes),"settings":p}))
}
struct Lock(PathBuf, bool);
impl Lock {
    fn acquire(path: &Path) -> Result<Self> {
        fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
        let lock = PathBuf::from(format!("{}.lock", path.display()));
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&lock)?;
        Ok(Self(lock, true))
    }
    fn write(&mut self, path: &Path, s: &str, replace: bool) -> Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.0)?;
        f.write_all(s.as_bytes())?;
        f.sync_all()?;
        if replace {
            fs::rename(&self.0, path)?;
            self.1 = false;
            Ok(())
        } else {
            fs::hard_link(&self.0, path)
        }
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if self.1 {
            let _ = fs::remove_file(&self.0);
        }
    }
}
fn audio(a: &[&str]) -> Result<()> {
    require(Path::new("/usr/share/wireplumber/scripts/uke-playback-fallback.lua").is_file())?;
    let path =
        glib::user_config_dir().join("wireplumber/wireplumber.conf.d/99-uke-audio-fallback.conf");
    if a.is_empty() {
        println!("{}", current(&path)?);
        return Ok(());
    }
    let [revision, out, input, od, id, wait] = a else {
        return Err(invalid());
    };
    let n = |s: &str| s.parse::<u32>().map_err(|_| invalid());
    let p = json!({"uke.playback-fallback":names(out),"uke.capture-fallback":names(input),"uke.playback-return":{"delay-ms":n(od)?},"uke.capture-return":{"delay-ms":n(id)?,"wait-for-idle":wait.parse::<bool>().map_err(|_|invalid())?}});
    let next = encode(&p)?;
    let mut lock = Lock::acquire(&path)?;
    require(current(&path)?["audio_revision"] == *revision)?;
    lock.write(&path, &next, true)?;
    println!("Audio priorities saved. Sign in again to apply them.");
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
        lock.write(&dest, &text, false)?;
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
    Ok(())
}
#[test]
fn inputs() {
    check().unwrap()
}
fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let a = args.iter().map(String::as_str).collect::<Vec<_>>();
    let result = match &a[..] {
        ["--self-test"] => check(),
        _ if unsafe { libc::geteuid() } == 0 => Err(invalid()),
        ["audio", args @ ..] => audio(args),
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
