// SPDX-License-Identifier: MIT
//! Offscreen DMA-BUF diagnostic. No DRM master, display, input or lease changes.
use super::Result;
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

const PITCH: usize = 3200 * 4;
const LENGTH: usize = PITCH * 2136;

// linux/dma-heap.h, DMA_HEAP_IOCTL_ALLOC
#[repr(C)]
struct Allocation {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

fn allocate(heap: &File) -> io::Result<OwnedFd> {
    let mut data = Allocation {
        len: LENGTH as u64,
        fd: 0,
        fd_flags: (libc::O_CLOEXEC | libc::O_RDWR) as u32,
        heap_flags: 0,
    };
    // The system heap returns a fresh descriptor on success.
    let op = libc::_IOWR::<Allocation>(u32::from(b'H'), 0);
    if unsafe { libc::ioctl(heap.as_raw_fd(), op, &mut data) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(data.fd as i32) })
}

fn sync_read(fd: &OwnedFd, end: bool) -> io::Result<()> {
    // linux/dma-buf.h, DMA_BUF_IOCTL_SYNC, READ | START/END.
    let flags: u64 = 1 | (u64::from(end) << 2);
    let op = libc::_IOW::<u64>(u32::from(b'b'), 0);
    loop {
        if unsafe { libc::ioctl(fd.as_raw_fd(), op, &flags) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if !matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) {
            return Err(error);
        }
    }
}

fn check(fd: &OwnedFd, expected: u32) -> Result<()> {
    sync_read(fd, false)?;
    // These two fixed offsets are aligned, within the private allocation and
    // read only when rendering has finished and the EGL targets are gone.
    let samples = unsafe {
        let map = libc::mmap(std::ptr::null_mut(), LENGTH, libc::PROT_READ,
            libc::MAP_SHARED, fd.as_raw_fd(), 0);
        if map == libc::MAP_FAILED {
            Err(io::Error::last_os_error())
        } else {
            let pixel = |row: usize| map.cast::<u32>().add(row * (PITCH / 4) + 1600)
                .read_volatile() & 0x00ff_ffff;
            let pair = (pixel(200), pixel(1935));
            libc::munmap(map, LENGTH);
            Ok(pair)
        }
    };
    sync_read(fd, true)?;
    let (top, bottom) = samples?;
    if top != expected || bottom != 0x0000ff {
        return Err(format!("expected {expected:06x}/0000ff, got {top:06x}/{bottom:06x}").into());
    }
    Ok(())
}

pub(crate) fn run(render: impl FnOnce(i32, i32, i32) -> bool) -> Result<()> {
    let heap = File::open("/dev/dma_heap/system")?;
    let a = allocate(&heap)?;
    let b = allocate(&heap)?;
    if !render(a.as_raw_fd(), b.as_raw_fd(), PITCH as i32) {
        return Err("Qt could not render to both DMA-BUF targets".into());
    }
    check(&a, 0xff0000)?;
    check(&b, 0x00ff00)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_rejects_non_heap_fds() {
        assert_eq!(size_of::<Allocation>(), 24);
        assert!(allocate(&File::open("/dev/null").unwrap()).is_err());
    }
}
