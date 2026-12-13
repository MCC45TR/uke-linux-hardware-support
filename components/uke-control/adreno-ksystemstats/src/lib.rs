// SPDX-License-Identifier: MIT

use std::cell::RefCell;
use std::ffi::{c_char, c_void, CStr, CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

mod stats {
    include!(env!("UKE_ADRENO_STATS_SOURCE"));
}

const DEFAULT_DEVFREQ: &str = "/sys/class/devfreq";
const GROUP: &CStr = c"adreno";
const LABEL: &CStr = c"Adreno GPU";

// The C++ entry point only translates these calls into the KSysGuard API.
#[repr(C)]
pub struct SensorApi {
    group: extern "C" fn(*mut c_void, *const c_char, *const c_char) -> *mut c_void,
    object: extern "C" fn(*mut c_void, *const c_char, *const c_char) -> *mut c_void,
    property: extern "C" fn(*mut c_void, &Property) -> *mut c_void,
    subscribed: extern "C" fn(NonNull<c_void>) -> bool,
    publish: extern "C" fn(NonNull<c_void>, f64),
}

#[repr(u8)]
enum Unit {
    Percent = 1,
    MegaHertz = 2,
}

#[repr(C)]
struct Property {
    id: *const c_char,
    name: *const c_char,
    description: *const c_char,
    initial: f64,
    unit: Unit,
    range: bool,
    minimum: f64,
    maximum: f64,
}

fn activity_property() -> Property {
    Property {
        id: c"usage".as_ptr(),
        name: c"GPU activity".as_ptr(),
        description: c"Completed GPU execution time across all clients divided by monotonic elapsed time. Long jobs are counted when retired; the display is capped at 100%.".as_ptr(),
        initial: f64::NAN,
        unit: Unit::Percent,
        range: true,
        minimum: 0.0,
        maximum: 100.0,
    }
}

fn frequency_property() -> Property {
    Property {
        id: c"coreFrequency".as_ptr(),
        name: c"GPU frequency".as_ptr(),
        description: c"Driver-reported devfreq frequency; this is not a power measurement.".as_ptr(),
        initial: f64::NAN,
        unit: Unit::MegaHertz,
        range: false,
        minimum: 0.0,
        maximum: 0.0,
    }
}

struct Sensors {
    index: usize,
    activity: NonNull<c_void>,
    frequency: NonNull<c_void>,
}

pub struct Runtime {
    api: &'static SensorApi,
    provider: RefCell<stats::Provider>,
    sensors: Vec<Sensors>,
}

/// # Safety
/// The adapter provides a live host, callbacks that copy the metadata strings,
/// a static API table, and an optional valid C string for a fixture path.
#[no_mangle]
pub unsafe extern "C" fn uke_adreno_create(
    host: *mut c_void,
    api: *const SensorApi,
    devfreq: *const c_char,
) -> *mut Runtime {
    let Some(api) = (unsafe { api.as_ref() }) else {
        return ptr::null_mut();
    };
    if host.is_null() {
        return ptr::null_mut();
    }
    let group = (api.group)(host, GROUP.as_ptr(), LABEL.as_ptr());
    if group.is_null() {
        return ptr::null_mut();
    }
    let root = if devfreq.is_null() {
        Path::new(DEFAULT_DEVFREQ)
    } else {
        Path::new(OsStr::from_bytes(unsafe { CStr::from_ptr(devfreq) }.to_bytes()))
    };
    let Ok(provider) = stats::Provider::discover(root) else {
        // Keep the KDE container advertised when sysfs is inaccessible.
        return ptr::null_mut();
    };
    let mut sensors = Vec::with_capacity(provider.count());
    for index in 0..provider.count() {
        let Ok(id) = CString::new(format!("gpu{index}")) else {
            continue;
        };
        let object = (api.object)(group, id.as_ptr(), LABEL.as_ptr());
        if object.is_null() {
            continue;
        }
        let activity = NonNull::new((api.property)(object, &activity_property()));
        let frequency = NonNull::new((api.property)(object, &frequency_property()));
        if let (Some(activity), Some(frequency)) = (activity, frequency) {
            sensors.push(Sensors { index, activity, frequency });
        }
    }
    Box::into_raw(Box::new(Runtime { api, provider: RefCell::new(provider), sensors }))
}

/// # Safety
/// The adapter calls this on the owning Qt thread with its live runtime handle.
/// The Qt sensor children remain valid throughout the update.
#[no_mangle]
pub unsafe extern "C" fn uke_adreno_update(runtime: *const Runtime) {
    let Some(runtime) = (unsafe { runtime.as_ref() }) else {
        return;
    };
    // A Qt signal emitted during publication may synchronously re-enter update.
    let Ok(mut provider) = runtime.provider.try_borrow_mut() else {
        return;
    };
    for sensors in &runtime.sensors {
        let activity = (runtime.api.subscribed)(sensors.activity);
        let frequency = (runtime.api.subscribed)(sensors.frequency);
        let (rate, clock) = provider.sample(sensors.index, activity, frequency);
        if activity {
            (runtime.api.publish)(sensors.activity, rate.unwrap_or(f64::NAN));
        }
        if frequency {
            (runtime.api.publish)(sensors.frequency, clock.unwrap_or(f64::NAN));
        }
    }
}

/// # Safety
/// The adapter destroys its handle once on the owning thread after updates end.
#[no_mangle]
pub unsafe extern "C" fn uke_adreno_destroy(runtime: *mut Runtime) {
    if !runtime.is_null() {
        drop(unsafe { Box::from_raw(runtime) });
    }
}

#[no_mangle]
pub extern "C" fn uke_adreno_name() -> *const c_char {
    c"uke-adreno".as_ptr()
}
