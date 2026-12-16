// SPDX-License-Identifier: MIT

use super::{file_row, row, Report};
use crate::resource::{sample, Roots};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;

const LIMIT: usize = 2 * 1024 * 1024;
const FEATURES: [(&str, &str); 13] = [
    ("CONFIG_UCLAMP_TASK", "Task utilization clamps"),
    ("CONFIG_UCLAMP_TASK_GROUP", "Cgroup utilization clamps"),
    ("CONFIG_CFS_BANDWIDTH", "CPU quotas"),
    ("CONFIG_ZRAM", "Compressed RAM swap"),
    ("CONFIG_LRU_GEN", "Multi-generation LRU"),
    ("CONFIG_DAMON", "Data access monitoring"),
    ("CONFIG_BLK_DEV_THROTTLING", "Per-cgroup I/O limits"),
    ("CONFIG_SCHEDSTATS", "Scheduler statistics"),
    ("CONFIG_TASK_DELAY_ACCT", "Task delay accounting"),
    ("CONFIG_THERMAL_STATISTICS", "Cooling statistics"),
    ("CONFIG_CPU_IDLE_GOV_TEO", "TEO idle governor"),
    ("CONFIG_SCHED_CLASS_EXT", "sched_ext"),
    ("CONFIG_DEBUG_INFO_BTF", "BPF type information"),
];

#[link(name = "z")]
extern "C" {
    fn gzopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn gzread(file: *mut c_void, buffer: *mut c_void, count: c_uint) -> c_int;
    fn gzclose(file: *mut c_void) -> c_int;
}

fn decompress(path: &Path) -> Option<String> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let file = unsafe { gzopen(path.as_ptr(), c"rb".as_ptr()) };
    if file.is_null() { return None; }
    let mut result = Vec::new();
    let mut block = [0u8; 8192];
    let complete = loop {
        // zlib receives a live handle and a writable buffer of the stated size.
        let size = unsafe { gzread(file, block.as_mut_ptr().cast(), block.len() as c_uint) };
        if size <= 0 { break size == 0; }
        if result.len() + size as usize >= LIMIT { break false; }
        result.extend_from_slice(&block[..size as usize]);
    };
    let closed = unsafe { gzclose(file) };
    (complete && closed == 0).then(|| String::from_utf8_lossy(&result).into_owned())
}

#[derive(Default)]
struct Config {
    readable: bool,
    features: HashMap<&'static str, &'static str>,
}

impl Config {
    fn parse(document: &str) -> Self {
        let mut config = Self::default();
        for (name, value) in document.lines().filter_map(|line| line.split_once('=')) {
            if !name.starts_with("CONFIG_") { continue; }
            config.readable = true;
            if let Some((name, _)) = FEATURES.iter().find(|(known, _)| *known == name) {
                let value = match value {
                    "y" => "y",
                    "m" => "m",
                    _ => "n",
                };
                config.features.insert(*name, value);
            }
        }
        config
    }

    fn rows(&self) -> Vec<serde_json::Value> {
        FEATURES.iter().map(|(key, title)| {
            let (value, status) = match self.features.get(key).copied() {
                Some("y") => ("Compiled into this kernel", "available"),
                Some("m") => ("Compiled as a module; runtime provider must also be present", "module"),
                _ if !self.readable => ("Kernel configuration could not be read", "kernel-support-missing"),
                _ => ("Not compiled into this kernel", "kernel-support-missing"),
            };
            row(title, value, status)
        }).collect()
    }
}

impl Report {
    pub(super) fn capabilities(&mut self, roots: Roots<'_>, show_scheduler: bool) {
        static HOST_CONFIG: OnceLock<Config> = OnceLock::new();
        let rows = if roots.proc == Path::new("/proc") {
            HOST_CONFIG.get_or_init(|| decompress(&roots.proc.join("config.gz"))
                .map_or_else(Config::default, |text| Config::parse(&text))).rows()
        } else {
            Config::parse(&sample(&roots.proc.join("uke-test-config")).0).rows()
        };
        self.section("Kernel capabilities", rows);
        self.section("Application resource management", vec![
            file_row("Cgroup controllers", &roots.sys.join("fs/cgroup/cgroup.controllers")),
            row("Profile scope", "Only applications owned by this desktop user; global GPU limits affect every application.", "available"),
        ]);
        if show_scheduler {
            self.section("Experimental scheduler", vec![
                file_row("External scheduler state", &roots.sys.join("kernel/sched_ext/state")),
                row("Admission", "An external scheduler requires a qualified BPF program and explicit activation. No scheduler is started automatically.", "available"),
            ]);
        }
    }
}
