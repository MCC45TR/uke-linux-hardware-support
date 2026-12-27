// SPDX-License-Identifier: GPL-2.0-or-later
#[allow(dead_code)]
mod settings;
use settings::*;
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
};
unsafe extern "C" {
    fn geteuid() -> u32;
}
fn save(cfg: &Config, directory: &Path) -> std::io::Result<()> {
    let tmp = directory.join(format!(".uke.conf.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(cfg.encode().as_bytes())?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.sync_all()?;
        fs::rename(&tmp, directory.join("uke.conf"))?;
        File::open(directory)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let mut cfg = Config::load();
    match args.first().map(String::as_str) {
        Some("--version") if args.len() == 1 => println!("uke-splashctl 1.4.2"),
        Some("show") if args.len() == 1 => print!("{}", cfg.encode()),
        Some("result") if args.len() == 1 => {
            let data = read("/run/uke-splash/preparation", 512)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| read(RESULT, 512).ok())
                .unwrap_or_default();
            let text = data.trim_end();
            if !text.chars().any(char::is_control) {
                println!("{text}")
            }
        }
        Some("set") if args.len() > 1 => {
            if unsafe { geteuid() } != 0 {
                return Err("System settings require administrator authentication".into());
            }
            cfg.apply(args[1..].iter().map(String::as_str))?;
            save(&cfg, Path::new("/etc/plymouth"))?;
        }
        _ => return Err("Usage: uke-splashctl show | result | set key=value …".into()),
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
#[test]
fn atomic_write() {
    let d = env::temp_dir().join(format!("uke-settings-test-{}", std::process::id()));
    fs::create_dir(&d).unwrap();
    let cfg = Config::default();
    save(&cfg, &d).unwrap();
    assert_eq!(
        fs::read_to_string(d.join("uke.conf")).unwrap(),
        cfg.encode()
    );
    fs::remove_file(d.join("uke.conf")).unwrap();
    fs::remove_dir(d).unwrap()
}
