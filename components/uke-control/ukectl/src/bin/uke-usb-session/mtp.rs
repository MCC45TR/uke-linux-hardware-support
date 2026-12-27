// SPDX-License-Identifier: MIT
// Single initiator, one storage, no host-supplied paths. PTP/MTP over FunctionFS.
#[cfg(test)]
use std::fs;
use std::{
    ffi::{CStr, CString},
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
const STORE: u32 = 0x10001;
const OPS: [u16; 12] = [
    0x1001, 0x1002, 0x1003, 0x1004, 0x1005, 0x1006, 0x1007, 0x1008, 0x1009, 0x100b, 0x100c, 0x100d,
];
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn le(b: &[u8], off: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        b.get(off..off + 4).ok_or_else(invalid)?.try_into().unwrap(),
    ))
}
fn word(v: &mut Vec<u8>, n: u16) {
    v.extend(n.to_le_bytes())
}
fn dword(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_le_bytes())
}
fn string(v: &mut Vec<u8>, s: &str) {
    if s.is_empty() {
        v.push(0);
        return;
    }
    let n = s.encode_utf16().count();
    v.push((n + 1) as u8);
    for c in s.encode_utf16() {
        word(v, c)
    }
    word(v, 0);
}
fn filename(b: &[u8]) -> io::Result<String> {
    let n = *b.first().ok_or_else(invalid)? as usize;
    if n < 2 || b.get(2 * n - 1..=2 * n) != Some(&[0, 0]) {
        return Err(invalid());
    }
    let name = String::from_utf16(
        &b[1..2 * n - 1]
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| invalid())?;
    if !valid_name(&name) {
        return Err(invalid());
    }
    Ok(name)
}
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && s.len() <= 254
        && !s.contains(['/', '\\', '\0'])
        && !s.chars().any(char::is_control)
}
fn header(len: u32, kind: u16, op: u16, tx: u32) -> Vec<u8> {
    let mut v = vec![];
    dword(&mut v, len);
    word(&mut v, kind);
    word(&mut v, op);
    dword(&mut v, tx);
    v
}
pub(super) fn descriptors() -> Vec<u8> {
    let mut d = vec![];
    for n in [3, 132, 7, 4, 4, 7] {
        dword(&mut d, n)
    }
    for size in [64, 512, 1024] {
        d.extend([9, 4, 0, 0, 3, 6, 1, 1, 1]);
        for addr in [0x81, 0x02] {
            d.extend([7, 5, addr, 2]);
            word(&mut d, size);
            d.push(0);
            if size == 1024 {
                d.extend([6, 48, 15, 0, 0, 0]);
            }
        }
        d.extend([7, 5, 0x83, 3, 28, 0, 6]);
        if size == 1024 {
            d.extend([6, 48, 0, 0, 28, 0]);
        }
    }
    d
}
struct Tree {
    root: PathBuf,
    objects: Vec<(u32, PathBuf)>,
    ids: std::collections::HashMap<PathBuf, u32>,
}
fn mount_id(file: &File) -> io::Result<u64> {
    let mut stat = unsafe { std::mem::zeroed::<libc::statx>() };
    if unsafe {
        libc::statx(
            file.as_raw_fd(),
            c"".as_ptr(),
            libc::AT_EMPTY_PATH | libc::AT_SYMLINK_NOFOLLOW,
            libc::STATX_MNT_ID,
            &mut stat,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    if stat.stx_mask & libc::STATX_MNT_ID == 0 {
        return Err(invalid());
    }
    Ok(stat.stx_mnt_id)
}
struct Listing(*mut libc::DIR);
impl Drop for Listing {
    fn drop(&mut self) {
        unsafe {
            libc::closedir(self.0);
        }
    }
}
impl Tree {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            objects: vec![],
            ids: Default::default(),
        }
    }
    fn clear(&mut self) {
        self.objects.clear();
        self.ids.clear();
    }
    fn add(&mut self, parent: u32, path: PathBuf) -> io::Result<u32> {
        if let Some(id) = self.ids.get(&path) {
            return Ok(*id);
        }
        if self.objects.len() >= 50000 {
            return Err(invalid());
        }
        let id = self.objects.len() as u32 + 1;
        self.ids.insert(path.clone(), id);
        self.objects.push((parent, path));
        Ok(id)
    }
    // The worker is already chrooted and unprivileged. Resolve each fresh
    // lookup under its root, including stale handles and both upload phases.
    fn open(&self, path: &Path, flags: i32) -> io::Result<File> {
        let rel = path.strip_prefix(&self.root).map_err(|_| invalid())?;
        let rel = if rel.as_os_str().is_empty() {
            "."
        } else {
            let rel = rel.to_str().ok_or_else(invalid)?;
            if !rel.split('/').all(valid_name) {
                return Err(invalid());
            }
            rel
        };
        // RestrictSUIDSGID can deny openat2 even for a read-only directory.
        // Walk from the pinned share, one validated name at a time. Never
        // follow symlinks, and reject bind mounts even on the same filesystem.
        let mut dir = File::open(&self.root)?;
        let mount = mount_id(&dir)?;
        let mut parts = rel.split('/').peekable();
        let file = loop {
            let name = CString::new(parts.next().ok_or_else(invalid)?).map_err(|_| invalid())?;
            let last = parts.peek().is_none();
            let access = if last {
                flags
            } else {
                libc::O_PATH | libc::O_DIRECTORY
            };
            let fd = unsafe {
                libc::openat(
                    dir.as_raw_fd(),
                    name.as_ptr(),
                    access | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                    0o600 as libc::mode_t,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            let part = unsafe { File::from_raw_fd(fd) };
            if mount_id(&part)? != mount {
                return Err(invalid());
            }
            if last {
                break part;
            }
            if part.metadata()?.uid() != unsafe { libc::geteuid() } {
                return Err(invalid());
            }
            dir = part;
        };
        let m = file.metadata()?;
        if m.uid() != unsafe { libc::geteuid() } || !(m.is_dir() || (m.is_file() && m.nlink() == 1))
        {
            return Err(invalid());
        }
        Ok(file)
    }
    fn parent(&self, p: &Path) -> io::Result<(File, CString)> {
        let name = p
            .file_name()
            .and_then(|v| v.to_str())
            .filter(|v| valid_name(v))
            .ok_or_else(invalid)?;
        let dir = self.open(
            p.parent().ok_or_else(invalid)?,
            libc::O_DIRECTORY | libc::O_PATH,
        )?;
        Ok((dir, CString::new(name).map_err(|_| invalid())?))
    }
    fn remove(&self, p: &Path, dir: bool) -> io::Result<()> {
        let (base, name) = self.parent(p)?;
        if unsafe {
            libc::unlinkat(
                base.as_raw_fd(),
                name.as_ptr(),
                if dir { libc::AT_REMOVEDIR } else { 0 },
            )
        } != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn mkdir(&self, p: &Path) -> io::Result<()> {
        let (base, name) = self.parent(p)?;
        if unsafe { libc::mkdirat(base.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    fn object(&self, id: u32) -> io::Result<(u32, PathBuf)> {
        let (parent, p) = self
            .objects
            .get(id.wrapping_sub(1) as usize)
            .ok_or_else(invalid)?;
        self.open(p, libc::O_PATH)?;
        Ok((*parent, p.clone()))
    }
    fn directory(&self, id: u32) -> io::Result<PathBuf> {
        if id == 0 || id == u32::MAX {
            return Ok(self.root.clone());
        }
        let p = self.object(id)?.1;
        self.open(&p, libc::O_PATH | libc::O_DIRECTORY)?;
        Ok(p)
    }
    fn list(&mut self, parent: u32, photos: bool) -> io::Result<Vec<u32>> {
        let mut result = vec![];
        let dir = self.directory(parent)?;
        let handle = self.open(&dir, libc::O_RDONLY | libc::O_DIRECTORY)?;
        let stream = unsafe { libc::fdopendir(handle.as_raw_fd()) };
        if stream.is_null() {
            return Err(io::Error::last_os_error());
        }
        std::mem::forget(handle); // fdopendir owns the descriptor.
        let listing = Listing(stream);
        loop {
            let item = unsafe { libc::readdir(listing.0) };
            if item.is_null() {
                break;
            }
            let Ok(name) = unsafe { CStr::from_ptr((*item).d_name.as_ptr()) }.to_str() else {
                continue;
            };
            if !valid_name(name) {
                continue;
            }
            let path = dir.join(name);
            let Ok(file) = self.open(&path, libc::O_PATH) else {
                continue;
            };
            if photos && !file.metadata()?.is_dir() && media_format(&path).is_none() {
                continue;
            }
            result.push(self.add(if parent == u32::MAX { 0 } else { parent }, path)?);
        }
        Ok(result)
    }
}
fn send_data(out: &mut File, buf: &[u8], last: bool) -> io::Result<()> {
    if !last || buf.len() % 64 != 0 {
        return out.write_all(buf);
    }
    super::adb::zlp(out, true)?;
    let sent = out.write_all(buf);
    super::adb::zlp(out, false)?;
    sent
}
fn receive(
    input: &mut impl Read,
    op: u16,
    tx: u32,
    max: u32,
    writer: &mut impl Write,
) -> io::Result<u32> {
    let mut buf = vec![0u8; 256 * 1024];
    let n = input.read(&mut buf)?;
    if n < 12 {
        return Err(invalid());
    }
    let len = le(&buf, 0)?;
    if len < n as u32 || len - 12 > max || buf[..12] != header(len, 2, op, tx) {
        return Err(invalid());
    }
    writer.write_all(&buf[12..n])?;
    let mut left = len - n as u32;
    while left > 0 {
        let n = input.read(&mut buf)?;
        if n == 0 || n > left as usize {
            return Err(invalid());
        }
        writer.write_all(&buf[..n])?;
        left -= n as u32;
    }
    Ok(len - 12)
}
fn capacity(n: i32) -> u64 {
    let mut v = unsafe { std::mem::zeroed::<libc::statvfs>() };
    if unsafe { libc::statvfs(c"/".as_ptr(), &mut v) } != 0 {
        return 0;
    }
    if n == 0 {
        v.f_blocks.saturating_mul(v.f_frsize)
    } else {
        v.f_bavail
            .saturating_mul(v.f_frsize)
            .saturating_sub(2 << 30)
    }
}
// PTP clients such as libgphoto2 reject Undefined objects with no thumbnail.
// Use the generic image code for formats without a dedicated PTP code.
const FORMATS: &[u16] = &[0x3000, 0x3001, 0x3800, 0x3801, 0x380b, 0xb982];
fn media_format(path: &Path) -> Option<u16> {
    let extension = path.extension()?.to_str()?;
    [
        ("jpg", 0x3801),
        ("jpeg", 0x3801),
        ("png", 0x380b),
        ("mp4", 0xb982),
        ("webp", 0x3800),
        ("heic", 0x3800),
    ]
    .into_iter()
    .find_map(|(name, format)| extension.eq_ignore_ascii_case(name).then_some(format))
}
fn timestamp(seconds: i64) -> String {
    let mut tm = unsafe { std::mem::zeroed::<libc::tm>() };
    if unsafe { libc::gmtime_r(&seconds, &mut tm) }.is_null() {
        return String::new();
    }
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}
fn serve(
    model: &str,
    mut input: File,
    mut out: File,
    mut tree: Tree,
    readonly: bool,
) -> io::Result<()> {
    let mut session = false;
    let mut pending = None;
    loop {
        let mut command = [0u8; 1024];
        let mut n = input.read(&mut command)?;
        // An aligned host upload may have ended with a separate ZLP.
        if n == 0 {
            n = input.read(&mut command)?;
        }
        let c = &command[..n];
        if !(12..=32).contains(&n) || n % 4 != 0 || le(c, 0)? != n as u32 || c[4..6] != [1, 0] {
            return Err(invalid());
        }
        let op = u16::from_le_bytes([c[6], c[7]]);
        let tx = le(c, 8)?;
        let param = |i: usize| le(c, 12 + 4 * i);
        let mut data = vec![];
        let mut params = vec![];
        let mut code = 0x2001;
        if !session && op != 0x1001 && op != 0x1002 {
            code = 0x2003
        } else {
            match op {
                0x100b..=0x100d if readonly => code = 0x200e,
                0x1008 | 0x1009 | 0x100b if tree.object(param(0)?).is_err() => code = 0x2009,
                0x1001 => {
                    word(&mut data, 100);
                    dword(&mut data, if readonly { 0 } else { 6 });
                    word(&mut data, 100);
                    string(&mut data, if readonly { "" } else { "microsoft.com: 1.0;" });
                    word(&mut data, 0);
                    let ops = if readonly { &OPS[..9] } else { &OPS[..] };
                    dword(&mut data, ops.len() as u32);
                    for &i in ops {
                        word(&mut data, i)
                    }
                    for n in [0, 0, 0, FORMATS.len() as u32] {
                        dword(&mut data, n)
                    }
                    for &format in FORMATS {
                        word(&mut data, format);
                    }
                    for s in ["Xiaomi", model, env!("CARGO_PKG_VERSION"), "00000001"] {
                        string(&mut data, s)
                    }
                }
                0x1002 => {
                    session = true;
                    pending = None;
                    tree.clear();
                }
                0x1003 => {
                    session = false;
                    pending = None;
                    tree.clear();
                }
                0x1004 => {
                    dword(&mut data, 1);
                    dword(&mut data, STORE)
                }
                0x1005 => {
                    for n in [3, 2, readonly as u16] {
                        word(&mut data, n)
                    }
                    for n in [0, 1] {
                        data.extend(capacity(n).to_le_bytes())
                    }
                    dword(&mut data, u32::MAX);
                    string(&mut data, "Home");
                    string(&mut data, model);
                }
                0x1006 | 0x1007 => {
                    let Ok(list) = tree.list(param(2).unwrap_or(u32::MAX), readonly) else {
                        out.write_all(&header(12, 3, 0x2009, tx))?;
                        continue;
                    };
                    if op == 0x1006 {
                        dword(&mut params, list.len() as u32)
                    } else {
                        dword(&mut data, list.len() as u32);
                        for id in list {
                            dword(&mut data, id)
                        }
                    }
                }
                0x1008 => {
                    let (parent, p) = tree.object(param(0)?)?;
                    let meta = tree.open(&p, libc::O_PATH)?.metadata()?;
                    let dir = meta.is_dir();
                    dword(&mut data, STORE);
                    word(
                        &mut data,
                        if dir {
                            0x3001
                        } else {
                            media_format(&p).unwrap_or(0x3000)
                        },
                    );
                    word(&mut data, 0);
                    dword(
                        &mut data,
                        if dir {
                            0
                        } else {
                            meta.len().min(u32::MAX as u64) as u32
                        },
                    );
                    data.resize(38, 0);
                    dword(&mut data, parent);
                    word(&mut data, dir as u16);
                    data.resize(52, 0);
                    string(
                        &mut data,
                        p.file_name().unwrap().to_str().ok_or_else(invalid)?,
                    );
                    data.push(0);
                    string(&mut data, &timestamp(meta.mtime()));
                    data.push(0);
                }
                0x1009 => {
                    let (_, p) = tree.object(param(0)?)?;
                    let mut f = tree.open(&p, libc::O_RDONLY | libc::O_NONBLOCK)?;
                    let meta = f.metadata()?;
                    let size = meta.len();
                    if !meta.is_file() || size > u32::MAX as u64 - 12 {
                        return Err(invalid());
                    }
                    // Keep intermediate transfers packet aligned at every bus speed.
                    let mut packet = header(size as u32 + 12, 2, op, tx);
                    packet.resize(256 * 1024, 0);
                    let mut left = size;
                    let mut offset = 12;
                    loop {
                        let n = left.min((packet.len() - offset) as u64) as usize;
                        f.read_exact(&mut packet[offset..offset + n])?;
                        send_data(&mut out, &packet[..offset + n], left == n as u64)?;
                        left -= n as u64;
                        if left == 0 {
                            break;
                        }
                        offset = 0;
                    }
                }
                0x100b => {
                    let (_, p) = tree.object(param(0)?)?;
                    tree.remove(&p, tree.open(&p, libc::O_PATH)?.metadata()?.is_dir())?;
                }
                0x100c => {
                    let mut info = vec![];
                    receive(&mut input, op, tx, 4096, &mut info)?;
                    let parent = param(1)?;
                    let folder = tree.directory(parent)?;
                    pending = None;
                    let Ok(name) = filename(info.get(52..).ok_or_else(invalid)?) else {
                        out.write_all(&header(12, 3, 0x200f, tx))?;
                        continue;
                    };
                    let p = folder.join(name);
                    if tree.open(&p, libc::O_PATH).is_ok() {
                        out.write_all(&header(12, 3, 0x200f, tx))?;
                        continue;
                    }
                    let id = tree.add(if parent == u32::MAX { 0 } else { parent }, p.clone())?;
                    let len = le(&info, 8)?;
                    if info[4..6] == [1, 0x30] {
                        tree.mkdir(&p)?
                    } else if u64::from(len) + 1_073_741_824 < capacity(1) {
                        pending = Some((p, len))
                    } else {
                        return Err(invalid());
                    }
                    for v in [STORE, parent, id] {
                        dword(&mut params, v)
                    }
                }
                0x100d => {
                    let (p, len) = pending.take().ok_or_else(invalid)?;
                    if len as u64 > capacity(1) {
                        return Err(invalid());
                    }
                    let mut f = tree.open(&p, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)?;
                    if receive(&mut input, op, tx, len, &mut f).ok() != Some(len)
                        || f.sync_all().is_err()
                    {
                        tree.remove(&p, false)?;
                        return Err(invalid());
                    }
                }
                _ => code = 0x2005,
            }
        }
        if !data.is_empty() {
            let mut v = header(data.len() as u32 + 12, 2, op, tx);
            v.extend(data);
            send_data(&mut out, &v, true)?
        }
        let mut v = header(params.len() as u32 + 12, 3, code, tx);
        v.extend(params);
        out.write_all(&v)?;
    }
}
pub(super) fn worker(
    mut ep: File,
    input: File,
    out: File,
    readonly: bool,
    model: &str,
) -> io::Result<()> {
    let root = Path::new("/");
    loop {
        let mut msg = [0u8; 12];
        ep.read_exact(&mut msg)?;
        if msg[8] == 2 {
            break;
        }
        if msg[8] == 1 || msg[8] == 3 {
            return Err(invalid());
        }
    }
    std::thread::spawn(move || {
        let mut msg = [0u8; 12];
        while ep.read_exact(&mut msg).is_ok() {
            match msg[8] {
                1 | 3 => break,
                4 if msg[1] == 0x67 => {
                    if ep.write_all(&[4, 0, 1, 32]).is_err() {
                        break;
                    }
                }
                4 => break,
                _ => (),
            }
        }
        std::process::exit(0)
    });
    serve(model, input, out, Tree::new(root.into()), readonly)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_filter() {
        for (name, expected) in [
            ("IMG.JPG", 0x3801),
            ("IMG.jpeg", 0x3801),
            ("sample.mp4", 0xb982),
            ("doc.png", 0x380b),
            ("IMG.HEIC", 0x3800),
            ("doc.webp", 0x3800),
        ] {
            assert_eq!(media_format(Path::new(name)), Some(expected));
            assert!(FORMATS.contains(&expected));
        }
        for name in ["private.txt", "image.jpg.exe", "archive", "ssh.key"] {
            assert_eq!(media_format(Path::new(name)), None)
        }
    }
    #[test]
    fn confinement() {
        let dir = std::env::temp_dir().join(format!("uke-mtp-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut tree = Tree::new(dir.clone());
        fs::write(dir.join("normal"), b"sample").unwrap();
        std::os::unix::fs::symlink("/etc", dir.join("linked")).unwrap();
        fs::write(dir.join("hard"), b"hard").unwrap();
        fs::hard_link(dir.join("hard"), dir.join("alias")).unwrap();
        assert_eq!(tree.list(0, false).unwrap().len(), 1);
        assert!(tree.object(0).is_err());
        fs::remove_file(dir.join("normal")).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", dir.join("normal")).unwrap();
        assert!(tree.object(1).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn visible_home_only() {
        let root = std::env::temp_dir().join(format!("uke-home-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        for name in [".ssh", ".config", "İndirilenler", "Pictures"] {
            fs::create_dir(root.join(name)).unwrap();
        }
        fs::write(root.join(".bashrc"), "private").unwrap();
        fs::write(root.join("note.txt"), "visible").unwrap();
        fs::write(root.join("İndirilenler/sample.jpg"), b"visible").unwrap();
        fs::write(root.join("İndirilenler/.key"), b"hidden").unwrap();
        let mut tree = Tree::new(root.clone());
        assert_eq!(tree.list(u32::MAX, false).unwrap().len(), 3);
        let id = tree.ids[&root.join("İndirilenler")];
        let files = tree.list(id, false).unwrap();
        assert_eq!(files.len(), 1);
        assert!(tree.open(&root.join(".ssh"), libc::O_PATH).is_err());
        assert!(tree.open(&root.join(".bashrc"), libc::O_PATH).is_err());
        fs::rename(root.join("İndirilenler"), root.join(".moved")).unwrap();
        std::os::unix::fs::symlink(root.join(".moved"), root.join("İndirilenler")).unwrap();
        assert!(tree.object(files[0]).is_err());
        assert!(tree
            .open(
                &root.join("İndirilenler/file"),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL
            )
            .is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn component_lookup() {
        let root = std::env::temp_dir().join(format!("uke-dir-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut tree = Tree::new(root.clone());
        let dir = root.join("Documents");
        tree.mkdir(&dir).unwrap();
        let p = dir.join("file");
        tree.open(&p, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL)
            .unwrap()
            .write_all(b"ok")
            .unwrap();
        assert_eq!(tree.list(u32::MAX, false).unwrap().len(), 1);
        assert_eq!(tree.list(1, false).unwrap().len(), 1);
        assert_eq!(
            tree.open(&p, libc::O_RDONLY)
                .unwrap()
                .metadata()
                .unwrap()
                .len(),
            2
        );
        std::os::unix::fs::symlink(&p, dir.join("alias")).unwrap();
        assert!(tree.open(&dir.join("alias"), libc::O_PATH).is_err());
        assert!(tree
            .open(&dir.join("../Documents/file"), libc::O_RDONLY)
            .is_err());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn frames() {
        assert_eq!(descriptors().len(), 132);
        assert_eq!(&descriptors()[126..], &[6, 48, 0, 0, 28, 0]);
        for s in ["../etc", "..", "a/b", "a\\b", "/", ""] {
            let mut v = vec![];
            string(&mut v, s);
            assert!(filename(&v).is_err())
        }
        let mut b = header(15, 2, 0x100d, 1);
        b.extend(b"abc");
        let mut out = vec![];
        assert_eq!(
            receive(&mut b.as_slice(), 0x100d, 1, 3, &mut out).unwrap(),
            3
        );
        assert_eq!(&out, b"abc");
        assert!(receive(&mut b.as_slice(), 0x100d, 2, 3, &mut out).is_err());
    }
}

#[cfg(test)]
#[test]
fn round_trip() {
    use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
    use std::time::Duration;
    let dir = std::env::temp_dir().join(format!("uke-transfers-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let home = dir.clone();
    let (host, server) = UnixDatagram::pair().unwrap();
    host.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let f = File::from(OwnedFd::from(server));
    let thread = std::thread::spawn(move || {
        serve(
            "POCO Pad X1",
            f.try_clone().unwrap(),
            f,
            Tree::new(home),
            false,
        )
    });
    let send = |kind, op, tx, payload: &[u8]| {
        let mut pkt = header(12 + payload.len() as u32, kind, op, tx);
        pkt.extend(payload);
        host.send(&pkt).unwrap();
    };
    let read = || {
        let mut buf = [0; 512];
        let n = host.recv(&mut buf).unwrap();
        buf[..n].to_vec()
    };
    send(1, 0x1002, 0, &1u32.to_le_bytes());
    assert_eq!(read(), header(12, 3, 0x2001, 0));
    send(1, 0x1005, 10, &STORE.to_le_bytes());
    let storage = read();
    let mut description = Vec::new();
    string(&mut description, "Home");
    assert_eq!(
        storage.get(38..38 + description.len()),
        Some(description.as_slice())
    );
    assert_eq!(read(), header(12, 3, 0x2001, 10));
    let mut args = vec![];
    dword(&mut args, STORE);
    dword(&mut args, u32::MAX);
    let mut info = vec![0u8; 52];
    info[8] = 5;
    string(&mut info, "sample.PnG");
    send(1, 0x100c, 1, &args);
    send(2, 0x100c, 1, &info);
    let reply = read();
    assert_eq!(le(&reply, 20).unwrap(), 1);
    send(1, 0x100d, 2, &[]);
    send(2, 0x100d, 2, b"hello");
    assert_eq!(read(), header(12, 3, 0x2001, 2));
    assert_eq!(fs::read(dir.join("sample.PnG")).unwrap(), b"hello");
    send(1, 0x1008, 11, &1u32.to_le_bytes());
    let object = read();
    assert_eq!(&object[16..18], &0x380bu16.to_le_bytes());
    assert_eq!(read(), header(12, 3, 0x2001, 11));
    send(1, 0x1009, 3, &1u32.to_le_bytes());
    assert_eq!(&read()[12..], b"hello");
    assert_eq!(read(), header(12, 3, 0x2001, 3));
    send(1, 0x100b, 4, &1u32.to_le_bytes());
    assert_eq!(read(), header(12, 3, 0x2001, 4));
    host.send(b"x").unwrap();
    assert!(thread.join().unwrap().is_err());
    fs::remove_dir(dir).unwrap();
}

#[test]
fn readonly_denies_upload_and_deletion() {
    use std::os::{fd::OwnedFd, unix::net::UnixDatagram};
    let (host, server) = UnixDatagram::pair().unwrap();
    host.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let f = File::from(OwnedFd::from(server));
    let thread = std::thread::spawn(move || {
        serve(
            "Uke",
            f.try_clone().unwrap(),
            f,
            Tree::new("/".into()),
            true,
        )
    });
    for (op, code) in [
        (0x1002, 0x2001),
        (0x100b, 0x200e),
        (0x100c, 0x200e),
        (0x100d, 0x200e),
    ] {
        host.send(&header(12, 1, op, 1)).unwrap();
        let mut buf = [0; 64];
        let n = host.recv(&mut buf).unwrap();
        assert_eq!(&buf[..n], header(12, 3, code, 1));
    }
    host.send(b"x").unwrap();
    assert!(thread.join().unwrap().is_err());
}
