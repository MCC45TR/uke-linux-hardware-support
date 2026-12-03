// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{self, NonNull};

const BACKEND: &CStr = c"/usr/lib64/spa-0.2/aec/libspa-aec-webrtc.so";
const AEC_INTERFACE: &CStr = c"Spa:Pointer:Interface:Audio:AEC";
const SAMPLE_RATE: u32 = 48_000;
const FRAMES: usize = 480;
const F32_PLANAR: u32 = 0x206;
const MONO: u32 = 2;
const FRONT_LEFT: u32 = 3;
const FRONT_RIGHT: u32 = 4;

#[repr(C)]
struct DictItem {
    key: *const c_char,
    value: *const c_char,
}

#[repr(C)]
struct Dict {
    flags: u32,
    length: u32,
    items: *const DictItem,
}

#[repr(C)]
struct RawAudio {
    format: u32,
    flags: u32,
    rate: u32,
    channels: u32,
    positions: [u32; 64],
}

impl RawAudio {
    fn new(positions: &[u32]) -> Self {
        let mut info = Self { format: F32_PLANAR, flags: 0, rate: SAMPLE_RATE, channels: positions.len() as u32, positions: [0; 64] };
        info.positions[..positions.len()].copy_from_slice(positions);
        info
    }
}

type InitFactory = unsafe extern "C" fn(*const Factory, *mut Handle, *const Dict, *const c_void, u32) -> c_int;
type GetFactorySize = unsafe extern "C" fn(*const Factory, *const Dict) -> usize;
type GetInterface = unsafe extern "C" fn(*mut Handle, *const c_char, *mut *mut c_void) -> c_int;
type Clear = unsafe extern "C" fn(*mut Handle) -> c_int;
type EnumerateFactory = unsafe extern "C" fn(*mut *const Factory, *mut u32) -> c_int;
type InitAec = unsafe extern "C" fn(*mut c_void, *const Dict, *mut RawAudio, *mut RawAudio, *mut RawAudio) -> c_int;
type RunAec = unsafe extern "C" fn(*mut c_void, *mut *const f32, *mut *const f32, *mut *mut f32, u32) -> c_int;

#[repr(C)]
struct Factory {
    version: u32,
    name: *const c_char,
    info: *const Dict,
    get_size: Option<GetFactorySize>,
    init: Option<InitFactory>,
    enum_interface_info: *const c_void,
}

#[repr(C)]
struct Handle {
    version: u32,
    get_interface: Option<GetInterface>,
    clear: Option<Clear>,
}

#[repr(C)]
struct Interface {
    kind: *const c_char,
    version: u32,
    functions: *const AecMethods,
    data: *mut c_void,
}

#[repr(C)]
struct Aec {
    interface: Interface,
    name: *const c_char,
    info: *const Dict,
    latency: *const c_char,
}

#[repr(C)]
struct AecMethods {
    version: u32,
    add_listener: *const c_void,
    init: *const c_void,
    run: Option<RunAec>,
    set_props: *const c_void,
    activate: *const c_void,
    deactivate: *const c_void,
    enum_props: *const c_void,
    get_params: *const c_void,
    set_params: *const c_void,
    init2: Option<InitAec>,
}

struct Library(NonNull<c_void>);

impl Drop for Library {
    fn drop(&mut self) { unsafe { libc::dlclose(self.0.as_ptr()); } }
}

struct Storage(NonNull<c_void>);

impl Drop for Storage {
    fn drop(&mut self) { unsafe { libc::free(self.0.as_ptr()); } }
}

struct Initialized(NonNull<Handle>);

impl Drop for Initialized {
    fn drop(&mut self) {
        let handle = self.0.as_ptr();
        if let Some(clear) = unsafe { (*handle).clear } { unsafe { clear(handle); } }
    }
}

fn decision(runnable: bool, reason: &str) -> Value {
    let mut result = json!({"engine":"webrtc","input":"synthetic_memory_only","acoustic_acceptance":"not_measured",
        "runnable":runnable,"reason":reason});
    if runnable { result["processed_frames"] = json!(48_000); }
    result
}

pub fn available() -> bool { unsafe { libc::access(BACKEND.as_ptr(), libc::R_OK) == 0 } }

pub fn verify() -> Result<Value, String> {
    let refused = |reason| Ok(decision(false, reason));
    // The distribution-provided backend is loaded from its fixed absolute path.
    let Some(library) = NonNull::new(unsafe { libc::dlopen(BACKEND.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) }) else {
        return refused("backend_load_failed");
    };
    let library = Library(library);
    let Some(symbol) = NonNull::new(unsafe { libc::dlsym(library.0.as_ptr(), c"spa_handle_factory_enum".as_ptr()) }) else {
        return refused("backend_factory_missing");
    };
    // The symbol and C signature come from spa/support/plugin.h.
    let enumerate = unsafe { std::mem::transmute::<*mut c_void, EnumerateFactory>(symbol.as_ptr()) };
    let mut factory = ptr::null();
    let mut index = 0;
    if unsafe { enumerate(&mut factory, &mut index) } <= 0 || factory.is_null() {
        return refused("backend_factory_missing");
    }
    let Some(get_size) = (unsafe { (*factory).get_size }) else { return refused("invalid_backend_size") };
    let bytes = unsafe { get_size(factory, ptr::null()) };
    if !(std::mem::size_of::<Handle>()..=16 * 1024 * 1024).contains(&bytes) {
        return refused("invalid_backend_size");
    }
    let storage = Storage(NonNull::new(unsafe { libc::calloc(1, bytes) }).ok_or("Speech verification memory unavailable")?);
    let handle = storage.0.cast::<Handle>();
    let Some(init) = (unsafe { (*factory).init }) else { return refused("backend_initialization_failed") };
    if unsafe { init(factory, handle.as_ptr(), ptr::null(), ptr::null(), 0) } < 0 {
        return refused("backend_initialization_failed");
    }
    let initialized = Initialized(handle);
    let mut raw = ptr::null_mut();
    let Some(get_interface) = (unsafe { initialized.0.as_ref().get_interface }) else { return refused("aec_interface_missing") };
    if unsafe { get_interface(handle.as_ptr(), AEC_INTERFACE.as_ptr(), &mut raw) } < 0 || raw.is_null() {
        return refused("aec_interface_missing");
    }
    let aec = unsafe { &*raw.cast::<Aec>() };
    if aec.name.is_null() || unsafe { CStr::from_ptr(aec.name) } != c"webrtc" {
        return refused("aec_interface_missing");
    }
    let methods = aec.interface.functions;
    // Check the common version prefix before accessing an init2 slot from revision three.
    if methods.is_null() || unsafe { methods.cast::<u32>().read() } < 3 {
        return refused("aec_configuration_failed");
    }
    let methods = unsafe { &*methods };
    let Some(init) = methods.init2 else { return refused("aec_configuration_failed") };
    let Some(run) = methods.run else { return refused("aec_processing_failed") };
    let args = [
        DictItem { key: c"webrtc.high_pass_filter".as_ptr(), value: c"true".as_ptr() },
        DictItem { key: c"webrtc.noise_suppression".as_ptr(), value: c"true".as_ptr() },
        DictItem { key: c"webrtc.gain_control".as_ptr(), value: c"false".as_ptr() },
    ];
    let dict = Dict { flags: 0, length: args.len() as u32, items: args.as_ptr() };
    let mut capture = RawAudio::new(&[MONO]);
    let mut output = RawAudio::new(&[MONO]);
    let mut reference = RawAudio::new(&[FRONT_LEFT, FRONT_RIGHT]);
    // The Fedora WebRTC plugin's implementation takes capture, output and reference, in that order.
    if unsafe { init(aec.interface.data, &dict, &mut capture, &mut output, &mut reference) } < 0 {
        return refused("aec_configuration_failed");
    }
    if [capture.channels, output.channels, reference.channels] != [1, 1, 2]
        || [capture.rate, output.rate, reference.rate] != [SAMPLE_RATE; 3]
    {
        return refused("backend_changed_the_buffer_contract");
    }

    let mut input = [0.0f32; FRAMES];
    let left = [0.0f32; FRAMES];
    let right = [0.0f32; FRAMES];
    let mut processed = [0.0f32; FRAMES];
    let mut unexpected = [0.0f32; FRAMES];
    let mut signal_energy = 0.0;
    let mut input_energy = 0.0;
    let mut output_energy = 0.0;
    for block in 0..100 {
        for (frame, sample) in input.iter_mut().enumerate() {
            let time = (block * FRAMES + frame) as f64 / f64::from(SAMPLE_RATE);
            *sample = if block < 20 {
                (0.05 * ((1884.955592 * time).sin() + 0.5 * (4209.734156 * time).sin())) as f32
            } else { 0.05 };
        }
        processed.fill(f32::NAN);
        unexpected.fill(f32::NAN);
        let mut record = [input.as_ptr()];
        let mut render = [left.as_ptr(), right.as_ptr()];
        let mut output = [processed.as_mut_ptr(), unexpected.as_mut_ptr()];
        if unsafe { run(aec.interface.data, record.as_mut_ptr(), render.as_mut_ptr(), output.as_mut_ptr(), FRAMES as u32) } < 0 {
            return refused("aec_processing_failed");
        }
        if unexpected.iter().any(|sample| !sample.is_nan()) {
            return refused("backend_output_contract_mismatch");
        }
        for value in processed {
            if !value.is_finite() || value.abs() > 1.0 {
                return refused("invalid_backend_output");
            }
            if block >= 80 { output_energy += f64::from(value) * f64::from(value); }
            if block < 20 { signal_energy += f64::from(value) * f64::from(value); }
        }
        if block >= 80 { input_energy += FRAMES as f64 * 0.05 * 0.05; }
    }
    if signal_energy < 1e-6 { return refused("backend_discarded_the_signal"); }
    if output_energy >= input_energy * 0.1 { return refused("high_pass_response_missing"); }
    Ok(decision(true, "backend_processed_finite_synthetic_frames_and_removed_dc"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn preserves_the_pipewire_method_and_buffer_layouts() {
        assert_eq!(size_of::<RawAudio>(), 272);
        assert_eq!(offset_of!(RawAudio, positions), 16);
        assert_eq!(size_of::<Factory>(), 48);
        assert_eq!(offset_of!(Factory, init), 32);
        assert_eq!(size_of::<Handle>(), 24);
        assert_eq!(offset_of!(Interface, functions), 16);
        assert_eq!(size_of::<Aec>(), 56);
        assert_eq!(offset_of!(Aec, name), 32);
        assert_eq!(size_of::<AecMethods>(), 88);
        assert_eq!(offset_of!(AecMethods, run), 24);
        assert_eq!(offset_of!(AecMethods, init2), 80);
    }
}
