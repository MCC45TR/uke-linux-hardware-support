// SPDX-License-Identifier: MIT

pub mod kernel_abi;
pub mod actions;
mod charge_thresholds;
pub mod offline_boot;
#[cfg(feature = "backend")]
pub mod offline_charge;
#[cfg(feature = "backend")]
pub mod arguments;
#[cfg(feature = "backend")]
pub mod audio_monitor;
#[cfg(feature = "backend")]
pub mod battery;
#[cfg(feature = "backend")]
pub mod battery_collector;
#[cfg(feature = "backend")]
mod battery_model;
#[cfg(feature = "backend")]
mod battery_observer_policy;
#[cfg(feature = "backend")]
mod battery_pd_contract;
#[cfg(feature = "backend")]
mod battery_provider;
#[cfg(feature = "backend")]
mod block;
#[cfg(feature = "backend")]
pub mod boot;
#[cfg(feature = "backend")]
pub mod boot_notice;
#[cfg(feature = "backend")]
mod cadence;
#[cfg(feature = "backend")]
pub mod brightness_curve;
#[cfg(feature = "backend")]
mod bus;
#[cfg(feature = "backend")]
pub mod cdc;
#[cfg(feature = "backend")]
pub mod cec;
#[cfg(feature = "backend")]
pub mod charge;
#[cfg(feature = "backend")]
mod charge_night;
#[cfg(feature = "backend")]
pub mod charge_backend;
#[cfg(feature = "backend")]
mod qualification_record;
#[cfg(feature = "backend")]
mod sha256;
#[cfg(feature = "backend")]
pub mod charge_notice;
#[cfg(feature = "backend")]
pub mod charge_preview;
#[cfg(feature = "backend")]
mod collection;
#[cfg(feature = "backend")]
pub mod cvt;
#[cfg(feature = "backend")]
pub mod desktop;
#[cfg(feature = "backend")]
pub mod touchpad;
#[cfg(feature = "backend")]
pub mod diagnostic;
#[cfg(feature = "backend")]
mod diagnostic_events;
#[cfg(feature = "backend")]
mod diagnostic_jobs;
#[cfg(feature = "backend")]
pub mod display;
#[cfg(feature = "backend")]
pub mod dock;
#[cfg(feature = "backend")]
mod drm;
#[cfg(any(feature = "backend", feature = "display-cadence"))]
mod drm_abi;
#[cfg(feature = "display-cadence")]
pub mod display_cadence;
#[cfg(feature = "backend")]
pub mod firmware;
#[cfg(feature = "backend")]
pub mod managed_firmware;
#[cfg(feature = "backend")]
pub mod front_color;
#[cfg(feature = "backend")]
pub mod hardware;
#[cfg(feature = "backend")]
pub mod hdr_convert;
#[cfg(feature = "backend")]
pub mod help;
#[cfg(feature = "backend")]
pub mod io_budget;
#[cfg(feature = "backend")]
pub mod cpu_boost;
#[cfg(feature = "backend")]
pub mod mobile;
#[cfg(feature = "backend")]
pub mod pm_qos;
#[cfg(feature = "backend")]
pub mod thp;
#[cfg(feature = "backend")]
pub mod install_profile;
#[cfg(feature = "backend")]
pub mod super_swap;
#[cfg(feature = "backend")]
pub mod iris_record;
#[cfg(feature = "backend")]
pub mod layout;
#[cfg(feature = "backend")]
pub mod led_broker;
#[cfg(feature = "backend")]
mod led_pattern;
#[cfg(feature = "backend")]
pub mod led_notifications;
#[cfg(feature = "backend")]
pub mod lights;
#[cfg(feature = "backend")]
pub mod link;
#[cfg(feature = "backend")]
mod login;
#[cfg(feature = "backend")]
mod media_output;
#[cfg(feature = "backend")]
mod media_screen;
#[cfg(feature = "backend")]
mod media_signals;
#[cfg(feature = "backend")]
pub mod microphone;
#[cfg(feature = "backend")]
mod microphone_engine;
#[cfg(feature = "backend")]
mod microphone_graph;
#[cfg(feature = "backend")]
pub mod motion;
#[cfg(feature = "backend")]
pub mod nfc;
pub mod output;
#[cfg(feature = "backend")]
pub mod packages;
pub mod pen_dock;
#[cfg(feature = "backend")]
pub mod overview;
#[cfg(feature = "backend")]
pub mod plasma;
#[cfg(feature = "backend")]
pub mod plymouth;
#[cfg(feature = "backend")]
pub mod restart;
#[cfg(feature = "backend")]
pub mod pogo_desktop;
#[cfg(any(all(test, feature = "backend"), feature = "pogo-auth-runtime"))]
pub mod pogo_auth;
#[cfg(feature = "backend")]
pub mod power_profile_ready;
pub mod kernel_update;
#[cfg(feature = "backend")]
pub mod o82_color;
pub mod adreno_stats;
mod board;
pub mod process;
pub mod speaker_preflight;
#[cfg(feature = "backend")]
pub mod report;
#[cfg(feature = "backend")]
pub mod refresh;
#[cfg(feature = "backend")]
pub mod resize;
#[cfg(feature = "backend")]
pub mod rollback;
#[cfg(feature = "backend")]
pub mod root_capacity;
#[cfg(feature = "backend")]
pub mod roots;
#[cfg(feature = "backend")]
pub mod rpm_unit_migration;
#[cfg(feature = "backend")]
mod sensor_proxy;
#[cfg(feature = "backend")]
pub mod selinux_abi;
#[cfg(feature = "backend")]
pub mod sensors;
#[cfg(feature = "backend")]
mod service_event;
#[cfg(feature = "backend")]
pub mod speaker_orientation;
#[cfg(feature = "backend")]
pub mod setup_cdc;
#[cfg(feature = "backend")]
mod signals;
#[cfg(feature = "backend")]
pub mod ssc;
mod state;
mod strict_json;
#[cfg(feature = "backend")]
pub mod swap;
#[cfg(feature = "backend")]
mod sysfs;
#[cfg(feature = "backend")]
pub mod test_commands;
pub mod tui;
#[cfg(feature = "backend")]
pub mod typec;
#[cfg(feature = "backend")]
pub mod torch;
#[cfg(feature = "backend")]
pub mod touch_test;
#[cfg(feature = "backend")]
pub mod usb;
#[cfg(feature = "backend")]
pub mod usb_port;
#[cfg(feature = "backend")]
mod usb_inhibit;
#[cfg(feature = "backend")]
pub mod usb_gadget;
#[cfg(feature = "backend")]
pub mod uvc_webcam;
#[cfg(feature = "backend")]
pub mod update_status;
#[cfg(feature = "backend")]
pub mod vrr;
#[cfg(feature = "backend")]
pub mod wake;
pub mod wifi;

#[cfg(feature = "backend")]
fn monotonic_ns(clock: libc::clockid_t) -> Result<u64, String> {
    let mut now = std::mem::MaybeUninit::<libc::timespec>::uninit();
    // clock_gettime initializes the timespec on success.
    if unsafe { libc::clock_gettime(clock, now.as_mut_ptr()) } != 0 {
        return Err("Monotonic clock unavailable".into());
    }
    let now = unsafe { now.assume_init() };
    Ok(now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64)
}
