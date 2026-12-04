// SPDX-License-Identifier: MIT

use std::ffi::{c_int, c_ulong, c_void};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::ptr::{self, NonNull};

use super::{
    drmIsMaster, drmModeFreeConnector, drmModeFreeCrtc, drmModeFreeEncoder, drmModeFreeProperty,
    drmModeFreeResources, drmModeGetCrtc, drmModeGetEncoder, drmModeGetProperty, drmModeGetResources,
    Connector, Crtc, Mode, Owned, CONNECTED, CONNECTOR_DSI,
};

const CREATE_DUMB: c_ulong = 0xc020_64b2;
const MAP_DUMB: c_ulong = 0xc010_64b3;
const DESTROY_DUMB: c_ulong = 0xc004_64b4;
const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

#[repr(C)]
#[derive(Default)]
struct Create {
    height: u32,
    width: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

#[repr(C)]
#[derive(Default)]
struct Map {
    handle: u32,
    pad: u32,
    offset: u64,
}

const _: () = {
    assert!(std::mem::size_of::<Create>() == 32 && std::mem::offset_of!(Create, size) == 24);
    assert!(std::mem::size_of::<Map>() == 16);
};

#[link(name = "drm")]
unsafe extern "C" {
    fn drmModeGetConnector(fd: RawFd, id: u32) -> *mut Connector;
    fn drmSetMaster(fd: RawFd) -> c_int;
    fn drmDropMaster(fd: RawFd) -> c_int;
    fn drmIoctl(fd: RawFd, request: c_ulong, arg: *mut c_void) -> c_int;
    fn drmModeAddFB2(fd: RawFd, width: u32, height: u32, format: u32, handles: *const u32,
        pitches: *const u32, offsets: *const u32, frame: *mut u32, flags: u32) -> c_int;
    fn drmModeRmFB(fd: RawFd, frame: u32) -> c_int;
    fn drmModeSetCrtc(fd: RawFd, crtc: u32, frame: u32, x: u32, y: u32,
        connectors: *const u32, count: c_int, mode: *const Mode) -> c_int;
    fn drmModeConnectorSetProperty(fd: RawFd, connector: u32, property: u32, value: u64) -> c_int;
}

fn failure(reason: &'static str) -> io::Error { io::Error::other(reason) }

#[derive(Clone, Copy)]
struct Panel {
    connector: u32,
    crtc: u32,
    dpms: Option<u32>,
    mode: Mode,
}

fn find_panel(fd: RawFd) -> Option<Panel> {
    let resources = unsafe { Owned::new(drmModeGetResources(fd), drmModeFreeResources) }?;
    let connectors = unsafe { resources.slice(resources.connectors, usize::try_from(resources.count_connectors).ok()?) }?;
    let crtcs = unsafe { resources.slice(resources.crtcs, usize::try_from(resources.count_crtcs).ok()?) }?;
    for &id in connectors {
        let Some(connector) = (unsafe { Owned::new(drmModeGetConnector(fd, id), drmModeFreeConnector) }) else { continue; };
        if connector.connector_type != CONNECTOR_DSI || connector.connection != CONNECTED || connector.count_modes <= 0
            || connector.modes.is_null()
        {
            continue;
        }
        let current = unsafe { Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder) }
            .map(|encoder| encoder.crtc_id).filter(|id| *id != 0);
        let alternate = || {
            let ids = unsafe { connector.slice(connector.encoders, usize::try_from(connector.count_encoders).ok()?) }?;
            for &id in ids {
                let Some(encoder) = (unsafe { Owned::new(drmModeGetEncoder(fd, id), drmModeFreeEncoder) }) else { continue; };
                if let Some(id) = crtcs.iter().take(32).enumerate()
                    .find_map(|(index, id)| (encoder.possible_crtcs & (1u32 << index) != 0).then_some(*id))
                {
                    return Some(id);
                }
            }
            None
        };
        let Some(crtc) = current.or_else(alternate) else { continue; };
        let dpms = (|| {
            let ids = unsafe { connector.slice(connector.props, usize::try_from(connector.count_props).ok()?) }?;
            ids.iter().find_map(|&id| {
                let property = unsafe { Owned::new(drmModeGetProperty(fd, id), drmModeFreeProperty) }?;
                let end = property.name.iter().position(|&byte| byte == 0)?;
                let name = unsafe { property.slice(property.name.as_ptr().cast::<u8>(), end) }?;
                (name == b"DPMS" && property.id != 0).then_some(property.id)
            })
        })();
        return Some(Panel { connector: connector.id, crtc, dpms, mode: unsafe { *connector.modes } });
    }
    None
}

pub(crate) struct OfflineDisplay {
    card: File,
    panel: Panel,
    previous: Option<Owned<Crtc>>,
    master: bool,
    active: bool,
    frame: u32,
    handle: u32,
    pitch: usize,
    len: usize,
    mapping: Option<NonNull<u8>>,
}

impl OfflineDisplay {
    pub(crate) fn open(cards: &Path, minimum: (usize, usize)) -> io::Result<Option<Self>> {
        for index in 0..16 {
            let path = cards.join(format!("card{index}"));
            let Ok(card) = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(path) else { continue; };
            if !card.metadata().is_ok_and(|metadata| metadata.file_type().is_char_device()) {
                continue;
            }
            let Some(panel) = find_panel(card.as_raw_fd()) else { continue; };
            let mut display = Self {
                card, panel, previous: None, master: false, active: false, frame: 0, handle: 0,
                pitch: 0, len: 0, mapping: None,
            };
            match display.initialize(minimum) {
                Ok(()) => return Ok(Some(display)),
                Err(error) if error.raw_os_error() == Some(libc::EBUSY) => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn initialize(&mut self, (minimum_width, minimum_height): (usize, usize)) -> io::Result<()> {
        let fd = self.card.as_raw_fd();
        if unsafe { drmIsMaster(fd) } == 0 && unsafe { drmSetMaster(fd) } != 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(libc::EBUSY) { Err(error) }
                else { Err(failure("display_master_unavailable")) };
        }
        self.master = true;
        let previous = unsafe { Owned::new(drmModeGetCrtc(fd, self.panel.crtc), drmModeFreeCrtc) }
            .ok_or_else(|| failure("display_crtc_unavailable"))?;
        if previous.mode_valid != 0 { self.panel.mode = previous.mode; }
        self.previous = Some(previous);
        let width = usize::from(self.panel.mode.hdisplay);
        let height = usize::from(self.panel.mode.vdisplay);
        if !(minimum_width..=8192).contains(&width) || !(minimum_height..=8192).contains(&height) {
            return Err(failure("display_geometry_unsupported"));
        }
        let mut create = Create { width: width as u32, height: height as u32, bpp: 32, ..Create::default() };
        if unsafe { drmIoctl(fd, CREATE_DUMB, ptr::from_mut(&mut create).cast()) } != 0 {
            return Err(failure("display_buffer_failed"));
        }
        self.handle = create.handle;
        self.pitch = create.pitch as usize;
        self.len = usize::try_from(create.size).map_err(|_| failure("display_buffer_geometry"))?;
        if self.len > 256 * 1024 * 1024 || self.pitch < width * 4 || self.len < self.pitch * height {
            return Err(failure("display_buffer_geometry"));
        }
        let handles = [self.handle, 0, 0, 0];
        let pitches = [create.pitch, 0, 0, 0];
        let offsets = [0; 4];
        if unsafe { drmModeAddFB2(fd, width as u32, height as u32, XRGB8888, handles.as_ptr(), pitches.as_ptr(),
            offsets.as_ptr(), &mut self.frame, 0) } != 0
        {
            return Err(failure("display_format_unavailable"));
        }
        let mut map = Map { handle: self.handle, ..Map::default() };
        if unsafe { drmIoctl(fd, MAP_DUMB, ptr::from_mut(&mut map).cast()) } != 0 {
            return Err(failure("display_map_failed"));
        }
        let offset = libc::off_t::try_from(map.offset).map_err(|_| failure("display_map_failed"))?;
        let raw = unsafe { libc::mmap(ptr::null_mut(), self.len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, offset) };
        if raw == libc::MAP_FAILED {
            return Err(failure("display_mapping_failed"));
        }
        let Some(mapping) = NonNull::new(raw.cast::<u8>()) else {
            unsafe { libc::munmap(raw, self.len); }
            return Err(failure("display_mapping_failed"));
        };
        self.mapping = Some(mapping);
        unsafe { mapping.as_ptr().write_bytes(0, self.len); }
        Ok(())
    }

    pub(crate) fn show(&mut self, pixels: &[u32], source_width: usize, source_height: usize) -> io::Result<()> {
        let mapping = self.mapping.ok_or_else(|| failure("display_mapping_failed"))?;
        let bytes = unsafe { std::slice::from_raw_parts_mut(mapping.as_ptr(), self.len) };
        let output = (usize::from(self.panel.mode.hdisplay), usize::from(self.panel.mode.vdisplay));
        blit(bytes, self.pitch, output, pixels, (source_width, source_height))
            .ok_or_else(|| failure("display_buffer_geometry"))?;
        if !self.active {
            // Put the complete first frame on screen in the initial commit.
            if unsafe { drmModeSetCrtc(self.card.as_raw_fd(), self.panel.crtc, self.frame, 0, 0,
                &self.panel.connector, 1, &self.panel.mode) } != 0
            {
                return Err(failure("display_modeset_failed"));
            }
            self.active = true;
        }
        Ok(())
    }

    pub(crate) fn blank(&self, off: bool) -> bool {
        let value = if off { 3 } else { 0 };
        self.panel.dpms.is_some_and(|property| {
            (unsafe { drmModeConnectorSetProperty(self.card.as_raw_fd(), self.panel.connector, property, value) }) == 0
        })
    }
}

impl Drop for OfflineDisplay {
    fn drop(&mut self) {
        let fd = self.card.as_raw_fd();
        unsafe {
            if let Some(previous) = self.previous.as_ref().filter(|_| self.active) {
                if previous.mode_valid != 0 {
                    drmModeSetCrtc(fd, self.panel.crtc, previous.buffer_id, previous.x, previous.y,
                        &self.panel.connector, 1, &previous.mode);
                } else {
                    drmModeSetCrtc(fd, self.panel.crtc, 0, 0, 0, ptr::null(), 0, ptr::null());
                }
            }
            if let Some(mapping) = self.mapping.take() {
                libc::munmap(mapping.as_ptr().cast(), self.len);
            }
            if self.frame != 0 { drmModeRmFB(fd, self.frame); }
            if self.handle != 0 { drmIoctl(fd, DESTROY_DUMB, ptr::from_mut(&mut self.handle).cast()); }
            if self.master { drmDropMaster(fd); }
        }
    }
}

fn blit(
    bytes: &mut [u8], pitch: usize, (width, height): (usize, usize), pixels: &[u32],
    (source_width, source_height): (usize, usize),
) -> Option<()> {
    if source_width == 0 || source_height == 0 || pixels.len() != source_width.checked_mul(source_height)?
        || pitch < width.checked_mul(4)? || bytes.len() < pitch.checked_mul(height)?
    {
        return None;
    }
    let width_at_full_height = height.checked_mul(source_width)? / source_height;
    let columns = width.min(width_at_full_height);
    let rows = if columns == width_at_full_height { height } else { width.checked_mul(source_height)? / source_width };
    if columns == 0 || rows == 0 { return None; }
    let left = (width - columns) / 2;
    let top = (height - rows) / 2;
    for row in 0..rows {
        let offset = (top + row) * pitch + left * 4;
        let output = &mut bytes[offset..offset + columns * 4];
        let input = &pixels[(row * source_height / rows) * source_width..][..source_width];
        for (column, pixel) in output.chunks_exact_mut(4).enumerate() {
            pixel.copy_from_slice(&input[column * source_width / columns].to_ne_bytes());
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_the_frame_to_the_verified_stride_and_preserves_its_aspect_ratio() {
        let mut frame = [0u8; 176];
        let source = [0x1020_3040, 0x5060_7080];
        assert_eq!(blit(&mut frame, 44, (10, 4), &source, (2, 1)), Some(()));
        for row in 0..4 {
            let row = &frame[row * 44..][..44];
            assert_eq!(&row[..4], &[0; 4]);
            assert_eq!(&row[4..20], &[0x40, 0x30, 0x20, 0x10].repeat(4));
            assert_eq!(&row[20..36], &[0x80, 0x70, 0x60, 0x50].repeat(4));
            assert_eq!(&row[36..], &[0; 8]);
        }
        assert_eq!(blit(&mut frame, 36, (10, 4), &source, (2, 1)), None);
        assert_eq!(blit(&mut frame, 44, (10, 5), &source, (2, 1)), None);
        assert_eq!(blit(&mut frame, 44, (10, 4), &source, (0, 1)), None);
        frame.fill(0);
        assert_eq!(blit(&mut frame, 44, (7, 4), &source, (2, 1)), Some(()));
        assert_eq!(&frame[..16], &[0x40, 0x30, 0x20, 0x10].repeat(4));
        assert_eq!(&frame[16..28], &[0x80, 0x70, 0x60, 0x50].repeat(3));
        assert_eq!(&frame[28..44], &[0; 16]);
    }
}
