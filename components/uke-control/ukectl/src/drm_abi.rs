// SPDX-License-Identifier: MIT

use std::ffi::{c_char, c_int, c_void};
#[cfg(feature = "backend")]
use std::ffi::{c_long, c_ulong};
use std::os::fd::RawFd;
use std::ptr::NonNull;

pub(crate) const OBJECT_CRTC: u32 = 0xcccc_cccc;

#[cfg(feature = "backend")]
#[repr(C)]
pub(crate) struct Version {
    pub(crate) major: c_int,
    pub(crate) minor: c_int,
    pub(crate) patchlevel: c_int,
    pub(crate) name_len: c_int,
    pub(crate) name: *const c_char,
    pub(crate) date_len: c_int,
    pub(crate) date: *const c_char,
    pub(crate) desc_len: c_int,
    pub(crate) desc: *const c_char,
}

#[cfg(feature = "backend")]
#[repr(C)]
pub(crate) struct Resources {
    pub(crate) count_fbs: c_int,
    pub(crate) fbs: *const u32,
    pub(crate) count_crtcs: c_int,
    pub(crate) crtcs: *const u32,
    pub(crate) count_connectors: c_int,
    pub(crate) connectors: *const u32,
    pub(crate) count_encoders: c_int,
    pub(crate) encoders: *const u32,
    pub(crate) min_width: u32,
    pub(crate) max_width: u32,
    pub(crate) min_height: u32,
    pub(crate) max_height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Mode {
    pub(crate) clock: u32,
    pub(crate) hdisplay: u16,
    pub(crate) hsync_start: u16,
    pub(crate) hsync_end: u16,
    pub(crate) htotal: u16,
    pub(crate) hskew: u16,
    pub(crate) vdisplay: u16,
    pub(crate) vsync_start: u16,
    pub(crate) vsync_end: u16,
    pub(crate) vtotal: u16,
    pub(crate) vscan: u16,
    pub(crate) vrefresh: u32,
    pub(crate) flags: u32,
    pub(crate) mode_type: u32,
    pub(crate) name: [c_char; 32],
}

#[repr(C)]
pub(crate) struct Crtc {
    pub(crate) id: u32,
    pub(crate) buffer_id: u32,
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mode_valid: c_int,
    pub(crate) mode: Mode,
    pub(crate) gamma_size: c_int,
}

#[repr(C)]
pub(crate) struct Encoder {
    pub(crate) id: u32,
    pub(crate) encoder_type: u32,
    pub(crate) crtc_id: u32,
    pub(crate) possible_crtcs: u32,
    pub(crate) possible_clones: u32,
}

#[repr(C)]
pub(crate) struct Connector {
    pub(crate) id: u32,
    pub(crate) encoder_id: u32,
    pub(crate) connector_type: u32,
    pub(crate) connector_type_id: u32,
    pub(crate) connection: u32,
    pub(crate) mm_width: u32,
    pub(crate) mm_height: u32,
    pub(crate) subpixel: u32,
    pub(crate) count_modes: c_int,
    pub(crate) modes: *const Mode,
    pub(crate) count_props: c_int,
    pub(crate) props: *const u32,
    pub(crate) prop_values: *const u64,
    pub(crate) count_encoders: c_int,
    pub(crate) encoders: *const u32,
}

#[repr(C)]
pub(crate) struct Properties {
    pub(crate) count: u32,
    pub(crate) props: *const u32,
    pub(crate) values: *const u64,
}

#[repr(C)]
pub(crate) struct Property {
    pub(crate) id: u32,
    pub(crate) flags: u32,
    pub(crate) name: [c_char; 32],
    pub(crate) count_values: c_int,
    pub(crate) values: *const u64,
    pub(crate) count_enums: c_int,
    pub(crate) enums: *const c_void,
    pub(crate) count_blobs: c_int,
    pub(crate) blob_ids: *const u32,
}

#[cfg(feature = "backend")]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct VblankRequest { pub(crate) kind: u32, pub(crate) sequence: u32, pub(crate) signal: c_ulong }

#[cfg(feature = "backend")]
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct VblankReply { pub(crate) kind: u32, pub(crate) sequence: u32, pub(crate) seconds: c_long, pub(crate) microseconds: c_long }

#[cfg(feature = "backend")]
#[repr(C)]
pub(crate) union Vblank { pub(crate) request: VblankRequest, pub(crate) reply: VblankReply }

#[link(name = "drm")]
unsafe extern "C" {
    #[cfg(feature = "backend")]
    pub(crate) fn drmIsMaster(fd: RawFd) -> c_int;
    #[cfg(feature = "backend")]
    pub(crate) fn drmGetCap(fd: RawFd, capability: u64, value: *mut u64) -> c_int;
    #[cfg(feature = "backend")]
    pub(crate) fn drmWaitVBlank(fd: RawFd, value: *mut Vblank) -> c_int;
    #[cfg(feature = "backend")]
    pub(crate) fn drmGetVersion(fd: RawFd) -> *mut Version;
    #[cfg(feature = "backend")]
    pub(crate) fn drmFreeVersion(object: *mut Version);
    #[cfg(feature = "backend")]
    pub(crate) fn drmModeGetResources(fd: RawFd) -> *mut Resources;
    #[cfg(feature = "backend")]
    pub(crate) fn drmModeFreeResources(object: *mut Resources);
    #[cfg(feature = "display-cadence")]
    pub(crate) fn drmSetClientCap(fd: RawFd, capability: u64, value: u64) -> c_int;
    #[cfg(feature = "display-cadence")]
    pub(crate) fn drmCrtcQueueSequence(fd: RawFd, crtc_id: u32, flags: u32, frames: u64,
                                       sequence: *mut u64, user_data: u64) -> c_int;
    pub(crate) fn drmModeGetCrtc(fd: RawFd, id: u32) -> *mut Crtc;
    pub(crate) fn drmModeFreeCrtc(object: *mut Crtc);
    pub(crate) fn drmModeGetEncoder(fd: RawFd, id: u32) -> *mut Encoder;
    pub(crate) fn drmModeFreeEncoder(object: *mut Encoder);
    pub(crate) fn drmModeGetConnectorCurrent(fd: RawFd, id: u32) -> *mut Connector;
    pub(crate) fn drmModeFreeConnector(object: *mut Connector);
    pub(crate) fn drmModeObjectGetProperties(fd: RawFd, id: u32, object_type: u32) -> *mut Properties;
    pub(crate) fn drmModeFreeObjectProperties(object: *mut Properties);
    pub(crate) fn drmModeGetProperty(fd: RawFd, id: u32) -> *mut Property;
    pub(crate) fn drmModeFreeProperty(object: *mut Property);
}

pub(crate) struct Owned<T> {
    pointer: NonNull<T>,
    free: unsafe extern "C" fn(*mut T),
}

impl<T> Owned<T> {
    // A non-null pointer must be an owned allocation returned by the paired libdrm getter.
    pub(crate) unsafe fn new(pointer: *mut T, free: unsafe extern "C" fn(*mut T)) -> Option<Self> {
        Some(Self { pointer: NonNull::new(pointer)?, free })
    }

    pub(crate) unsafe fn slice<U>(&self, pointer: *const U, len: usize) -> Option<&[U]> {
        if len == 0 { return Some(&[]); }
        if pointer.is_null() || len > 4096 { return None; }
        // Call sites use an array that stays valid for the lifetime of this libdrm object.
        Some(unsafe { std::slice::from_raw_parts(pointer, len) })
    }
}

impl<T> std::ops::Deref for Owned<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // Non-null allocations are kept alive until their libdrm destructor runs.
        unsafe { self.pointer.as_ref() }
    }
}

impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        // Each non-null allocation is consumed once by its paired destructor.
        unsafe { (self.free)(self.pointer.as_ptr()) };
    }
}

pub(crate) fn property(fd: RawFd, object: u32, object_type: u32, expected: &[u8]) -> Option<u64> {
    // Each query returns a separately owned libdrm allocation.
    let props = unsafe { Owned::new(drmModeObjectGetProperties(fd, object, object_type), drmModeFreeObjectProperties) }?;
    let count = props.count as usize;
    let (ids, values) = unsafe { props.slice(props.props, count).zip(props.slice(props.values, count)) }?;
    for (&id, &value) in ids.iter().zip(values) {
        let Some(prop) = (unsafe { Owned::new(drmModeGetProperty(fd, id), drmModeFreeProperty) }) else { continue };
        if prop.name.get(..expected.len()).is_some_and(|name| name.iter().zip(expected).all(|(&actual, &byte)| actual as u8 == byte)) {
            return Some(value);
        }
    }
    None
}
