// SPDX-License-Identifier: MIT
// Guarded kernel challenge and token endpoints from the retained Uke helper.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use super::protocol::{self, require, Request, Secret};
use super::runtime;

fn sysfs(file: &File) -> bool {
    let mut format = MaybeUninit::<libc::statfs>::uninit();
    (unsafe { libc::fstatfs(file.as_raw_fd(), format.as_mut_ptr()) }) == 0
        && unsafe { format.assume_init() }.f_type == libc::SYSFS_MAGIC
}

fn read_kernel<'a>(file: &mut File, bytes: &'a mut Secret<256>) -> io::Result<&'a [u8]> {
    require(sysfs(file), "Kernel-owned sysfs descriptor required")?;
    require(file.seek(SeekFrom::Start(0)).is_ok_and(|offset| offset == 0), "Cannot reset kernel attribute read")?;
    loop {
        match file.read(&mut bytes.0) {
            Ok(length) if (1..bytes.0.len()).contains(&length) => return Ok(&bytes.0[..length]),
            Err(error) if error.raw_os_error() == Some(libc::ENODATA) => return Ok(&[]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted && !runtime::stopped() => continue,
            _ => return Err(io::Error::other("Cannot read bounded kernel attribute")),
        }
    }
}

fn property<'a>(path: &Path, bytes: &'a mut Secret<256>) -> io::Result<&'a [u8]> {
    let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    read_kernel(&mut file, bytes)
}

fn compatible(bytes: &[u8], expected: &[u8]) -> io::Result<bool> {
    for token in bytes.split_inclusive(|byte| *byte == 0) {
        let value = token.strip_suffix(&[0]).ok_or_else(|| io::Error::other("Unterminated board property"))?;
        if value == expected { return Ok(true); }
    }
    Ok(false)
}

pub(super) fn board() -> io::Result<()> {
    let mut bytes = Secret::default();
    let identity = property(Path::new("/sys/firmware/devicetree/base/compatible"), &mut bytes)?;
    require(compatible(identity, b"xiaomi,uke")? && compatible(identity, b"qcom,sm7675")?, "Exact Uke/SM7675 identity required")
}

fn discover() -> io::Result<PathBuf> {
    let sysfs = Path::new("/sys");
    let expected = sysfs.join("firmware/devicetree/base/soc/qcom,qupv3_0_geni_se@ac0000/i2c@a8c000/nanosic@4c");
    let mut found = None;
    for entry in fs::read_dir(sysfs.join("bus/i2c/devices"))? {
        let path = entry?.path();
        if !path.join("of_node").canonicalize().is_ok_and(|node| node == expected)
            || !path.join("driver").canonicalize().is_ok_and(|driver| driver.file_name().is_some_and(|name| name == "hid-nanosic-uke"))
        { continue; }
        let mut buffer = Secret::default();
        let names = property(&path.join("of_node/compatible"), &mut buffer)?;
        require(compatible(names, b"xiaomi,uke-wn8030")?, "Unexpected pogo compatible")?;
        require(found.is_none(), "Multiple pogo authentication bridges are not admitted")?;
        found = Some(path.canonicalize()?);
    }
    found.ok_or_else(|| io::Error::other("No qualified Uke pogo kernel authentication bridge is bound"))
}

fn attribute(directory: &File, name: &std::ffi::CStr, flags: libc::c_int) -> io::Result<File> {
    let fd = unsafe { libc::openat(directory.as_raw_fd(), name.as_ptr(), flags | libc::O_CLOEXEC | libc::O_NOFOLLOW) };
    if fd < 0 { return Err(io::Error::last_os_error()); }
    Ok(unsafe { File::from_raw_fd(fd) })
}

pub(super) struct Bridge { directory: File, request: File }

impl Bridge {
    pub(super) fn open() -> io::Result<Self> {
        let directory = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(discover()?)?;
        let request = attribute(&directory, c"auth_request", libc::O_RDONLY)?;
        Ok(Self { directory, request })
    }

    pub(super) fn wait(&self, stop: RawFd) -> io::Result<()> {
        runtime::wait(self.request.as_raw_fd(), stop)
    }
}

impl protocol::Bridge for Bridge {
    fn current(&mut self) -> io::Result<Option<Request>> {
        let mut buffer = Secret::default();
        let data = read_kernel(&mut self.request, &mut buffer)?;
        if data.is_empty() { return Ok(None); }
        Request::parse(data).map(Some)
    }

    fn submit(&mut self, epoch: u32, token: &Secret<16>) -> io::Result<bool> {
        let mut file = attribute(&self.directory, c"auth_token", libc::O_WRONLY)?;
        require(sysfs(&file), "Kernel-owned token attribute required")?;
        let mut buffer = Secret::<48>::default();
        let mut header = &mut buffer.0[..11];
        write!(&mut header, "{epoch} ").map_err(|_| io::Error::other("Invalid authentication epoch encoding"))?;
        let start = 11 - header.len();
        let digits = b"0123456789abcdef";
        for (&byte, encoded) in token.0.iter().zip(buffer.0[start..start + 32].chunks_exact_mut(2)) {
            encoded[0] = digits[usize::from(byte >> 4)];
            encoded[1] = digits[usize::from(byte & 15)];
        }
        buffer.0[start + 32] = b'\n';
        let data = &buffer.0[..start + 33];
        loop {
            match file.write(data) {
                Ok(length) if length == data.len() => return Ok(true),
                Err(error) if error.raw_os_error() == Some(libc::ESTALE) => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::Interrupted && !runtime::stopped() => continue,
                _ => return Err(io::Error::other("Kernel refused the current authentication token")),
            }
        }
    }
}
