// SPDX-License-Identifier: GPL-2.0-or-later
//! A second, narrowly scoped systemd password agent. Plymouth handles the
//! physical keyboard independently. Never feed synthetic keys to a console.
use std::{
    collections::BTreeMap,
    fs,
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
};

const DIR: &str = "/run/systemd/ask-password";
// /proc/PID/exe resolves the Fedora compatibility symlink to /usr/bin.
// Trust only the two executable locations, never arbitrary symlink targets.
fn expected_program(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some("/usr/bin/systemd-cryptsetup" | "/usr/lib/systemd/systemd-cryptsetup")
    )
}
const MAX: usize = 256;
unsafe extern "C" {
    fn uke_locked(len: usize) -> *mut u8;
    fn uke_erase(buf: *mut u8, len: usize);
    fn uke_monotonic_usec() -> u64;
}

// One private, non-dumpable, locked mapping. The wire format is constructed
// in place so neither reallocations nor an extra packet retain a copy.
pub struct Answer {
    mem: std::ptr::NonNull<u8>,
    used: usize,
}
impl Answer {
    pub fn new() -> Option<Self> {
        let mem = std::ptr::NonNull::new(unsafe { uke_locked(MAX + 1) })?;
        unsafe { mem.as_ptr().write(b'+') };
        Some(Self { mem, used: 0 })
    }
    pub fn push(&mut self, c: char) -> bool {
        if c.is_control() || self.used + c.len_utf8() > MAX {
            return false;
        }
        let room = unsafe {
            std::slice::from_raw_parts_mut(self.mem.as_ptr().add(1 + self.used), MAX - self.used)
        };
        self.used += c.encode_utf8(room).len();
        true
    }
    pub fn pop(&mut self) {
        while self.used > 0 {
            let b = unsafe { self.mem.as_ptr().add(self.used) };
            let last = unsafe { b.read() & 0xc0 != 0x80 };
            unsafe { b.write_volatile(0) };
            self.used -= 1;
            if last {
                break;
            }
        }
    }
    pub fn count(&self) -> usize {
        self.packet()[1..]
            .iter()
            .filter(|b| **b & 0xc0 != 0x80)
            .count()
    }
    fn packet(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.mem.as_ptr(), self.used + 1) }
    }
    fn send(&self, socket: &UnixDatagram) -> bool {
        self.used > 0 && socket.send(self.packet()).ok() == Some(self.used + 1)
    }
}
impl Drop for Answer {
    fn drop(&mut self) {
        unsafe { uke_erase(self.mem.as_ptr(), MAX + 1) }
    }
}

#[derive(PartialEq, Eq)]
struct Ask {
    pid: u32,
    socket: PathBuf,
    until: u64,
}
fn parse(raw: &str, prompt: &str, now: u64) -> Option<Ask> {
    let mut lines = raw.lines();
    if lines.next()? != "[Ask]" || prompt.is_empty() || now == 0 {
        return None;
    }
    let mut fields = BTreeMap::new();
    for line in lines {
        let (k, v) = line.split_once('=')?;
        if !k.bytes().all(|b| b.is_ascii_alphanumeric())
            || v.chars().any(char::is_control)
            || fields.insert(k, v).is_some()
        {
            return None;
        }
    }
    let get = |k: &str| fields.get(k).copied();
    // systemd 263 appends "/sck." to a directory that can already end
    // in '/'. Only allow the two observed separators and a hex basename.
    let file = get("Socket")?.strip_prefix("/run/systemd/ask-password/")?;
    let suffix = file
        .strip_prefix('/')
        .unwrap_or(file)
        .strip_prefix("sck.")?;
    let dev = get("Id")?.strip_prefix("cryptsetup:/dev/")?;
    let pid = get("PID")?.parse().ok()?;
    let until = get("NotAfter")?.parse().ok()?;
    if pid <= 1
        || (until != 0 && until <= now)
        || get("Message")? != prompt
        || get("Echo")? != "0"
        || get("Silent")? != "0"
        || get("Icon")? != "drive-harddisk"
        || suffix.is_empty()
        || suffix.len() > 16
        || !suffix.bytes().all(|b| b.is_ascii_hexdigit())
        || dev.is_empty()
        || dev
            .split('/')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return None;
    }
    Some(Ask {
        pid,
        until,
        socket: get("Socket")?.into(),
    })
}
fn trusted(path: impl AsRef<Path>) -> Option<fs::Metadata> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.uid() == 0 && m.mode() & 0o022 == 0).then_some(m)
}
#[derive(PartialEq, Eq)]
struct Identity {
    ask: Ask,
    request: (u64, u64),
    socket: (u64, u64),
    raw: String,
}
fn identity(prompt: &str) -> Option<Identity> {
    if !trusted(DIR)?.is_dir() {
        return None;
    }
    let mut files = fs::read_dir(DIR).ok()?.filter(|f| {
        f.as_ref().map_or(true, |e| {
            e.file_name().as_encoded_bytes().starts_with(b"ask.")
        })
    });
    let path = files.next()?.ok()?.path();
    if files.next().is_some() {
        return None;
    }
    let m = trusted(&path)?;
    if !m.is_file() || m.nlink() != 1 {
        return None;
    }
    let raw = crate::settings::read(&path, 8192).ok()?;
    let ask = parse(&raw, prompt, unsafe { uke_monotonic_usec() })?;
    let sock = trusted(&ask.socket)?;
    if !sock.file_type().is_socket() || sock.mode() & 0o077 != 0 || sock.nlink() != 1 {
        return None;
    }
    let proc = format!("/proc/{}", ask.pid);
    let link = format!("{proc}/exe");
    let path = fs::read_link(&link).ok()?;
    if !expected_program(&path) || !trusted(&proc)?.is_dir() {
        return None;
    }
    let exe = fs::metadata(&link).ok()?;
    let known = trusted(path)?;
    if known.mode() & 0o111 == 0
        || !known.is_file()
        || exe.ino() != known.ino()
        || exe.dev() != known.dev()
    {
        return None;
    }
    Some(Identity {
        ask,
        raw,
        request: (m.dev(), m.ino()),
        socket: (sock.dev(), sock.ino()),
    })
}
pub struct Challenge {
    original: Identity,
    peer: UnixDatagram,
    pub prompt: String,
}
impl Challenge {
    pub fn open(prompt: &str) -> Option<Self> {
        let original = identity(prompt)?;
        let peer = UnixDatagram::unbound().ok()?;
        peer.set_nonblocking(true).ok()?;
        peer.connect(&original.ask.socket).ok()?;
        let result = Self {
            original,
            peer,
            prompt: prompt.into(),
        };
        result.live().then_some(result)
    }
    pub fn live(&self) -> bool {
        identity(&self.prompt).as_ref() == Some(&self.original)
    }
    pub fn reply(&self, a: &Answer) -> bool {
        self.live() && a.send(&self.peer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const RAW:&str="[Ask]\nPID=42\nEcho=0\nSilent=0\nSocket=/run/systemd/ask-password/sck.9a3\nId=cryptsetup:/dev/dm-2\nIcon=drive-harddisk\nMessage=Unlock\nNotAfter=110\n";
    #[test]
    fn allow_only_installed_cryptsetup_locations() {
        for path in [
            "/usr/bin/systemd-cryptsetup",
            "/usr/lib/systemd/systemd-cryptsetup",
        ] {
            assert!(expected_program(Path::new(path)));
        }
        for path in [
            "/tmp/systemd-cryptsetup",
            "/usr/bin/systemd-cryptsetup (deleted)",
            "/usr/bin/systemd-ask-password",
            "/usr/bin/cryptsetup",
        ] {
            assert!(!expected_program(Path::new(path)));
        }
    }
    #[test]
    fn requires_exact_live_disk_request() {
        assert!(parse(RAW, "Unlock", 100).is_some());
        assert!(parse(&RAW.replace("/sck.", "//sck."), "Unlock", 100).is_some());
        for invalid in ["///sck.", "/./sck.", "/../sck.", "/child/sck.", "/sck./"] {
            assert!(parse(&RAW.replace("/sck.", invalid), "Unlock", 100).is_none());
        }
        assert!(parse(RAW, "Unlock", 110).is_none());
        assert!(parse(RAW, "Other", 100).is_none());
        for (from, to) in [
            ("Echo=0", "Echo=1"),
            ("Silent=0", "Silent=1"),
            ("cryptsetup:", "user:"),
            ("sck.9a3", "sck.9/../../../tmp"),
            ("/dev/dm-2", "/dev/../tmp"),
            ("PID=42", "PID=42\nPID=18"),
            ("PID=42", "PID=1"),
        ] {
            assert!(parse(&RAW.replace(from, to), "Unlock", 100).is_none());
        }
    }
    #[test]
    fn bounded_datagram_and_utf8_backspace() {
        let (tx, rx) = UnixDatagram::pair().unwrap();
        let mut a = Answer::new().unwrap();
        assert!(!a.send(&tx));
        for c in "üAğ".chars() {
            assert!(a.push(c));
        }
        a.pop();
        assert_eq!(a.count(), 2);
        assert!(a.send(&tx));
        let mut bytes = [0; 16];
        let n = rx.recv(&mut bytes).unwrap();
        assert_eq!(&bytes[..n], "+üA".as_bytes());
        for _ in 0..MAX {
            a.push('a');
        }
        assert!(!a.push('b'));
        for _ in 0..MAX {
            a.pop();
        }
        assert_eq!(a.count(), 0);
        assert!(!a.push('\0'));
    }
}
