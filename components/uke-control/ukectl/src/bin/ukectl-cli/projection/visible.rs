// SPDX-License-Identifier: MIT
//! Short, explicit WFD discovery. Only the service may set the global
//! advertisement. The active connection belongs to NetworkManager.
use std::{fs, process::Command};

const UNIT: &str = "uke-miracast-visible.service";
const RUNTIME: &str = "/run/uke-miracast-visible";
const STATE: &str = "/run/uke-miracast-visible/owner";
const WPA: &str = "fi.w1.wpa_supplicant1";
const OBJECT: &str = "/fi/w1/wpa_supplicant1";
// Primary sink, available, RTSP 7236. The discovery throughput field
// differs from the connected profile, so cleanup leaves that profile alone.
const ADVERT: &str = "ay 9 0 0 6 0 17 28 68 0 50";
const EMPTY: &str = "ay 0";

fn call(args: &[&str]) -> Result<String, ()> {
    let result = Command::new("/usr/bin/busctl")
        .env_clear()
        .args(["--system", "--no-pager", "--timeout=2s", "--auto-start=no"])
        .args(args).output().map_err(|_| ())?;
    if !result.status.success() { return Err(()); }
    Ok(String::from_utf8(result.stdout).map_err(|_| ())?.trim().to_string())
}

fn owner() -> Result<String, ()> {
    let reply = call(&["call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
        "org.freedesktop.DBus", "GetNameOwner", "s", WPA])?;
    let name = reply.strip_prefix("s \"").and_then(|s| s.strip_suffix('"')).ok_or(())?;
    let number = name.strip_prefix(":1.").ok_or(())?;
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) { return Err(()); }
    Ok(name.to_owned())
}

fn update(start: bool, prior: Option<&str>, current: &str, ies: &str) -> Result<Option<&'static str>, ()> {
    match (start, prior, ies) {
        (true, None, EMPTY) => Ok(Some(ADVERT)),
        (true, _, _) => Err(()),
        (false, Some(saved), ADVERT) if saved == current => Ok(Some(EMPTY)),
        _ => Ok(None),
    }
}

fn apply(start: bool) -> Result<(), ()> {
    if unsafe { libc::geteuid() } != 0 || std::env::var("RUNTIME_DIRECTORY").as_deref() != Ok(RUNTIME) {
        return Err(());
    }
    let prior = match fs::read_to_string(STATE) {
        Ok(id) => Some(id),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Err(()),
    };
    if !start && prior.is_none() { return Ok(()); }
    let id = owner()?;
    let read = || call(&["get-property", &id, OBJECT, WPA, "WFDIEs"]);
    let Some(value) = update(start, prior.as_deref(), &id, &read()?)? else { return Ok(()) };
    if start { fs::write(STATE, &id).map_err(|_| ())?; }
    let mut args = vec!["set-property", id.as_str(), OBJECT, WPA, "WFDIEs"];
    args.extend(value.split_ascii_whitespace());
    call(&args)?;
    if start && read()? != value { return Err(()); }
    Ok(())
}

pub(super) fn service(start: bool) -> Result<u8, (String, bool, u8)> {
    apply(start).map(|()| 0).map_err(|()| ("Miracast advertisement unavailable or busy".into(), false, 1))
}

pub(super) fn show() -> Result<(), (String, bool, u8)> {
    if Command::new("/usr/bin/systemctl").args(["--system", "start", UNIT])
        .status().is_ok_and(|s| s.success()) { Ok(()) }
    else { Err(("Could not advertise the wireless display".into(), false, 1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_never_claims_or_removes_another_profile() {
        let connected = "ay 9 0 0 6 0 17 28 68 0 200";
        assert_eq!(update(true, None, ":1.2", EMPTY), Ok(Some(ADVERT)));
        assert!(update(true, None, ":1.2", connected).is_err());
        assert!(update(true, None, ":1.2", ADVERT).is_err());
        assert_eq!(update(false, Some(":1.2"), ":1.2", ADVERT), Ok(Some(EMPTY)));
        assert_eq!(update(false, Some(":1.2"), ":1.2", connected), Ok(None));
        assert_eq!(update(false, Some(":1.2"), ":1.3", ADVERT), Ok(None));
        assert_eq!(update(false, None, ":1.2", ADVERT), Ok(None));
    }
}
