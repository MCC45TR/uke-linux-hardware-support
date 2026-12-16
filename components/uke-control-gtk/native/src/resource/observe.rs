// SPDX-License-Identifier: MIT

use super::{queue, sample, setting, spec, Roots};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;

mod capabilities;
mod graphics;
mod thermal;

#[derive(Default)]
struct Report {
    sections: Vec<Value>,
    metrics: Map<String, Value>,
    counters: Map<String, Value>,
    charts: Vec<Value>,
    controls: Vec<Value>,
}

fn number(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|value| (0.0..=9_007_199_254_740_991.0).contains(value))
}

fn fields(path: &Path, colon_separator: bool) -> Map<String, Value> {
    sample(path).0.lines().filter_map(|line| {
        let mut fields = line.split(|ch: char| ch.is_whitespace() || (colon_separator && ch == ':')).filter(|field| !field.is_empty());
        Some((fields.next()?.to_owned(), json!(number(fields.next()?))))
    }).collect()
}

fn row(title: &str, value: &str, status: &str) -> Value {
    json!({"title": title, "value": value, "status": status})
}

fn file_row(title: &str, path: &Path) -> Value {
    let (value, status) = sample(path);
    row(title, &value, status)
}

fn ordered_entries(path: &Path, includes: impl Fn(&str, &Path) -> bool) -> Vec<String> {
    let Ok(entries) = fs::read_dir(path) else { return Vec::new() };
    let mut names = entries.filter_map(Result::ok).filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        (!name.starts_with('.') && includes(&name, &entry.path())).then_some(name)
    }).collect::<Vec<_>>();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    names
}

fn directories(path: &Path, includes: impl Fn(&str) -> bool) -> Vec<String> {
    ordered_entries(path, |name, path| includes(name) && path.is_dir())
}

impl Report {
    fn section(&mut self, title: &str, rows: Vec<Value>) {
        if !rows.is_empty() {
            self.sections.push(json!({"title": title, "rows": rows}));
        }
    }

    fn chart(&mut self, id: &str, title: &str, unit: &str, maximum: f64) {
        self.charts.push(json!({"id": id, "title": title, "unit": unit, "maximum": maximum}));
    }

    fn counter(&mut self, id: &str, value: Option<f64>, scale: f64) {
        if let Some(value) = value {
            self.counters.insert(id.into(), json!({"value": value, "scale": scale}));
        }
    }

    fn controls(&mut self, ids: &[&str], roots: Roots<'_>) {
        self.controls.extend(ids.iter().map(|id| setting(id, roots))
            .filter(|value| value.as_object().is_some_and(|object| !object.is_empty())));
    }

    fn pressure(&mut self, proc: &Path, kind: &str) {
        let (data, status) = sample(&proc.join("pressure").join(kind));
        let mut rows = Vec::new();
        for line in data.lines() {
            let mut words = line.split_whitespace();
            let Some(scope) = words.next() else { continue };
            for (key, value) in words.filter_map(|word| word.split_once('=')) {
                if value.contains('=') { continue; }
                match key {
                    "avg10" => {
                        let id = format!("psi/{kind}/{scope}");
                        self.metrics.insert(id.clone(), json!(number(value)));
                        if rows.len() < 512 {
                            rows.push(row(&format!("{scope} / last 10 seconds"), &format!("{value} %"), "available"));
                        }
                        if scope == "some" {
                            self.chart(&id, &format!("{kind} pressure"), "%", 100.0);
                        }
                    }
                    "total" => self.counter(&format!("stall/{kind}/{scope}"), number(value), 0.0001),
                    _ => (),
                }
            }
        }
        if rows.is_empty() {
            rows.push(row("Pressure observations", "", if status == "available" { "invalid-value" } else { status }));
        }
        self.section(&format!("{kind} pressure"), rows);
    }

    fn memory(&mut self, roots: Roots<'_>) {
        let memory = fields(&roots.proc.join("meminfo"), true);
        let amount = |key| memory.get(key).and_then(Value::as_f64);
        let rows = ["MemTotal", "MemAvailable", "Cached", "Buffers", "SReclaimable", "Shmem", "SwapTotal", "SwapFree", "Dirty", "Writeback"]
            .into_iter().map(|key| match amount(key) {
                Some(value) => row(key, &format!("{:.1} MiB", value / 1024.0), "available"),
                None => row(key, "", "not-exported"),
            }).collect();
        for (id, first, second) in [("memory/used", "MemTotal", "MemAvailable"), ("memory/swap", "SwapTotal", "SwapFree")] {
            if let (Some(total), Some(available)) = (amount(first), amount(second)) {
                self.metrics.insert(id.into(), json!((total - available) / 1024.0));
            }
        }
        self.chart("memory/used", "Memory excluding available", "MiB", 0.0);
        self.chart("memory/swap", "Swap used", "MiB", 0.0);
        self.section("Memory", rows);
        self.pressure(roots.proc, "memory");

        let vm = fields(&roots.proc.join("vmstat"), false);
        for key in ["pgfault", "pgmajfault", "pswpin", "pswpout", "pgscan_kswapd", "pgscan_direct", "pgsteal_kswapd", "pgsteal_direct"] {
            self.counter(&format!("vm/{key}"), vm.get(key).and_then(Value::as_f64), 1.0);
        }
        self.chart("vm/pgmajfault", "Major faults", "faults/s", 0.0);
        self.chart("vm/pswpout", "Swap out", "pages/s", 0.0);
        let swaps = sample(&roots.proc.join("swaps")).0;
        let rows = swaps.lines().skip(1).filter_map(|line| {
            let mut fields = line.split_whitespace();
            let name = Path::new(fields.next()?).file_name()?.to_string_lossy();
            let (kind, size, used, priority) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
            Some(row(&format!("{name} / {kind}"), &format!("size {size} KiB; used {used} KiB; priority {priority}"), "available"))
        }).take(512).collect();
        self.section("Active swap backends", rows);

        let block = roots.sys.join("block");
        for name in directories(&block, |name| name.starts_with("zram")) {
            let device = block.join(&name);
            let mut rows = vec![file_row("Logical capacity (bytes)", &device.join("disksize")),
                file_row("Compression algorithms", &device.join("comp_algorithm"))];
            let (stats, _) = sample(&device.join("mm_stat"));
            let mut values = stats.split_whitespace();
            if let (Some(original), Some(compressed), Some(resident)) = (values.next(), values.next(), values.next()) {
                rows.extend([("Original data", original), ("Compressed data", compressed), ("Actual RAM cost", resident)]
                    .map(|(title, bytes)| row(title, &format!("{bytes} bytes"), "available")));
            }
            rows.push(file_row("Backing device", &device.join("backing_dev")));
            self.section(&name, rows);
        }
        self.controls(&["memory.swappiness", "memory.thp", "memory.ksm", "memory.mglru"], roots);
    }

    fn storage(&mut self, roots: Roots<'_>) {
        self.pressure(roots.proc, "io");
        let rows = if let Some(device) = queue(roots) {
            let name = device.file_name().unwrap_or_default().to_string_lossy();
            let rows = vec![
                row("Backing queue", &name, "available"),
                row("Scope", "All partitions and applications using this queue", "available"),
                file_row("Logical block size", &device.join("queue/logical_block_size")),
                file_row("Physical block size", &device.join("queue/physical_block_size")),
            ];
            let (data, _) = sample(&device.join("stat"));
            let stats = data.split_whitespace().take(11).collect::<Vec<_>>();
            if stats.len() == 11 {
                for (id, index, scale) in [("io/read", 2, 512.0 / 1_048_576.0), ("io/write", 6, 512.0 / 1_048_576.0),
                    ("io/read-ops", 0, 1.0), ("io/write-ops", 4, 1.0), ("io/read-ms", 3, 1.0), ("io/write-ms", 7, 1.0), ("io/busy", 9, 0.1)]
                {
                    self.counter(id, number(stats[index]), scale);
                }
                self.metrics.insert("io/in-flight".into(), json!(number(stats[8])));
            }
            for (id, title, unit) in [("io/read", "Storage reads", "MiB/s"), ("io/write", "Storage writes", "MiB/s"),
                ("io/read-latency", "Mean read completion time", "ms"), ("io/write-latency", "Mean write completion time", "ms")]
            {
                self.chart(id, title, unit, 0.0);
            }
            self.controls(&["storage.scheduler", "storage.read-ahead", "storage.requests", "storage.read-expire",
                "storage.write-expire", "storage.fifo-batch", "storage.writes-starved"], roots);
            rows
        } else {
            vec![row("Root filesystem backing queue", "", "ambiguous-or-not-exported")]
        };
        self.section("Root filesystem I/O", rows);
        let devfreq = roots.sys.join("class/devfreq");
        for name in directories(&devfreq, |name| name.contains("ufshc")) {
            let provider = devfreq.join(name);
            self.section("UFS controller", vec![file_row("Clock (Hz)", &provider.join("cur_freq")),
                file_row("Governor", &provider.join("governor"))]);
        }
    }

    fn cpu(&mut self, roots: Roots<'_>) {
        self.pressure(roots.proc, "cpu");
        let cpu = roots.sys.join("devices/system/cpu");
        self.section("CPU scheduling", vec![
            file_row("Idle governor", &cpu.join("cpuidle/current_governor_ro")),
            file_row("Available idle governors", &cpu.join("cpuidle/available_governors")),
            file_row("Energy-aware scheduling", &roots.proc.join("sys/kernel/sched_energy_aware")),
        ]);
        self.controls(&["cpu.idle-governor"], roots);

        let policies = cpu.join("cpufreq");
        for name in directories(&policies, |name| name.starts_with("policy")) {
            let policy = policies.join(&name);
            let mut rows = vec![file_row("Related CPUs", &policy.join("related_cpus")),
                file_row("Transition count", &policy.join("stats/total_trans"))];
            let (document, status) = sample(&policy.join("stats/time_in_state"));
            let states = document.lines().filter_map(|line| {
                let mut parts = line.split_whitespace();
                let rate = parts.next()?;
                let ticks = parts.next()?.parse::<u64>().ok()?;
                parts.next().is_none().then_some((rate, ticks))
            }).collect::<Vec<_>>();
            let total = states.iter().map(|(_, ticks)| u128::from(*ticks)).sum::<u128>().max(1) as f64;
            if states.is_empty() {
                rows.push(row("Frequency residency", "", status));
            }
            rows.extend(states.into_iter().take(510).map(|(rate, ticks)| {
                row(&format!("{rate} kHz"), &format!("{:.1} % since statistics reset", ticks as f64 * 100.0 / total), "available")
            }));
            self.section(&format!("{name} frequency residency"), rows);
            for key in ["rate_limit_us", "up_threshold", "sampling_rate", "sampling_down_factor", "freq_step", "down_threshold"] {
                let id = format!("cpu.{name}.{key}");
                if spec(&id, roots).is_some_and(|setting| setting.path.exists()) {
                    self.controls(&[&id], roots);
                }
            }
        }

        let mut idle = Vec::new();
        for name in directories(&cpu, |name| name.strip_prefix("cpu").is_some_and(|id| {
            !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
        })) {
            let states = cpu.join(&name).join("cpuidle");
            for state in directories(&states, |name| name.starts_with("state")) {
                if idle.len() >= 512 { break; }
                let path = states.join(state);
                let read = |entry| sample(&path.join(entry)).0;
                idle.push(row(&format!("{name} / {}", read("name")),
                    &format!("entries {}; residency {} µs; exit latency {} µs; disabled {}",
                        read("usage"), read("time"), read("latency"), read("disable")), "available"));
            }
        }
        self.section("CPU idle states", idle);
        self.section("Scheduler accounting", vec![
            file_row("Scheduler statistics", &roots.proc.join("sys/kernel/sched_schedstats")),
            file_row("Task delay accounting", &roots.proc.join("sys/kernel/task_delayacct")),
        ]);
    }
}

pub fn snapshot(domain: &str, roots: Roots<'_>) -> Value {
    let mut report = Report::default();
    let all = matches!(domain, "manager-overview" | "diagnostics");
    if all || domain == "memory" { report.memory(roots); }
    if all || domain == "storage" { report.storage(roots); }
    if all || domain == "cpu" { report.cpu(roots); }
    if all || domain == "gpu" { report.gpu_device(roots.sys); }
    if domain == "gpu" { report.gpu_clients(roots.proc); }
    if all || domain == "thermal" { report.thermal(roots.sys); }
    if all || domain == "profiles" { report.capabilities(roots, all); }
    json!({"sections": report.sections, "metrics": report.metrics, "counters": report.counters, "charts": report.charts, "controls": report.controls})
}
