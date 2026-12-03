// SPDX-License-Identifier: MIT

use super::{directories, file_row, number, ordered_entries, row, Report};
use crate::resource::{sample, sample_with_limit};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

impl Report {
    pub(super) fn gpu_device(&mut self, sys: &Path) {
        let devfreq = sys.join("class/devfreq");
        for name in directories(&devfreq, |_| true) {
            let provider = devfreq.join(name);
            if !provider.join("device/driver").canonicalize().ok()
                .is_some_and(|path| path.file_name().is_some_and(|name| name == "adreno"))
            {
                continue;
            }
            self.section("GPU runtime and residency", vec![
                file_row("Runtime state", &provider.join("device/power/runtime_status")),
                file_row("Active time (ms)", &provider.join("device/power/runtime_active_time")),
                file_row("Suspended time (ms)", &provider.join("device/power/runtime_suspended_time")),
                file_row("Frequency transition table", &provider.join("trans_stat")),
                row("Load measurement", "Frequency alone does not measure GPU utilization. Client counters appear only when DRM fdinfo exports them.", "available"),
            ]);
        }
    }

    pub(super) fn gpu_clients(&mut self, proc: &Path) {
        let uid = unsafe { libc::getuid() };
        let pids = directories(proc, |pid| pid.bytes().all(|byte| byte.is_ascii_digit())
            && fs::metadata(proc.join(pid)).is_ok_and(|meta| meta.uid() == uid));
        let mut scanned = 0;
        let mut rows = Vec::new();
        for pid in pids.into_iter().take(128) {
            if scanned >= 2048 || rows.len() >= 64 { break; }
            let process = proc.join(&pid);
            let handles = process.join("fd");
            let entries = ordered_entries(&handles, |_, path| !path.is_dir());
            let mut seen = HashSet::new();
            for entry in entries.into_iter().take(128) {
                if scanned >= 2048 || rows.len() >= 64 { break; }
                scanned += 1;
                let Ok(target) = fs::read_link(handles.join(&entry)) else { continue };
                let Ok(device) = target.strip_prefix("/dev/dri") else { continue };
                if device.as_os_str().is_empty() || device.components().any(|part| !matches!(part, Component::Normal(_))) {
                    continue;
                }
                let (document, _) = sample_with_limit(&process.join("fdinfo").join(entry), 16384);
                let values = document.lines().filter_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    (!key.is_empty()).then_some((key, value.trim()))
                }).collect::<BTreeMap<_, _>>();
                let Some(&id) = values.get("drm-client-id") else { continue };
                if !seen.insert(id.to_owned()) { continue; }
                let name = sample(&process.join("comm")).0;
                let label = format!("{} ({pid})", name.chars().take(80).collect::<String>());
                let mut data = Vec::new();
                for (key, value) in values {
                    if key.starts_with("drm-memory-") || key.starts_with("drm-resident-") {
                        data.push(format!("{key}: {value}"));
                    }
                    if key.starts_with("drm-engine-") && value.ends_with(" ns") && self.charts.len() < 64 {
                        let chart_id = format!("drm/{pid}/{id}/{key}");
                        self.counter(&chart_id, value.split(' ').next().and_then(number), 0.0000001);
                        self.chart(&chart_id, &format!("{label} / {key}"), "% of one engine", 0.0);
                        data.push(format!("{key}: {value}"));
                    }
                }
                if !data.is_empty() {
                    rows.push(row(&label, &data.join("\n"), "available"));
                }
            }
        }
        if rows.is_empty() {
            rows.push(row("Application GPU counters", "No readable DRM client counters for this user's running processes", "not-exported"));
        }
        self.section("Application GPU activity", rows);
    }
}
