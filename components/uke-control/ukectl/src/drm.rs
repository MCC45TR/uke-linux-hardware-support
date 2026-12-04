// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use std::fs::{self, File, OpenOptions};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::Path;
use std::ptr::NonNull;

pub(crate) mod offline;

const CONNECTOR_DSI: u32 = 16;
const CONNECTOR_DISPLAYPORT: u32 = 10;
const CONNECTOR_WRITEBACK: u32 = 18;
const CLIENT_CAP_ATOMIC: u64 = 3;
const CONNECTED: u32 = 1;
const INTERLACE: u32 = 1 << 4;
const PREFERRED: u32 = 1 << 3;
const OBJECT_CONNECTOR: u32 = 0xc0c0_c0c0;
const OBJECT_CRTC: u32 = 0xcccc_cccc;
const CAP_MONOTONIC: u64 = 6;

#[repr(C)]
struct Version {
    major: c_int,
    minor: c_int,
    patchlevel: c_int,
    name_len: c_int,
    name: *const c_char,
    date_len: c_int,
    date: *const c_char,
    desc_len: c_int,
    desc: *const c_char,
}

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
struct Crtc {
    id: u32,
    buffer_id: u32,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    mode_valid: c_int,
    mode: Mode,
    gamma_size: c_int,
}

#[repr(C)]
struct Encoder {
    id: u32,
    encoder_type: u32,
    crtc_id: u32,
    possible_crtcs: u32,
    possible_clones: u32,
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
struct Properties {
    count: u32,
    props: *const u32,
    values: *const u64,
}

#[repr(C)]
struct Property {
    id: u32,
    flags: u32,
    name: [c_char; 32],
    count_values: c_int,
    values: *const u64,
    count_enums: c_int,
    enums: *const c_void,
    count_blobs: c_int,
    blob_ids: *const u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VblankRequest { kind: u32, sequence: u32, signal: c_ulong }

#[repr(C)]
#[derive(Clone, Copy)]
struct VblankReply { kind: u32, sequence: u32, seconds: c_long, microseconds: c_long }

#[repr(C)]
union Vblank { request: VblankRequest, reply: VblankReply }

#[link(name = "drm")]
unsafe extern "C" {
    fn drmIsMaster(fd: RawFd) -> c_int;
    fn drmGetCap(fd: RawFd, capability: u64, value: *mut u64) -> c_int;
    fn drmSetClientCap(fd: RawFd, capability: u64, value: u64) -> c_int;
    fn drmWaitVBlank(fd: RawFd, value: *mut Vblank) -> c_int;
    fn drmGetVersion(fd: RawFd) -> *mut Version;
    fn drmFreeVersion(object: *mut Version);
    fn drmModeGetResources(fd: RawFd) -> *mut Resources;
    fn drmModeFreeResources(object: *mut Resources);
    fn drmModeGetCrtc(fd: RawFd, id: u32) -> *mut Crtc;
    fn drmModeFreeCrtc(object: *mut Crtc);
    fn drmModeGetEncoder(fd: RawFd, id: u32) -> *mut Encoder;
    fn drmModeFreeEncoder(object: *mut Encoder);
    fn drmModeGetConnectorCurrent(fd: RawFd, id: u32) -> *mut Connector;
    fn drmModeFreeConnector(object: *mut Connector);
    fn drmModeObjectGetProperties(fd: RawFd, id: u32, object_type: u32) -> *mut Properties;
    fn drmModeFreeObjectProperties(object: *mut Properties);
    fn drmModeGetProperty(fd: RawFd, id: u32) -> *mut Property;
    fn drmModeFreeProperty(object: *mut Property);
}

struct Owned<T> {
    pointer: NonNull<T>,
    free: unsafe extern "C" fn(*mut T),
}

impl<T> Owned<T> {
    // A non-null pointer must be an owned allocation returned by the paired libdrm getter.
    unsafe fn new(pointer: *mut T, free: unsafe extern "C" fn(*mut T)) -> Option<Self> {
        Some(Self { pointer: NonNull::new(pointer)?, free })
    }

    unsafe fn slice<U>(&self, pointer: *const U, len: usize) -> Option<&[U]> {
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

fn is_msm(fd: RawFd) -> bool {
    is_driver(fd, &[b"msm-kms"])
}

fn is_driver(fd: RawFd, names: &[&[u8]]) -> bool {
    // libdrm allocates both the version and its name.
    let Some(version) = (unsafe { Owned::new(drmGetVersion(fd), drmFreeVersion) }) else {
        return false;
    };
    let Ok(length) = usize::try_from(version.name_len) else { return false };
    unsafe { version.slice(version.name.cast::<u8>(), length) }.is_some_and(|name| names.contains(&name))
}

fn usb_connector_properties(fd: RawFd, connector: &Owned<Connector>) -> Option<(Option<u64>, bool)> {
    let count = usize::try_from(connector.count_props).ok()?;
    if count > 256 { return None; }
    // The cached connector owns both arrays, each indexed by count_props.
    let ids = unsafe { connector.slice(connector.props, count) }?;
    let values = unsafe { connector.slice(connector.prop_values, count) }?;
    let (mut max_bpc, mut edid) = (None, false);
    for (&id, &value) in ids.iter().zip(values) {
        let Some(property) = (unsafe { Owned::new(drmModeGetProperty(fd, id), drmModeFreeProperty) }) else { continue };
        let name_len = property.name.iter().position(|&byte| byte == 0).unwrap_or(property.name.len());
        let name = unsafe { property.slice(property.name.as_ptr().cast::<u8>(), name_len) }?;
        match name {
            b"max bpc" => max_bpc = Some(value),
            b"EDID" => edid = value != 0,
            _ => (),
        }
    }
    Some((max_bpc, edid))
}

fn fits_usb_dp2(mode: &Mode, edid: bool) -> bool {
    // Two HBR2 lanes provide 8.64 Gbit/s after 8b/10b coding. The full
    // pixel clock includes blanking, and the original qualification is strict.
    edid && mode.flags & INTERLACE == 0 && mode.hdisplay > 0 && mode.vdisplay > 0 && mode.clock > 0
        && u64::from(mode.clock) * 30 < 2 * 5400 * 800
}

fn usb_connector(fd: RawFd, id: u32) -> Option<(Value, Option<u32>)> {
    // Current uses the existing KMS snapshot without forcing connector probing.
    let connector = unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }?;
    let kind = match connector.connector_type {
        CONNECTOR_DISPLAYPORT => "DisplayPort",
        CONNECTOR_DSI => "DSI",
        _ => return None,
    };
    let count = usize::try_from(connector.count_modes).ok()?;
    if count > 512 { return None; }
    let modes = unsafe { connector.slice(connector.modes, count) }?;
    let (max_bpc, edid) = usb_connector_properties(fd, &connector)?;
    let encoder = (connector.encoder_id != 0).then(|| unsafe {
        Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder)
    }).flatten();
    let crtc_id = encoder.as_ref().map_or(0, |encoder| encoder.crtc_id);
    let crtc = (crtc_id != 0).then(|| unsafe { Owned::new(drmModeGetCrtc(fd, crtc_id), drmModeFreeCrtc) }).flatten();
    let connected = connector.connection == CONNECTED;
    let active = crtc.as_ref().filter(|crtc| connected && crtc.mode_valid != 0);
    let active_mode = active.map(|crtc| json!({
        "width": crtc.mode.hdisplay, "height": crtc.mode.vdisplay, "pixel_clock_khz": crtc.mode.clock,
        "x": crtc.x, "y": crtc.y,
    }));
    let cached = modes.iter().map(|mode| json!({
        "width": mode.hdisplay, "height": mode.vdisplay, "pixel_clock_khz": mode.clock,
        "htotal": mode.htotal, "vtotal": mode.vtotal, "interlaced": mode.flags & INTERLACE != 0,
        "preferred": mode.mode_type & PREFERRED != 0, "hbr2_rgb10_dp2_fits": fits_usb_dp2(mode, edid),
    })).collect::<Vec<_>>();
    Some((json!({
        "connector_id": connector.id, "kind": kind, "connected": connected, "edid_cached": edid,
        "requested_max_bpc": max_bpc, "wire_bpc": null, "crtc_id": crtc_id,
        "active_mode": active_mode, "cached_modes": cached,
    }), active.map(|_| crtc_id)))
}

pub(crate) fn usb_kms_snapshot(cards: &Path, mut account: impl FnMut(&Value) -> Result<(), String>)
    -> Result<Vec<Value>, String>
{
    let mut result = Vec::new();
    let Ok(entries) = fs::read_dir(cards) else { return Ok(result) };
    let candidates = entries.map_while(Result::ok).filter_map(|entry| {
        let name = entry.file_name();
        let suffix = name.to_str()?.strip_prefix("card")?;
        if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) { return None; }
        Some((entry.path(), suffix.parse::<u32>().ok()?))
    });
    for (path, index) in candidates.take(16) {
        let Ok(card) = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) else { continue };
        let fd = card.as_raw_fd();
        if !is_driver(fd, &[b"msm", b"msm-kms"]) { continue; }
        let Some(resources) = (unsafe { Owned::new(drmModeGetResources(fd), drmModeFreeResources) }) else { continue };
        let Ok(count) = usize::try_from(resources.count_connectors) else { continue };
        if count > 128 { continue; }
        let Some(ids) = (unsafe { resources.slice(resources.connectors, count) }) else { continue };
        let mut connectors = Vec::new();
        let mut active = BTreeSet::new();
        for &id in ids {
            if let Some((value, crtc)) = usb_connector(fd, id) {
                account(&value)?;
                connectors.push(value);
                active.extend(crtc);
            }
        }
        result.push(json!({
            "card_index": index, "driver": "msm", "connectors": connectors, "distinct_active_crtcs": active.len(),
            "extended_desktop_verified": null, "snapshot_atomic": false,
        }));
    }
    Ok(result)
}

fn property(fd: RawFd, object: u32, object_type: u32, expected: &[u8]) -> Option<u64> {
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

pub(crate) fn external_display_active() -> Option<bool> {
    let mut cards = BTreeSet::new();
    for entry in fs::read_dir("/sys/class/drm").ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let Some((card, _)) = name.to_str().and_then(|name| name.split_once('-')) else { continue };
        let Some(index) = card.strip_prefix("card") else { continue };
        if !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
            && entry.path().join("connector_id").is_file()
        {
            cards.insert(card.to_owned());
        }
        if cards.len() > 16 {
            return None;
        }
    }
    if cards.is_empty() {
        return None;
    }
    for name in cards {
        let card = OpenOptions::new().read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(Path::new("/dev/dri").join(name)).ok()?;
        if !card.metadata().ok()?.file_type().is_char_device() {
            return None;
        }
        let fd = card.as_raw_fd();
        let resources = unsafe { Owned::new(drmModeGetResources(fd), drmModeFreeResources) }?;
        let count = usize::try_from(resources.count_connectors).ok()?;
        if count == 0 || count > 128 || unsafe { drmSetClientCap(fd, CLIENT_CAP_ATOMIC, 1) } != 0 {
            return None;
        }
        for &id in unsafe { resources.slice(resources.connectors, count) }? {
            // Cached connector enumeration avoids a forced detection or EDID read.
            let connector = unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }?;
            if matches!(connector.connector_type, CONNECTOR_DSI | CONNECTOR_WRITEBACK) {
                continue;
            }
            let crtc = u32::try_from(property(fd, id, OBJECT_CONNECTOR, b"CRTC_ID\0")?).ok()?;
            if crtc != 0 {
                match property(fd, crtc, OBJECT_CRTC, b"ACTIVE\0")? {
                    0 => (),
                    1 => return Some(true),
                    _ => return None,
                }
            }
        }
    }
    Some(false)
}

struct ActiveCrtc { id: u32, index: usize, connectors: Vec<u32> }

fn active_internal(fd: RawFd) -> Result<Option<ActiveCrtc>, String> {
    // Use the cached connector query, so discovery does not reprobe outputs.
    let Some(resources) = (unsafe { Owned::new(drmModeGetResources(fd), drmModeFreeResources) }) else {
        return Ok(None);
    };
    let unavailable = "DRM resource list unavailable";
    let crtcs = unsafe { resources.slice(resources.crtcs, resources.count_crtcs as usize) }.ok_or(unavailable)?;
    let connectors = unsafe { resources.slice(resources.connectors, resources.count_connectors as usize) }.ok_or(unavailable)?;
    let mut active_crtc = None;
    let mut internal_connectors = Vec::new();
    for &id in connectors {
        let Some(connector) = (unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }) else { continue };
        if connector.connector_type != CONNECTOR_DSI || connector.connection != CONNECTED || connector.encoder_id == 0 {
            continue;
        }
        let Some(encoder) = (unsafe { Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder) }) else { continue };
        if encoder.crtc_id == 0 { continue; }
        let Some(index) = crtcs.iter().position(|&id| id == encoder.crtc_id) else { continue };
        let Some(crtc) = (unsafe { Owned::new(drmModeGetCrtc(fd, encoder.crtc_id), drmModeFreeCrtc) }) else { continue };
        if crtc.mode_valid == 0 || crtc.mode.hdisplay != 3200 || crtc.mode.vdisplay != 2136 {
            continue;
        }
        if active_crtc.replace((crtc.id, index)).is_some_and(|before| before != (crtc.id, index)) {
            return Err("Ambiguous active internal Uke CRTCs".into());
        }
        internal_connectors.push(connector.id);
    }
    Ok(active_crtc.map(|(id, index)| ActiveCrtc { id, index, connectors: internal_connectors }))
}

pub fn internal_vrr_upper(fd: RawFd) -> Result<Option<u32>, String> {
    if !is_msm(fd) { return Ok(None); }
    let Some(active) = active_internal(fd)? else { return Ok(None) };
    let crtc_id = active.id;
    let Some(crtc) = (unsafe { Owned::new(drmModeGetCrtc(fd, crtc_id), drmModeFreeCrtc) }) else { return Ok(None) };
    if crtc.mode_valid == 0 || crtc.mode.hdisplay != 3200 || crtc.mode.vdisplay != 2136 {
        return Ok(None);
    }
    let Some(upper) = refresh(&crtc.mode) else { return Ok(None) };
    let mut admitted = false;
    for id in active.connectors {
        // Recheck the cached connector and encoder before relying on their refreshed properties.
        let Some(connector) = (unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }) else { continue };
        if connector.connector_type != CONNECTOR_DSI || connector.connection != CONNECTED || connector.encoder_id == 0 {
            continue;
        }
        let Some(encoder) = (unsafe { Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder) }) else { continue };
        if encoder.crtc_id == crtc_id && property(fd, id, OBJECT_CONNECTOR, b"vrr_capable\0") == Some(1) {
            if admitted {
                return Err("Ambiguous Uke VRR display".into());
            }
            admitted = true;
        }
    }
    Ok(admitted.then_some(upper))
}

pub(crate) struct DisplayMeasurement { card: File, id: u32, request: u32 }

fn vblank_type(index: usize) -> Option<u32> { (index <= 31).then(|| 1 | ((index as u32) << 1)) }

impl DisplayMeasurement {
    pub(crate) fn open() -> Result<Self, String> {
        for entry in fs::read_dir("/dev/dri").map_err(|_| "No DRM devices")?.take(256).flatten() {
            if !entry.file_name().to_string_lossy().starts_with("card") { continue; }
            let Ok(card) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(entry.path()) else { continue };
            if !card.metadata().is_ok_and(|info| info.file_type().is_char_device()) { continue; }
            let fd = card.as_raw_fd();
            let Some(ActiveCrtc { id, index, .. }) = active_internal(fd)? else { continue };
            let request = vblank_type(index).ok_or("DRM CRTC index exceeds vblank ABI")?;
            let mut monotonic = 0;
            if unsafe { drmGetCap(fd, CAP_MONOTONIC, &mut monotonic) } != 0 || monotonic == 0 {
                return Err("Monotonic DRM timestamps unavailable".into());
            }
            return Ok(Self { card, id, request });
        }
        Err("No accessible active Uke 3200x2136 CRTC; wake the screen and check the active-seat DRM permissions".into())
    }

    pub(crate) fn next(&self) -> Result<(u32, u64), String> {
        let mut blank = Vblank { reply: VblankReply { kind: 0, sequence: 0, seconds: 0, microseconds: 0 } };
        blank.request = VblankRequest { kind: self.request, sequence: 1, signal: 0 };
        if unsafe { drmWaitVBlank(self.card.as_raw_fd(), &mut blank) } != 0 { return Err("DRM wait-vblank failed".into()); }
        let value = unsafe { blank.reply };
        let stamp = u64::try_from(value.seconds).ok().and_then(|number| number.checked_mul(1_000_000_000))
            .filter(|_| (0..1_000_000).contains(&value.microseconds))
            .and_then(|seconds| seconds.checked_add(value.microseconds as u64 * 1000)).ok_or("Invalid DRM vblank timestamp")?;
        Ok((value.sequence, stamp))
    }

    pub(crate) fn state(&self) -> (f64, bool) {
        let fd = self.card.as_raw_fd();
        let rate = unsafe { Owned::new(drmModeGetCrtc(fd, self.id), drmModeFreeCrtc) }
            .filter(|crtc| crtc.mode_valid != 0 && crtc.mode.htotal != 0 && crtc.mode.vtotal != 0)
            .map_or(0.0, |crtc| f64::from(crtc.mode.clock) * 1000.0 / (f64::from(crtc.mode.htotal) * f64::from(crtc.mode.vtotal)));
        (rate, property(fd, self.id, OBJECT_CRTC, b"VRR_ENABLED\0") == Some(1))
    }
}

fn refresh(mode: &Mode) -> Option<u32> {
    let divisor = u64::from(mode.htotal) * u64::from(mode.vtotal);
    if divisor == 0 {
        return None;
    }
    ((u64::from(mode.clock) * 1000 + divisor / 2) / divisor).try_into().ok()
}

pub struct PlymouthPanel {
    card: File,
    connector: u32,
}

impl PlymouthPanel {
    pub fn open() -> Option<(Self, u32)> {
        let card = OpenOptions::new().read(true).custom_flags(libc::O_NOCTTY)
            .open("/dev/dri/by-path/platform-ae01000.display-controller-card").ok()?;
        let fd = card.as_raw_fd();
        // Preserve an already non-master handle while Plymouth releases master.
        if !card.metadata().ok()?.file_type().is_char_device() || unsafe { drmIsMaster(fd) } != 0 {
            return None;
        }
        let resources = unsafe { Owned::new(drmModeGetResources(fd), drmModeFreeResources) }?;
        let ids = unsafe { resources.slice(resources.connectors, resources.count_connectors as usize) }?;
        let mut selected = None;
        for &connector in ids {
            if let Some(frame) = panel_frame(fd, connector) {
                if selected.replace((connector, frame)).is_some() {
                    return None;
                }
            }
        }
        let (connector, frame) = selected?;
        Some((Self { card, connector }, frame))
    }

    pub fn frame(&self) -> u32 {
        panel_frame(self.card.as_raw_fd(), self.connector).unwrap_or(0)
    }
}

fn panel_frame(fd: RawFd, id: u32) -> Option<u32> {
    let connector = unsafe { Owned::new(drmModeGetConnectorCurrent(fd, id), drmModeFreeConnector) }?;
    if connector.connector_type != CONNECTOR_DSI || connector.connection != CONNECTED || connector.encoder_id == 0 {
        return None;
    }
    let encoder = unsafe { Owned::new(drmModeGetEncoder(fd, connector.encoder_id), drmModeFreeEncoder) }?;
    if encoder.crtc_id == 0 { return None; }
    let crtc = unsafe { Owned::new(drmModeGetCrtc(fd, encoder.crtc_id), drmModeFreeCrtc) }?;
    (crtc.mode_valid != 0 && crtc.buffer_id != 0).then_some(crtc.buffer_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    #[ignore = "requires the isolated libdrm fixture"]
    fn usb_cached_kms_fixture() {
        let cards = std::env::var_os("UKE_USB_KMS_FIXTURE").unwrap();
        let mut count = 0;
        let mut observed = usb_kms_snapshot(Path::new(&cards), |_| { count += 1; Ok(()) }).unwrap();
        observed.sort_by_key(|card| card["card_index"].as_u64());
        assert_eq!(observed.len(), 2);
        assert_eq!(count, 4);
        assert_eq!(observed[0]["card_index"], 4);
        assert_eq!(observed[1]["card_index"], 7);
        assert_eq!(observed[0]["connectors"], observed[1]["connectors"]);
        assert_eq!(observed[1]["driver"], "msm");
        let card = &observed[0];
        assert_eq!(card["driver"], "msm");
        assert_eq!(card["distinct_active_crtcs"], 1);
        assert_eq!(card["snapshot_atomic"], false);
        assert!(card["extended_desktop_verified"].is_null());
        let dsi = &card["connectors"][0];
        assert_eq!(dsi["kind"], "DSI");
        assert_eq!(dsi["active_mode"]["width"], 2560);
        assert_eq!(dsi["active_mode"]["pixel_clock_khz"], 287999);
        assert_eq!(dsi["active_mode"]["x"], 17);
        assert_eq!(dsi["cached_modes"][0]["hbr2_rgb10_dp2_fits"], false);
        let dp = &card["connectors"][1];
        assert_eq!(dp["kind"], "DisplayPort");
        assert_eq!(dp["requested_max_bpc"], 10);
        assert_eq!(dp["edid_cached"], true);
        assert_eq!(dp["crtc_id"], 31);
        assert!(dp["wire_bpc"].is_null());
        assert_eq!(dp["cached_modes"][0]["preferred"], true);
        assert_eq!(dp["cached_modes"][0]["hbr2_rgb10_dp2_fits"], true);
        assert_eq!(dp["cached_modes"][1]["hbr2_rgb10_dp2_fits"], false);
        assert_eq!(dp["cached_modes"][2]["interlaced"], true);
        assert_eq!(dp["cached_modes"][2]["hbr2_rgb10_dp2_fits"], false);
        println!("USB Rust cached KMS filter, modes and strict HBR2 capacity passed");
    }

    #[test]
    fn matches_libdrm_layout_and_rounds_crtc_refresh() {
        assert_eq!(size_of::<Vblank>(), 24);
        assert_eq!(offset_of!(VblankReply, microseconds), 16);
        assert_eq!(vblank_type(1), Some(3));
        assert_eq!(vblank_type(31), Some(63));
        assert_eq!(vblank_type(32), None);
        assert_eq!(size_of::<Version>(), 56);
        assert_eq!(offset_of!(Version, name), 16);
        assert_eq!(size_of::<Resources>(), 80);
        assert_eq!(offset_of!(Resources, crtcs), 24);
        assert_eq!(offset_of!(Resources, connectors), 40);
        assert_eq!(size_of::<Mode>(), 68);
        assert_eq!(size_of::<Crtc>(), 100);
        assert_eq!(offset_of!(Crtc, mode), 28);
        assert_eq!(size_of::<Encoder>(), 20);
        assert_eq!(size_of::<Connector>(), 88);
        assert_eq!(offset_of!(Connector, connection), 16);
        assert_eq!(size_of::<Properties>(), 24);
        assert_eq!(offset_of!(Properties, values), 16);
        assert_eq!(size_of::<Property>(), 88);
        assert_eq!(offset_of!(Property, name), 8);
        let mut mode = Mode {
            clock: 950_398, hdisplay: 3200, hsync_start: 0, hsync_end: 0, htotal: 3300, hskew: 0,
            vdisplay: 2136, vsync_start: 0, vsync_end: 0, vtotal: 2400, vscan: 0, vrefresh: 60, flags: 0,
            mode_type: 0, name: [0; 32],
        };
        assert_eq!(refresh(&mode), Some(120));
        mode.htotal = 0;
        assert_eq!(refresh(&mode), None);
    }
}
