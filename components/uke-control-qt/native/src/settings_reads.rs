// SPDX-License-Identifier: MIT

use serde_json::Value;
use std::collections::VecDeque;
use std::ffi::{c_char, CStr, CString};
use std::ptr;

const MAX_CONTEXT: usize = 4096;

#[derive(Default)]
pub struct Reads {
    pending: VecDeque<CString>,
    current: Option<CString>,
}

#[repr(C)]
pub struct Refresh {
    inventory: bool,
    monitor: bool,
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Source {
    Idle,
    Running,
    Catalog,
    Kernel,
    Refused,
}

#[repr(C)]
pub struct Selection {
    source: Source,
    id: *const c_char,
}

impl Reads {
    fn refresh(&mut self, context: &Value) -> Refresh {
        self.clear();
        let topic = context["topic"].as_str().unwrap_or_default();
        let live_inventory = topic == "about" && context["simulation"] != true;
        if !live_inventory {
            let cached = context["cached"].as_array().map_or(&[][..], Vec::as_slice);
            self.pending.extend(context["reads"].as_array().into_iter().flatten().filter_map(Value::as_str)
                .filter(|id| !id.is_empty() && (topic != "about" || !cached.iter().any(|value| value.as_str() == Some(*id))))
                .filter_map(|id| CString::new(id).ok()));
        }
        Refresh {
            inventory: live_inventory && context["inventoryKnown"] != true,
            monitor: crate::monitoring::supports_page(topic),
        }
    }

    fn next(&mut self) -> Selection {
        if self.current.is_some() {
            return Selection { source: Source::Running, id: ptr::null() };
        }
        let Some(id) = self.pending.pop_front() else {
            return Selection { source: Source::Idle, id: ptr::null() };
        };
        let source = match id.to_str() {
            Ok(id) if id.starts_with("kernel.") => Source::Kernel,
            Ok(id) if crate::client::parameterless_observation(id) => Source::Catalog,
            _ => Source::Refused,
        };
        self.current = Some(id);
        Selection { source, id: self.current_id() }
    }

    fn current_id(&self) -> *const c_char {
        self.current.as_deref().map_or(c"".as_ptr(), CStr::as_ptr)
    }

    fn busy(&self) -> bool {
        self.current.is_some() || !self.pending.is_empty()
    }

    fn clear(&mut self) {
        self.pending.clear();
        self.current = None;
    }

    fn finish(&mut self, id: &CStr) -> bool {
        if self.current.as_deref() != Some(id) {
            return false;
        }
        self.current = None;
        true
    }

    fn charging_sources(&mut self) {
        for id in [c"battery.protocol", c"kernel.charging-observations"] {
            if self.pending.iter().all(|queued| queued.as_c_str() != id) {
                self.pending.push_back(id.to_owned());
            }
        }
    }

    fn display_plan(&mut self, depth: i32, usb_page: bool) -> bool {
        if !usb_page || self.busy() {
            return false;
        }
        let action = match depth {
            8 => c"display.plan-rgb8",
            10 => c"display.plan-rgb10",
            _ => return false,
        };
        self.pending.push_back(action.to_owned());
        true
    }

    fn display_resources(&mut self, simulation: bool, restricted: bool, display_page: bool) -> bool {
        if simulation || restricted || self.busy() || !display_page {
            return false;
        }
        self.pending.push_back(c"kernel.display-resources".to_owned());
        true
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_new() -> *mut Reads {
    Box::into_raw(Box::new(Reads::default()))
}

/// # Safety
/// Drop the handle once after its last use.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_reads_drop(reads: *mut Reads) {
    if !reads.is_null() {
        drop(unsafe { Box::from_raw(reads) });
    }
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_reads_refresh(reads: &mut Reads, document: *const u8, length: usize) -> Refresh {
    if document.is_null() || length > MAX_CONTEXT {
        reads.clear();
        return Refresh { inventory: false, monitor: false };
    }
    let context = serde_json::from_slice(unsafe { std::slice::from_raw_parts(document, length) })
        .unwrap_or(Value::Null);
    reads.refresh(&context)
}

/// The returned ID is borrowed until the next change to the queue.
#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_next(reads: &mut Reads) -> Selection {
    reads.next()
}

/// The returned ID is borrowed until the next change to the queue.
#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_current(reads: &Reads) -> *const c_char {
    reads.current_id()
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_busy(reads: &Reads) -> bool {
    reads.busy()
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_clear(reads: &mut Reads) {
    reads.clear();
}

/// # Safety
/// A non-null ID points to a readable NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_reads_waiting(reads: &Reads, id: *const c_char) -> bool {
    if id.is_null() {
        return false;
    }
    let id = unsafe { CStr::from_ptr(id) };
    reads.pending.iter().any(|queued| queued.as_c_str() == id)
}

/// # Safety
/// A non-null ID points to a readable NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_settings_reads_finish(reads: &mut Reads, id: *const c_char) -> bool {
    !id.is_null() && reads.finish(unsafe { CStr::from_ptr(id) })
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_charging_sources(reads: &mut Reads) {
    reads.charging_sources();
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_display(reads: &mut Reads, simulation: bool, restricted: bool, display_page: bool) -> bool {
    reads.display_resources(simulation, restricted, display_page)
}

#[no_mangle]
pub extern "C" fn uke_qt_settings_reads_display_plan(reads: &mut Reads, depth: i32, usb_page: bool) -> bool {
    reads.display_plan(depth, usb_page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wiring_change_refreshes_pending_source_reads_at_most_once() {
        let mut queue = Reads::default();
        queue.charging_sources();
        assert_eq!(queue.next().source, Source::Catalog);
        assert!(!queue.finish(c"kernel.charging-observations"));
        queue.charging_sources();
        queue.charging_sources();
        assert!(queue.finish(c"battery.protocol"));
        assert_eq!(queue.next().source, Source::Kernel);
        assert!(queue.finish(c"kernel.charging-observations"));
        assert_eq!(queue.next().source, Source::Catalog);
        assert!(queue.finish(c"battery.protocol"));
        assert!(!queue.busy());
    }

    #[test]
    fn sequences_settings_reads_and_rejects_unrelated_completions() {
        let mut queue = Reads::default();
        let refresh = queue.refresh(&json!({
            "topic":"memory","reads":["overview.workload","kernel.dock","boot.set-slot"],
        }));
        assert!(refresh.monitor && !refresh.inventory);
        assert_eq!(queue.next().source, Source::Catalog);
        assert_eq!(queue.next().source, Source::Running);
        assert!(!queue.finish(c"kernel.dock"));
        assert!(queue.finish(c"overview.workload"));
        assert_eq!(queue.next().source, Source::Kernel);
        assert!(queue.finish(c"kernel.dock"));
        assert_eq!(queue.next().source, Source::Refused);
        assert!(queue.finish(c"boot.set-slot"));
        assert!(!queue.busy());
    }

    #[test]
    fn display_plan_selects_only_requested_depth_and_is_demand_based() {
        let mut queue = Reads::default();
        assert!(!queue.display_plan(8, false));
        assert!(!queue.display_plan(9, true));
        assert!(!queue.busy());
        for (depth, id) in [(8, c"display.plan-rgb8"), (10, c"display.plan-rgb10")] {
            assert!(queue.display_plan(depth, true));
            assert!(!queue.display_plan(depth, true));
            let result = queue.next();
            assert_eq!(result.source, Source::Catalog);
            assert_eq!(unsafe { CStr::from_ptr(result.id) }, id);
            assert!(queue.finish(id));
            assert!(!queue.busy());
        }
    }

    #[test]
    fn keeps_inventory_demand_based_and_limits_display_resource_reads() {
        let mut queue = Reads::default();
        let live = json!({"topic":"about","reads":["hardware.status"]});
        assert!(queue.refresh(&live).inventory);
        assert!(!queue.busy());
        let cached = json!({"topic":"about","simulation":true,"reads":["hardware.status"],"cached":["hardware.status"]});
        assert!(!queue.refresh(&cached).inventory);
        assert!(!queue.busy());
        assert!(!queue.display_resources(true, false, true));
        assert!(!queue.display_resources(false, true, true));
        assert!(!queue.display_resources(false, false, false));
        assert!(queue.display_resources(false, false, true));
        assert!(!queue.display_resources(false, false, true));
        assert_eq!(queue.next().source, Source::Kernel);
        queue.clear();
        assert!(!queue.finish(c"kernel.display-resources"));
        assert!(!queue.busy());
    }
}
