// SPDX-License-Identifier: MIT
//! Linux KMS. Only operate on a three-object lease received from KWin.
use super::Result;
use libc::{c_char, c_int, c_void};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;

#[repr(C)]
struct Resources {
    count_fbs: c_int,
    fbs: *const u32,
    count_crtcs: c_int,
    crtcs: *const u32,
    count_connectors: c_int,
    connectors: *const u32,
    count_encoders: c_int,
    encoders: *const u32,
    min_width: u32,
    max_width: u32,
    min_height: u32,
    max_height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Mode {
    clock: u32,
    hdisplay: u16,
    hsync_start: u16,
    hsync_end: u16,
    htotal: u16,
    hskew: u16,
    vdisplay: u16,
    vsync_start: u16,
    vsync_end: u16,
    vtotal: u16,
    vscan: u16,
    vrefresh: u32,
    flags: u32,
    mode_type: u32,
    name: [c_char; 32],
}

#[repr(C)]
struct Connector {
    id: u32,
    encoder_id: u32,
    connector_type: u32,
    connector_type_id: u32,
    connection: u32,
    mm_width: u32,
    mm_height: u32,
    subpixel: u32,
    count_modes: c_int,
    modes: *const Mode,
    count_props: c_int,
    props: *const u32,
    prop_values: *const u64,
    count_encoders: c_int,
    encoders: *const u32,
}

#[repr(C)]
struct Objects {
    count: u32,
    ids: [u32; 0],
}
#[link(name = "drm")]
unsafe extern "C" {
    fn drmModeGetLease(fd: i32) -> *mut Objects;
    fn drmModeGetResources(fd: i32) -> *mut Resources;
    fn drmModeFreeResources(res: *mut Resources);
    fn drmModeGetConnectorCurrent(fd: i32, id: u32) -> *mut Connector;
    fn drmModeFreeConnector(c: *mut Connector);
    fn drmModeCreateDumbBuffer(
        fd: i32,
        w: u32,
        h: u32,
        bpp: u32,
        flags: u32,
        handle: *mut u32,
        pitch: *mut u32,
        size: *mut u64,
    ) -> i32;
    fn drmPrimeHandleToFD(fd: i32, handle: u32, flags: u32, prime: *mut i32) -> i32;
    fn drmModeMapDumbBuffer(fd: i32, handle: u32, offset: *mut u64) -> i32;
    fn drmModeAddFB(
        fd: i32,
        w: u32,
        h: u32,
        depth: u8,
        bpp: u8,
        pitch: u32,
        handle: u32,
        fb: *mut u32,
    ) -> i32;
    fn drmModeSetCrtc(
        fd: i32,
        crtc: u32,
        fb: u32,
        x: u32,
        y: u32,
        connectors: *const u32,
        n: i32,
        mode: *const Mode,
    ) -> i32;
    fn drmModePageFlip(fd: i32, crtc: u32, fb: u32, flags: u32, data: *mut c_void) -> i32;
    fn drmFree(p: *mut c_void);
}

struct Buffer {
    handle: u32,
    addr: Option<NonNull<u8>>,
    len: usize,
    pitch: i32,
    fb: u32,
}
impl Drop for Buffer {
    fn drop(&mut self) {
        // The descriptor is private. Its last close releases FBs and GEM handles.
        if let Some(addr) = self.addr {
            unsafe { libc::munmap(addr.as_ptr().cast(), self.len) };
        }
    }
}
impl Buffer {
    fn new(fd: i32, w: u32, h: u32) -> Result<Self> {
        let (mut handle, mut pitch, mut size, mut fb) = (0, 0, 0, 0);
        // libdrm writes only to the typed output variables. Bound and validate
        // the kernel pitch and length before exposing a mapping to Qt.
        unsafe {
            if drmModeCreateDumbBuffer(fd, w, h, 32, 0, &mut handle, &mut pitch, &mut size) != 0
                || pitch < w * 4
                || pitch > 32768
                || size < u64::from(pitch) * u64::from(h)
                || size > 64 << 20
                || drmModeAddFB(fd, w, h, 24, 32, pitch, handle, &mut fb) != 0
            {
                return Err("cannot allocate scanout".into());
            }
            Ok(Self {
                handle,
                addr: None,
                pitch: pitch as i32,
                len: size as usize,
                fb,
            })
        }
    }
    fn export(&self, fd: i32) -> Option<(OwnedFd, i32)> {
        let mut prime = -1;
        let flags = (libc::O_CLOEXEC | libc::O_RDWR) as u32;
        // A successful PRIME export returns a newly owned dma-buf, never the
        // DRM lease. EGL takes its own reference during the import call.
        if unsafe { drmPrimeHandleToFD(fd, self.handle, flags, &mut prime) } != 0 || prime < 0 {
            return None;
        }
        Some((unsafe { OwnedFd::from_raw_fd(prime) }, self.pitch))
    }

    fn cpu_target(&mut self, fd: i32) -> Result<(*mut u8, i32)> {
        if let Some(addr) = self.addr {
            return Ok((addr.as_ptr(), self.pitch));
        }
        // Only the compatibility path ever maps a scanout buffer into the CPU.
        let mut offset = 0;
        unsafe {
            if drmModeMapDumbBuffer(fd, self.handle, &mut offset) != 0 {
                return Err("cannot map scanout".into());
            }
            let map = libc::mmap(
                std::ptr::null_mut(),
                self.len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                offset.try_into()?,
            );
            if map == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error().into());
            }
            let addr = NonNull::<u8>::new(map.cast()).ok_or("null mapping")?;
            self.addr = Some(addr);
            Ok((addr.as_ptr(), self.pitch))
        }
    }
}

pub(crate) struct Display {
    buffers: [Buffer; 2],
    fd: OwnedFd,
    crtc: u32,
    connector: u32,
    mode: Mode,
    preferred: Mode,
    presets: [Option<Mode>; 4],
    animation_mode: Option<Mode>,
    current: u32,
    next: usize,
    started: bool,
}

fn select(c: &Connector, modes: &[Mode]) -> Option<Mode> {
    if c.connector_type != 16 || c.connector_type_id != 1 || c.connection != 1 {
        return None;
    }
    modes
        .iter()
        .filter(|m| m.hdisplay == 3200 && m.vdisplay == 2136)
        .max_by_key(|m| m.mode_type & 8 != 0)
        .copied()
}

fn rate(m: &Mode) -> u32 {
    let pixels = u64::from(m.htotal) * u64::from(m.vtotal);
    if pixels == 0 || m.clock == 0 {
        m.vrefresh
    } else {
        ((u64::from(m.clock) * 1000 + pixels / 2) / pixels) as u32
    }
}

const RATES: [u32; 4] = [30, 48, 60, 90];

fn at_rate(base: &Mode, modes: &[Mode], hz: u32) -> Option<Mode> {
    modes
        .iter()
        .find(|m| {
            m.hdisplay == base.hdisplay
                && m.vdisplay == base.vdisplay
                && m.vscan <= 1
                && m.flags & 0x30 == 0
                && rate(m) == hz
        })
        .copied()
}

fn presets(base: &Mode, modes: &[Mode]) -> [Option<Mode>; 4] {
    RATES.map(|hz| at_rate(base, modes, hz))
}

fn requested_mode(modes: &[Option<Mode>; 4], hz: u32) -> Option<Mode> {
    RATES.iter().position(|&r| r == hz).and_then(|i| modes[i])
}

impl Display {
    pub(crate) fn from_lease(lease: OwnedFd) -> Result<Self> {
        let fd = lease.as_raw_fd();
        // Each getter allocates an independent object. Copy the IDs and mode
        // before calling its matching free function. Never open the DRM master.
        let (crtc, connector, (mode, presets, animation_mode)) = unsafe {
            let objects = NonNull::new(drmModeGetLease(fd)).ok_or("missing DRM lease")?;
            let count = objects.as_ref().count;
            drmFree(objects.as_ptr().cast());
            if count != 3 {
                return Err("unexpected DRM lease scope".into());
            }
            let res = NonNull::new(drmModeGetResources(fd)).ok_or("DRM resources")?;
            let r = res.as_ref();
            let ids = (r.count_crtcs == 1
                && r.count_connectors == 1
                && !r.crtcs.is_null()
                && !r.connectors.is_null())
            .then(|| (*r.crtcs, *r.connectors));
            drmModeFreeResources(res.as_ptr());
            let (crtc, id) = ids.ok_or("lease must isolate one CRTC and DSI")?;
            let ptr = NonNull::new(drmModeGetConnectorCurrent(fd, id)).ok_or("missing DSI")?;
            let c = ptr.as_ref();
            let mode = if (1..=256).contains(&c.count_modes) && !c.modes.is_null() {
                let modes = std::slice::from_raw_parts(c.modes, c.count_modes as usize);
                select(c, modes)
                    .map(|base| (base, presets(&base, modes), at_rate(&base, modes, 120)))
            } else {
                None
            };
            drmModeFreeConnector(ptr.as_ptr());
            (crtc, id, mode.ok_or("unexpected leased panel")?)
        };
        let new = || Buffer::new(fd, mode.hdisplay.into(), mode.vdisplay.into());
        Ok(Self {
            buffers: [new()?, new()?],
            fd: lease,
            crtc,
            connector,
            mode,
            animation_mode,
            preferred: mode,
            presets,
            current: 0,
            next: 0,
            started: false,
        })
    }
    // This fd is restricted to one validated DSI connector and one CRTC.
    // A modeset with no FB invokes the panel driver's power-down sequence.
    pub(crate) fn power_down(self) -> Result<()> {
        if self.started {
            let rc = unsafe {
                drmModeSetCrtc(
                    self.fd.as_raw_fd(),
                    self.crtc,
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                )
            };
            if rc != 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        Ok(())
    }
    pub(crate) fn export_targets(&self) -> Option<[(OwnedFd, i32); 2]> {
        let fd = self.fd.as_raw_fd();
        Some([self.buffers[0].export(fd)?, self.buffers[1].export(fd)?])
    }
    pub(crate) fn back_index(&self) -> u32 {
        self.next as u32
    }
    pub(crate) fn back(&mut self) -> Result<(*mut u8, i32)> {
        self.buffers[self.next].cpu_target(self.fd.as_raw_fd())
    }
    // Called on the same GUI thread as present(), which waits for flip
    // completion. Retain the current front buffer throughout the transition.
    pub(crate) fn refresh_info(&self) -> (u32, u32) {
        let mask = self
            .presets
            .iter()
            .enumerate()
            .fold(0, |bits, (i, m)| bits | (u32::from(m.is_some()) << i));
        (mask, rate(&self.mode))
    }

    pub(crate) fn set_refresh(&mut self, hz: u32, drawer: bool) {
        if let Some(mode) = requested_mode(&self.presets, hz) {
            self.mode = mode;
            self.drawer_visible(drawer);
        }
    }

    pub(crate) fn drawer_visible(&mut self, open: bool) {
        let fast = open && self.animation_mode.is_some();
        let mode = if fast {
            self.animation_mode.unwrap_or(self.mode)
        } else {
            self.mode
        };
        if !self.started || self.current == rate(&mode) {
            return;
        }
        let fb = self.buffers[self.next ^ 1].fb;
        // Only switch between the exact timings advertised by the leased DSI.
        if self.apply(fb, mode) {
            return;
        }
        eprintln!("Uke DSI: {} Hz switch refused", rate(&mode));
        if fast {
            self.animation_mode = None;
        } else {
            self.reject_preset();
            if self.current != rate(&self.preferred) && self.apply(fb, self.preferred) {
                self.mode = self.preferred;
            } else {
                self.mode = requested_mode(&self.presets, self.current)
                    .or(self.animation_mode.filter(|m| rate(m) == self.current))
                    .unwrap_or(self.preferred);
            }
        }
    }

    fn reject_preset(&mut self) {
        if let Some(i) = RATES.iter().position(|&hz| hz == rate(&self.mode)) {
            self.presets[i] = None;
        }
    }

    fn apply(&mut self, fb: u32, mode: Mode) -> bool {
        let rc = unsafe {
            drmModeSetCrtc(
                self.fd.as_raw_fd(),
                self.crtc,
                fb,
                0,
                0,
                &self.connector,
                1,
                &mode,
            )
        };
        if rc == 0 {
            self.current = rate(&mode);
        }
        rc == 0
    }

    pub(crate) fn present(&mut self) -> Result<bool> {
        let fd = self.fd.as_raw_fd();
        let fb = self.buffers[self.next].fb;
        let first = !self.started;
        // Reuse a buffer only after the kernel acknowledges the preceding flip.
        unsafe {
            if first {
                if !self.apply(fb, self.mode) {
                    self.reject_preset();
                    if rate(&self.mode) == rate(&self.preferred) || !self.apply(fb, self.preferred)
                    {
                        return Err("DSI modeset rejected".into());
                    }
                    self.mode = self.preferred;
                }
                self.started = true;
            } else {
                let mut event = [0u8; 64];
                let mut p = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                if drmModePageFlip(fd, self.crtc, fb, 1, std::ptr::null_mut()) != 0
                    || libc::poll(&mut p, 1, 100) != 1
                    || p.revents != libc::POLLIN
                    || libc::read(fd, event.as_mut_ptr().cast(), event.len()) < 8
                    || event[..4] != 2u32.to_ne_bytes()
                {
                    return Err("panel flip failed or lease revoked".into());
                }
            }
        }
        self.next ^= 1;
        Ok(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_dsi_and_non_native_modes() {
        // The C ABI structures only contain plain integers and nullable pointers.
        let mut c: Connector = unsafe { std::mem::zeroed() };
        let mut m: Mode = unsafe { std::mem::zeroed() };
        c.connector_type = 16;
        c.connector_type_id = 1;
        c.connection = 1;
        m.hdisplay = 3200;
        m.vdisplay = 2136;
        assert!(select(&c, &[m]).is_some());
        c.connector_type = 10;
        assert!(select(&c, &[m]).is_none());
        c.connector_type = 16;
        c.connection = 2;
        assert!(select(&c, &[m]).is_none());
        c.connection = 1;
        m.vdisplay = 1080;
        assert!(select(&c, &[m]).is_none());
    }

    #[test]
    fn drawer_only_uses_advertised_native_progressive_120hz() {
        let mut base: Mode = unsafe { std::mem::zeroed() };
        base.hdisplay = 3200;
        base.vdisplay = 2136;
        base.vrefresh = 60;
        let mut fast = base;
        fast.htotal = 3400;
        fast.vtotal = 2200;
        fast.clock = 897600;
        assert_eq!(rate(&fast), 120);
        assert!(at_rate(&base, &[base], 120).is_none());
        assert!(at_rate(&fast, &[fast], 120).is_some());
        assert_eq!(at_rate(&base, &[fast], 120).unwrap().clock, fast.clock);
        fast.flags = 16;
        assert!(at_rate(&base, &[fast], 120).is_none());
        fast.flags = 0;
        fast.vdisplay = 1080;
        assert!(at_rate(&base, &[fast], 120).is_none());
    }

    #[test]
    fn only_select_supported_static_rates_and_round_fractional_timings() {
        let mut base: Mode = unsafe { std::mem::zeroed() };
        base.hdisplay = 3200;
        base.vdisplay = 2136;
        let modes = [144, 120, 90, 60, 50, 48, 30].map(|hz| Mode {
            vrefresh: hz,
            ..base
        });
        let mut selected = presets(&base, &modes);
        for hz in RATES {
            assert_eq!(rate(&requested_mode(&selected, hz).unwrap()), hz);
        }
        for hz in [0, 50, 120, 144, u32::MAX] {
            assert!(requested_mode(&selected, hz).is_none());
        }
        selected[2] = None;
        assert!(requested_mode(&selected, 60).is_none());
        let fractional = Mode {
            clock: 359062,
            htotal: 3400,
            vtotal: 2200,
            ..base
        };
        assert_eq!(rate(&fractional), 48);
        assert!(requested_mode(&presets(&base, &[fractional]), 48).is_some());
    }

    #[test]
    fn refuses_an_ordinary_descriptor_before_allocating_buffers() {
        assert!(Display::from_lease(std::fs::File::open("/dev/null").unwrap().into()).is_err());
    }
}
