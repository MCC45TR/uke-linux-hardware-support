// SPDX-License-Identifier: MIT
// Cable-only ADB 1.0 transport adapted from Uke Recovery. One active stream.
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn descriptors_and_packet_boundaries() {
        let d = descriptors();
        assert_eq!(d.len(), 105);
        assert_eq!(&d[86..92], &[6, 48, 15, 0, 0, 0]);
        assert_eq!(&d[29..32], &[255, 66, 1]);
        let data = wire(*b"WRTE", 1, 7, b"help").unwrap();
        let mut expected = data.clone();
        let msg = packet(&mut expected.as_slice()).unwrap();
        assert_eq!(msg.data, b"help");
        expected[24] ^= 1;
        assert!(packet(&mut expected.as_slice()).is_err());
        expected[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(packet(&mut expected.as_slice()).is_err());
        assert!(wire(*b"WRTE", 1, 7, &[0; 4097]).is_err());
    }
    #[test]
    fn only_flat_sdcard_paths() {
        assert_eq!(filename("/sdcard/recovery.txt").unwrap(), "recovery.txt");
        for s in [
            "/",
            "../secret",
            "/sdcard/..",
            "/sdcard/.ssh",
            "/sdcard/",
            "/sdcard/dir/test",
            "/sdcard/\n",
            "/home/a",
        ] {
            assert!(filename(s).is_err(), "{s}");
        }
    }
    #[test]
    fn invalid_key_never_authorizes() {
        assert!(parse_key(&[65; 700]).is_err());
        assert!(!verified(&[0; 524], &[1; 20], &[0; 256]));
    }
    #[test]
    fn no_open_or_public_key_before_proof() {
        let (ipc, controller) = UnixDatagram::pair().unwrap();
        controller.set_nonblocking(true).unwrap();
        for response in [
            wire(*b"OPEN", 1, 0, b"shell:id\0").unwrap(),
            wire(*b"AUTH", 3, 0, b"invalid key\0").unwrap(),
            wire(*b"AUTH", 2, 0, &[0; 256]).unwrap(),
        ] {
            let mut bytes = wire(*b"CNXN", 0x01000000, 4096, b"host::\0").unwrap();
            bytes.extend(response);
            let mut link = Link {
                input: bytes.as_slice(),
                output: Vec::new(),
                local: 0,
                remote: 0,
                buffer: vec![],
                closed: false,
            };
            assert!(link.auth(&ipc, &[]).is_err());
            let mut sent = link.output.as_slice();
            while !sent.is_empty() {
                let p = packet(&mut sent).unwrap();
                assert_eq!((p.cmd, p.a, p.data.len()), (*b"AUTH", 1, 20));
            }
            assert_eq!(
                controller.recv(&mut [0; 524]).unwrap_err().kind(),
                io::ErrorKind::WouldBlock
            );
        }
    }
}

use super::{check, denied};
#[path = "adb_isolation.rs"]
mod isolation;
#[path = "reverse.rs"]
mod reverse;
#[path = "adb_shell.rs"]
mod shell_v2;
use std::os::fd::{AsRawFd, FromRawFd};
use std::{
    ffi::{c_int, c_void},
    fs::File,
    io::{self, Read, Write},
    os::unix::{fs::MetadataExt, net::UnixDatagram},
};

pub(super) type Key = [u8; 524];
type Ptr = *mut c_void;
#[link(name = "crypto")]
unsafe extern "C" {
    fn SHA256(data: *const u8, n: usize, out: *mut u8) -> *mut u8;
    fn EVP_DecodeBlock(dst: *mut u8, src: *const u8, n: c_int) -> c_int;
    fn BN_lebin2bn(data: *const u8, n: c_int, b: Ptr) -> Ptr;
    fn BN_free(b: Ptr);
    fn RSA_new() -> Ptr;
    fn RSA_free(k: Ptr);
    fn RSA_set0_key(k: Ptr, n: Ptr, e: Ptr, d: Ptr) -> c_int;
    fn RSA_verify(
        kind: c_int,
        token: *const u8,
        len: u32,
        sig: *const u8,
        n: u32,
        key: Ptr,
    ) -> c_int;
    fn getrandom(buf: *mut u8, n: usize, flags: u32) -> isize;
}

pub(super) fn fingerprint(k: &Key) -> String {
    let mut hash = [0; 32];
    if unsafe { SHA256(k.as_ptr(), k.len(), hash.as_mut_ptr()) }.is_null() {
        return String::new();
    }
    hash.iter().map(|b| format!("{b:02X}")).collect()
}

pub(super) fn valid(k: &Key) -> bool {
    // Android's RSA public key structure, little-endian words. Never use
    // host supplied Montgomery parameters for signature verification.
    k[..4] == 64_u32.to_le_bytes()
        && k[8] & 1 == 1
        && k[263] & 128 != 0
        && k[520..] == 65537u32.to_le_bytes()
}

fn parse_key(data: &[u8]) -> io::Result<Key> {
    let s = data
        .split(|x| matches!(x, b' ' | 0))
        .next()
        .ok_or_else(denied)?;
    check(s.len() == 700 && s[699] == b'=')?;
    let mut decoded = [0u8; 525];
    check(unsafe { EVP_DecodeBlock(decoded.as_mut_ptr(), s.as_ptr(), 700) } == 525)?;
    let k: Key = decoded[..524].try_into().unwrap();
    check(valid(&k))?;
    Ok(k)
}

fn verified(k: &Key, token: &[u8; 20], signature: &[u8]) -> bool {
    if !valid(k) || signature.len() != 256 {
        return false;
    }
    // ADB AUTH signs the raw, random 20-byte challenge as an SHA1 digest.
    unsafe {
        let null = std::ptr::null_mut();
        let key = RSA_new();
        let n = BN_lebin2bn(k[8..].as_ptr(), 256, null);
        let e = BN_lebin2bn(k[520..].as_ptr(), 4, null);
        if key.is_null() || n.is_null() || e.is_null() || RSA_set0_key(key, n, e, null) != 1 {
            BN_free(n);
            BN_free(e);
            RSA_free(key);
            return false;
        }
        let good = RSA_verify(64, token.as_ptr(), 20, signature.as_ptr(), 256, key) == 1;
        RSA_free(key);
        good
    }
}

pub(super) fn descriptors() -> Vec<u8> {
    let mut b = Vec::new();
    for n in [3u32, 105, 7, 3, 3, 5] {
        b.extend(n.to_le_bytes())
    }
    for size in [64u16, 512, 1024] {
        b.extend([9, 4, 0, 0, 2, 0xff, 0x42, 1, 1]);
        for ep in [1, 0x82] {
            b.extend([7, 5, ep, 2]);
            b.extend(size.to_le_bytes());
            b.push(0);
            if size == 1024 {
                b.extend([6, 48, 15, 0, 0, 0]);
            }
        }
    }
    b
}

// Never copy an unverified device-tree model or a serial number to the host.
fn linux_name(name: &str) -> &'static str {
    match name.trim() {
        "POCO Pad X1" => "POCO Pad X1 Linux",
        "Xiaomi Pad 7" => "Xiaomi Pad 7 Linux",
        _ => "Uke Linux",
    }
}
pub(super) fn product() -> &'static str {
    linux_name(&std::fs::read_to_string("/sys/firmware/uke/product_name").unwrap_or_default())
}
#[test]
fn product_identity() {
    assert_eq!(linux_name("POCO Pad X1\n"), "POCO Pad X1 Linux");
    assert_eq!(linux_name("Xiaomi Pad 7"), "Xiaomi Pad 7 Linux");
    assert_eq!(linux_name("unknown"), "Uke Linux");
}

const MAX: usize = 4096;
struct Packet {
    cmd: [u8; 4],
    a: u32,
    b: u32,
    data: Vec<u8>,
}
fn sum(data: &[u8]) -> u32 {
    data.iter().map(|&x| u32::from(x)).sum()
}
fn wire(cmd: [u8; 4], a: u32, b: u32, p: &[u8]) -> io::Result<Vec<u8>> {
    check(p.len() <= MAX)?;
    let c = u32::from_le_bytes(cmd);
    let mut out = Vec::with_capacity(p.len() + 24);
    for n in [c, a, b, p.len() as u32, sum(p), !c] {
        out.extend(n.to_le_bytes())
    }
    out.extend(p);
    Ok(out)
}
fn packet(input: &mut impl Read) -> io::Result<Packet> {
    let mut h = [0u8; 24];
    input.read_exact(&mut h)?;
    let num = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
    let len = num(12) as usize;
    check(num(0) == !num(20) && len <= MAX)?;
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    let cmd = h[..4].try_into().unwrap();
    // The initial version negotiation can already omit the checksum.
    check(num(16) == sum(&data) || (cmd == *b"CNXN" && num(4) >= 0x01000001 && num(16) == 0))?;
    Ok(Packet {
        cmd,
        a: num(4),
        b: num(8),
        data,
    })
}
struct Link<R, W> {
    input: R,
    output: W,
    local: u32,
    remote: u32,
    buffer: Vec<u8>,
    closed: bool,
}
impl<R: Read, W: Write> Link<R, W> {
    fn send(&mut self, op: &[u8; 4], a: u32, b: u32, p: &[u8]) -> io::Result<()> {
        let v = wire(*op, a, b, p)?;
        self.output.write_all(&v[..24])?;
        self.output.write_all(&v[24..])
    }
    fn reply(&mut self, op: &[u8; 4], p: &[u8]) -> io::Result<()> {
        self.send(op, self.local, self.remote, p)
    }
    fn auth(&mut self, ipc: &UnixDatagram, keys: &[Key]) -> io::Result<Key> {
        let hello = packet(&mut self.input)?;
        check(hello.cmd == *b"CNXN" && hello.a >= 0x01000000 && hello.b >= MAX as u32)?;
        let mut signatures = vec![];
        let mut token = [0; 20];
        check(unsafe { getrandom(token.as_mut_ptr(), 20, 0) } == 20)?;
        let peer = loop {
            self.send(b"AUTH", 1, 0, &token)?;
            let p = packet(&mut self.input)?;
            check(p.cmd == *b"AUTH" && p.b == 0)?;
            match p.a {
                2 if p.data.len() == 256 && signatures.len() < 16 => {
                    if let Some(key) = keys.iter().find(|k| verified(k, &token, &p.data)) {
                        break *key;
                    }
                    signatures.push(p.data);
                }
                3 => {
                    let k = parse_key(&p.data)?;
                    // The key message alone is not proof of possession.
                    check(signatures.iter().any(|sig| verified(&k, &token, sig)))?;
                    ipc.send(&k)?;
                    consent(ipc)?;
                    break k;
                }
                _ => return Err(denied()),
            }
        };
        ipc.send(b"A")?;
        let state = "device";
        let name = product();
        self.send(
            b"CNXN",
            0x01000000,
            MAX as u32,
            format!("{state}::ro.product.name=uke;ro.product.model={name};ro.product.device=uke;features=shell_v2;\0")
                .as_bytes(),
        )?;
        Ok(peer)
    }
    fn pump(&mut self, ack: bool) -> io::Result<()> {
        while !self.closed {
            let p = packet(&mut self.input)?;
            // This transport offers one channel. An unrelated OPEN (for example a
            // desktop probe) must not tear down the interactive terminal.
            if p.cmd == *b"OPEN" && p.a != 0 && p.b == 0 {
                self.send(b"CLSE", 0, p.a, &[])?;
                if !ack {
                    return Ok(());
                }
                continue;
            }
            if p.b != self.local && matches!(&p.cmd, b"CLSE" | b"OKAY" | b"WRTE") {
                if !ack {
                    return Ok(());
                }
                continue;
            }
            check(p.a == self.remote && p.b == self.local)?;
            match &p.cmd {
                b"CLSE" => {
                    self.closed = true;
                    break;
                }
                b"OKAY" if ack => return Ok(()),
                b"WRTE" if !p.data.is_empty() => {
                    check(self.buffer.len() + p.data.len() <= 131072)?;
                    self.buffer.extend(p.data);
                    self.reply(b"OKAY", &[])?;
                    if !ack {
                        return Ok(());
                    }
                }
                _ => return Err(denied()),
            }
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }
    fn take_bytes(&mut self, n: usize) -> io::Result<Vec<u8>> {
        check(n <= 65536)?;
        while self.buffer.len() < n {
            self.pump(false)?;
        }
        Ok(self.buffer.drain(..n).collect())
    }
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        for part in bytes.chunks(MAX) {
            self.reply(b"WRTE", part)?;
            self.pump(true)?;
        }
        Ok(())
    }
    fn sync(&mut self, home: &File) -> io::Result<()> {
        loop {
            let (cmd, n) = self.record()?;
            if &cmd == b"QUIT" {
                return Ok(());
            }
            check(n <= 1024)?;
            let req = String::from_utf8(self.take_bytes(n)?).map_err(|_| denied())?;
            match &cmd {
                b"STAT" => {
                    let meta = if matches!(req.as_str(), "/sdcard" | "/sdcard/") {
                        Some(home.metadata()?)
                    } else {
                        filename(&req)
                            .ok()
                            .and_then(|s| regular(home, s).ok())
                            .and_then(|f| f.metadata().ok())
                    };
                    let mut v = b"STAT".to_vec();
                    for n in meta.map_or([0; 3], |m| [m.mode(), m.len() as u32, m.mtime() as u32]) {
                        v.extend(n.to_le_bytes());
                    }
                    self.write(&v)?;
                }
                b"RECV" => {
                    let mut f = regular(home, filename(&req)?)?;
                    let mut buf = [0; 65536];
                    loop {
                        let n = f.read(&mut buf)?;
                        self.event(if n == 0 { b"DONE" } else { b"DATA" }, &buf[..n])?;
                        if n == 0 {
                            break;
                        }
                    }
                }
                b"SEND" => {
                    let (path, mode) = req.rsplit_once(',').ok_or_else(denied)?;
                    check(
                        mode.parse::<u32>()
                            .is_ok_and(|m| matches!(m & 0o170000, 0 | 0o100000)),
                    )?;
                    let name = filename(path)?;
                    let mut f = temporary(home)?;
                    self.upload(&mut f, 1 << 30)?;
                    publish(&f, home, name)?;
                    self.event(b"OKAY", &[])?;
                }
                _ => return Err(denied()),
            }
        }
    }
    fn upload(&mut self, f: &mut File, limit: u64) -> io::Result<()> {
        let mut total = 0;
        loop {
            let (kind, n) = self.record()?;
            if &kind == b"DONE" {
                break;
            }
            total += n as u64;
            check(&kind == b"DATA" && (1..=65536).contains(&n) && total <= limit)?;
            space(f, n as u64)?;
            f.write_all(&self.take_bytes(n)?)?;
        }
        f.sync_all()
    }
    fn event(&mut self, cmd: &[u8; 4], bytes: &[u8]) -> io::Result<()> {
        let mut v = cmd.to_vec();
        v.extend((bytes.len() as u32).to_le_bytes());
        v.extend(bytes);
        self.write(&v)
    }
    fn record(&mut self) -> io::Result<([u8; 4], usize)> {
        let h = self.take_bytes(8)?;
        Ok((
            h[..4].try_into().unwrap(),
            u32::from_le_bytes(h[4..].try_into().unwrap()) as usize,
        ))
    }
}

fn consent(ipc: &UnixDatagram) -> io::Result<()> {
    let mut v = [0; 8];
    check(ipc.recv(&mut v)? == 1 && v[0] == b'Y')
}
fn filename(path: &str) -> io::Result<&str> {
    let file = path.strip_prefix("/sdcard/").ok_or_else(denied)?;
    check(
        !file.starts_with('.')
            && file.len() <= 240
            && !file.is_empty()
            && !file.contains('/')
            && !file.chars().any(char::is_control),
    )?;
    Ok(file)
}
fn regular(home: &File, name: &str) -> io::Result<File> {
    let f = relative(home, name, libc::O_RDONLY | libc::O_NONBLOCK)?;
    let m = f.metadata()?;
    check(m.is_file() && m.nlink() == 1 && m.len() <= 1 << 30)?;
    Ok(f)
}
fn relative(dir: &File, name: &str, flags: i32) -> io::Result<File> {
    let path = std::ffi::CString::new(name).map_err(|_| denied())?;
    let fd = unsafe {
        libc::openat(
            dir.as_raw_fd(),
            path.as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn temporary(dir: &File) -> io::Result<File> {
    relative(dir, ".", libc::O_TMPFILE | libc::O_RDWR)
}
fn publish(f: &File, dir: &File, name: &str) -> io::Result<()> {
    let name = std::ffi::CString::new(name).map_err(|_| denied())?;
    let path = std::ffi::CString::new(format!("/proc/self/fd/{}", f.as_raw_fd())).unwrap();
    check(
        unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                path.as_ptr(),
                dir.as_raw_fd(),
                name.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        } == 0,
    )
}
fn space(f: &File, needed: u64) -> io::Result<()> {
    let mut v = unsafe { std::mem::zeroed::<libc::statvfs>() };
    check(
        unsafe { libc::fstatvfs(f.as_raw_fd(), &mut v) } == 0
            && v.f_frsize.saturating_mul(v.f_bavail) >= needed + (2 << 30)
            && (v.f_files == 0 || v.f_favail > 1024),
    )
}
fn port(text: &str) -> io::Result<u16> {
    text.parse::<u16>()
        .ok()
        .filter(|n| *n >= 1024)
        .ok_or_else(denied)
}
fn command_line(cmd: &str) -> String {
    match cmd.trim() {
        "logcat"
        | "exec logcat"
        | "dumpsys"
        | "screencap"
        | "screencap -p"
        | "screenrecord"
        | "screenrecord /sdcard/screen.webm" => {
            "echo 'Personal session access is disabled for USB debugging.' >&2; exit 126"
        }
        "getprop" => "uname -srm",
        "getprop ro.product.model" => "cat /sys/firmware/uke/product_name",
        "getprop ro.build.version.release" => "uname -r",
        _ => cmd,
    }
    .to_owned()
}
impl Link<File, File> {
    fn relay(&mut self, mut src: impl Read + AsRawFd, mut dst: impl Write) -> io::Result<()> {
        let mut data = [0; MAX];
        loop {
            if !self.buffer.is_empty() {
                dst.write_all(&std::mem::take(&mut self.buffer))?
            }
            let mut fds = [src.as_raw_fd(), self.input.as_raw_fd()].map(|fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
                return Err(io::Error::last_os_error());
            }
            if fds[1].revents != 0 {
                self.pump(false)?
            }
            if fds[0].revents != 0 {
                let n = src.read(&mut data)?;
                if n == 0 {
                    return Ok(());
                }
                self.write(&data[..n])?;
            }
        }
    }
    fn shell(&mut self, home: &File, cmd: &str) -> io::Result<()> {
        shell_v2::run(
            self,
            home,
            shell_v2::Spec {
                command: cmd,
                pty: cmd.is_empty(),
                term: "xterm-256color",
            },
            false,
        )
    }
}
// FunctionFS bulk endpoints have no poll callback. The VFS consequently
// reports readable even when the next host packet has not been submitted.
// Poll a bounded socket instead. Only this reader may block on the endpoint.
// Keep the two USB transfers (header and payload) separate on the wire.
fn pollable_input(mut endpoint: impl Read + Send + 'static) -> io::Result<File> {
    use std::os::fd::OwnedFd;
    let (rx, mut tx) = std::os::unix::net::UnixStream::pair()?;
    std::thread::Builder::new()
        .name("uke-adb-usb-rx".into())
        .spawn(move || {
            let mut buf = [0u8; 24 + MAX];
            let mut aligned = false;
            loop {
                // A host may terminate an aligned payload with one USB ZLP.
                // Consume it only between frames, never in a partial header.
                let received = match endpoint.read(&mut buf[..24]) {
                    Ok(0) if aligned => {
                        aligned = false;
                        continue;
                    }
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                };
                if endpoint.read_exact(&mut buf[received..24]).is_err() {
                    break;
                }
                let len = u32::from_le_bytes(buf[12..16].try_into().unwrap()) as usize;
                aligned = len != 0 && len % 64 == 0;
                if len > MAX
                    || endpoint.read_exact(&mut buf[24..24 + len]).is_err()
                    || tx.write_all(&buf[..24 + len]).is_err()
                {
                    break;
                }
            }
        })?;
    Ok(File::from(OwnedFd::from(rx)))
}

// FunctionFS _IOW('g', 134, __u32). Terminate only the final transfer of a
// container. Intermediate bulk chunks must never acquire short packets.
pub(super) fn zlp(file: &File, enable: bool) -> io::Result<()> {
    let flag = u32::from(enable);
    if unsafe { libc::ioctl(file.as_raw_fd(), 0x40046786, &flag) } < 0 {
        let e = io::Error::last_os_error();
        if e.raw_os_error() != Some(libc::ENOTTY) {
            return Err(e);
        }
    }
    Ok(())
}
pub(super) fn run(
    ep: File,
    input: File,
    output: File,
    ipc: UnixDatagram,
    keys: Vec<Key>,
    home: File,
) -> io::Result<()> {
    let mut link = Link {
        input,
        output,
        local: 0,
        remote: 0,
        buffer: vec![],
        closed: false,
    };
    let mut msg = [0u8; 12];
    loop {
        (&ep).read_exact(&mut msg)?;
        match msg[8] {
            2 => break,
            0 => (),
            _ => return Err(denied()),
        }
    }
    std::thread::spawn(move || {
        while (&ep).read_exact(&mut msg).is_ok() {
            if matches!(msg[8], 1 | 3 | 4) {
                break;
            }
        }
        std::process::exit(0)
    });
    ipc.set_read_timeout(Some(std::time::Duration::from_secs(100)))?;
    // ADB announces each payload length. A host reading exactly that many
    // bytes would consume a trailing zero packet as the next header.
    // Also clear the initial IN setting on earlier native profiles.
    zlp(&link.output, false)?;
    let peer = link.auth(&ipc, &keys)?;
    let home = isolation::workspace(&home, &peer)?;
    link.input = pollable_input(link.input)?;
    let mut reverse = reverse::Reverse::default();
    loop {
        if reverse.ready(&mut link)? {
            continue;
        }
        let p = packet(&mut link.input)?;
        if p.cmd == *b"CLSE"
            || (p.cmd == *b"WRTE" && link.local != 0 && p.a == link.remote && p.b == link.local)
        {
            continue;
        }
        check(p.cmd == *b"OPEN" && p.a != 0 && p.b == 0 && p.data.len() <= 4096)?;
        let service = std::str::from_utf8(&p.data)
            .map_err(|_| denied())?
            .trim_end_matches('\0');
        let modern = shell_v2::parse(service);
        let shell = service
            .strip_prefix("shell:")
            .or_else(|| service.strip_prefix("exec:"));
        let tcp = service.strip_prefix("tcp:").and_then(|s| port(s).ok());
        let tunnel = service.strip_prefix("reverse:");
        let reboot = match service {
            "reboot:" => Some(b'N'),
            "reboot:recovery" => Some(b'R'),
            "reboot:bootloader" => Some(b'B'),
            _ => None,
        };
        if modern.is_none()
            && shell.is_none()
            && tcp.is_none()
            && service != "sync:"
            && tunnel.is_none()
            && reboot.is_none()
        {
            link.send(b"CLSE", 0, p.a, &[])?;
            continue;
        }
        link.remote = p.a;
        link.local = link.local.checked_add(1).ok_or_else(denied)?;
        link.closed = false;
        link.buffer.clear();
        link.reply(b"OKAY", &[])?;
        let result = if let Some(cmd) = tunnel {
            link.write(&reverse.command(cmd))
        } else if let Some(kind) = reboot {
            ipc.send(&[b'!', kind])?;
            link.write(b"Confirm restart on the tablet.\n")
        } else if let Some(spec) = modern {
            shell_v2::run(&mut link, &home, spec, true)
        } else if let Some(command) = shell {
            link.shell(&home, command)
        } else if let Some(port) = tcp {
            let Ok(stream) = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
            else {
                link.reply(b"CLSE", &[])?;
                continue;
            };
            link.relay(stream.try_clone()?, stream)
        } else {
            link.sync(&home)
        };
        if result.is_err() && !link.closed && service == "sync:" {
            link.event(
                b"FAIL",
                b"Use /sdcard/new-file (1 GiB maximum, no overwrite)",
            )?
        }
        link.reply(b"CLSE", &[])?;
    }
}

#[cfg(test)]
mod rx_tests {
    use super::*;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;
    fn file(s: UnixStream) -> File {
        File::from(OwnedFd::from(s))
    }
    #[test]
    fn complete_packets_only() {
        let (mut host, source) = UnixStream::pair().unwrap();
        let mut rx = pollable_input(source).unwrap();
        let frame = wire(*b"WRTE", 7, 4, b"test").unwrap();
        host.write_all(&frame[..24]).unwrap();
        let mut wait = libc::pollfd {
            fd: rx.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        assert_eq!(unsafe { libc::poll(&mut wait, 1, 40) }, 0);
        host.write_all(&frame[24..]).unwrap();
        assert_eq!(unsafe { libc::poll(&mut wait, 1, 2000) }, 1);
        assert_eq!(packet(&mut rx).unwrap().data, b"test");
        let mut bad = frame[..24].to_vec();
        bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        host.write_all(&bad).unwrap();
        assert_eq!(unsafe { libc::poll(&mut wait, 1, 2000) }, 1);
        assert!(packet(&mut rx).is_err());
    }
    #[test]
    fn aligned_packet_with_optional_zlp() {
        for len in [64, 512, 1024, 4096] {
            for zlp in [false, true] {
                let (host, source) = UnixDatagram::pair().unwrap();
                let mut rx = pollable_input(File::from(OwnedFd::from(source))).unwrap();
                let payload = vec![7; len];
                let frame = wire(*b"WRTE", 1, 2, &payload).unwrap();
                host.send(&frame[..24]).unwrap();
                host.send(&frame[24..]).unwrap();
                if zlp {
                    host.send(&[]).unwrap();
                }
                host.send(&wire(*b"CLSE", 1, 2, &[]).unwrap()).unwrap();
                host.send(&[]).unwrap();
                assert_eq!(packet(&mut rx).unwrap().data, payload);
                assert_eq!(packet(&mut rx).unwrap().cmd, *b"CLSE");
                assert!(packet(&mut rx).is_err());
            }
        }
    }
    #[test]
    fn rejects_unaligned_repeated_and_mid_header_zlps() {
        for (len, header_bytes, zeroes) in [(63, 0, 1), (65, 0, 1), (64, 0, 2), (512, 12, 1)] {
            let (host, source) = UnixDatagram::pair().unwrap();
            source
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let payload = vec![3; len];
            let frame = wire(*b"WRTE", 1, 2, &payload).unwrap();
            let close = wire(*b"CLSE", 1, 2, &[]).unwrap();
            host.send(&frame[..24]).unwrap();
            host.send(&frame[24..]).unwrap();
            if header_bytes != 0 {
                host.send(&close[..header_bytes]).unwrap();
            }
            for _ in 0..zeroes {
                host.send(&[]).unwrap();
            }
            host.send(&close[header_bytes..]).unwrap();
            host.send(&[]).unwrap();
            let mut rx = pollable_input(File::from(OwnedFd::from(source))).unwrap();
            assert_eq!(packet(&mut rx).unwrap().data, payload);
            assert_eq!(rx.read(&mut [0; 24]).unwrap(), 0);
        }
    }
    #[test]
    fn shell_returns_without_stdin() {
        let (mut host, endpoint) = UnixStream::pair().unwrap();
        host.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let mut link = Link {
            input: pollable_input(endpoint.try_clone().unwrap()).unwrap(),
            output: file(endpoint),
            local: 1,
            remote: 2,
            closed: false,
            buffer: vec![],
        };
        let child = std::thread::spawn(move || shell_v2::test_uname(&mut link));
        let response = packet(&mut host).unwrap();
        assert_eq!(response.cmd, *b"WRTE");
        assert_eq!(
            response.data,
            std::fs::read("/proc/sys/kernel/osrelease").unwrap()
        );
        host.write_all(&wire(*b"OKAY", 2, 1, &[]).unwrap()).unwrap();
        for _ in 0..200 {
            if child.is_finished() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(child.is_finished());
        child.join().unwrap().unwrap();
    }
}
