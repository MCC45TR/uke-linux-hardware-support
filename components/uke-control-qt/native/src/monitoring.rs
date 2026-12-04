// SPDX-License-Identifier: MIT

use crate::task_io::Events;
use crate::timeline::Timeline;
use ashpd::zbus::{zvariant::OwnedValue, Connection};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, VecDeque};
use std::ffi::{c_char, CStr, CString};
use std::io;
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};

mod session;

const MAX_DOCUMENT: usize = 2 * 1024 * 1024;
const POWER_PROFILE_TIMEOUT: Duration = Duration::from_millis(750);
const RECENT_EVENTS: usize = 100;

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum EventKind {
    Power,
    Control,
    Pressure,
}

impl EventKind {
    fn key(self) -> &'static str {
        match self {
            Self::Power => "power",
            Self::Control => "control",
            Self::Pressure => "pressure",
        }
    }
}

struct MonitorEvent {
    at: u64,
    kind: EventKind,
    title: String,
    value: String,
}

#[derive(Default)]
struct MonitorEvents {
    previous: HashMap<(EventKind, String), String>,
    recent: VecDeque<MonitorEvent>,
}

impl MonitorEvents {
    fn note(&mut self, at: u64, kind: EventKind, title: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        let previous = self.previous.entry((kind, title.to_owned())).or_insert_with(|| value.to_owned());
        if previous.as_str() == value {
            return;
        }
        value.clone_into(previous);
        if self.recent.len() == RECENT_EVENTS {
            self.recent.pop_back();
        }
        self.recent.push_front(MonitorEvent { at, kind, title: title.to_owned(), value: value.to_owned() });
    }

    fn observe(&mut self, state: &Value, at: u64) -> Value {
        self.note(at, EventKind::Power, "", state["powerProfile"].as_str().unwrap_or_default());
        for control in state["controls"].as_array().into_iter().flatten() {
            self.note(at, EventKind::Control, control["title"].as_str().unwrap_or_default(),
                control["value"].as_str().unwrap_or_default());
        }
        let mut pressure: Vec<_> = state["metrics"].as_object().into_iter().flatten()
            .filter(|(title, _)| title.starts_with("psi/"))
            .filter_map(|(title, value)| value.as_f64().map(|value| (title, value)))
            .collect();
        pressure.sort_unstable_by_key(|&(title, _)| title);
        for (title, value) in pressure {
            self.note(at, EventKind::Pressure, title, if value >= 10.0 { "elevated" } else { "normal" });
        }
        self.document()
    }

    fn document(&self) -> Value {
        Value::Array(self.recent.iter().map(|event| json!({
            "at": event.at, "kind":event.kind.key(), "title":event.title, "value":event.value,
        })).collect())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SamplePlan {
    mode: &'static CStr,
    frequencies: bool,
    applications: bool,
    power_profile: bool,
}

impl SamplePlan {
    fn for_mode(mode: &[u8]) -> Option<Self> {
        let name = match mode {
            b"cpu" => c"cpu",
            b"gpu" => c"gpu",
            b"manager-overview" => c"manager-overview",
            b"memory" => c"memory",
            b"storage" => c"storage",
            b"thermal" => c"thermal",
            b"profiles" => c"profiles",
            b"diagnostics" => c"diagnostics",
            _ => return None,
        };
        Some(Self {
            mode: name,
            frequencies: matches!(mode, b"cpu" | b"gpu" | b"manager-overview"),
            applications: mode == b"profiles",
            power_profile: matches!(mode, b"cpu" | b"manager-overview" | b"diagnostics"),
        })
    }

    fn snapshot(self) -> Value {
        static CLOCK: OnceLock<Instant> = OnceLock::new();
        let mut report = if self.frequencies { crate::frequency::snapshot() } else { json!({}) };
        report["resources"] = crate::resource::snapshot(
            self.mode.to_str().expect("built-in mode is ASCII"), crate::resource::Roots::default());
        if self.applications {
            report["applications"] = crate::application::application_scopes();
            report["lastPreset"] = crate::application::last_application_preset().into();
            report["profileMetrics"] = true.into();
        }
        report["sampleMonotonicMs"] = (CLOCK.get_or_init(Instant::now).elapsed().as_millis() as u64).into();
        report
    }
}

pub(crate) fn supports_page(name: &str) -> bool {
    name == "sensors" || SamplePlan::for_mode(name.as_bytes()).is_some()
}

async fn active_power_profile(connection: &mut Option<Connection>) -> Option<String> {
    const SERVICE: &str = "net.hadess.PowerProfiles";
    let connection = match connection {
        Some(bus) if !bus.is_closed() => bus,
        vacant => vacant.insert(Connection::system().await.ok()?),
    };
    let reply = connection.call_method(Some(SERVICE), "/net/hadess/PowerProfiles",
        Some("org.freedesktop.DBus.Properties"), "Get", &(SERVICE, "ActiveProfile")).await.ok()?;
    String::try_from(reply.body().deserialize::<OwnedValue>().ok()?).ok()
}

async fn sample(plan: SamplePlan, connection: &mut Option<Connection>) -> Option<CString> {
    let mut report = tokio::task::spawn_blocking(move || plan.snapshot()).await.ok()?;
    if plan.power_profile {
        if let Ok(Some(profile)) = tokio::time::timeout(POWER_PROFILE_TIMEOUT, active_power_profile(connection)).await {
            report["powerProfile"] = profile.into();
        }
    }
    CString::new(report.to_string()).ok()
}

pub struct MonitorRead {
    requests: mpsc::Sender<SamplePlan>,
    _cancel_on_drop: oneshot::Sender<()>,
    completion: Arc<Events<Option<CString>>>,
}

impl MonitorRead {
    fn open() -> io::Result<Self> {
        let completion = Arc::new(Events::open()?);
        let delivery = Arc::clone(&completion);
        let (requests, mut pending) = mpsc::channel(1);
        let (cancel_on_drop, cancelled) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        thread::Builder::new().name("uke-monitor-observation".into()).spawn(move || {
            runtime.block_on(async move {
                let mut connection = None;
                tokio::select! {
                    _ = cancelled => {}
                    _ = async {
                        while let Some(plan) = pending.recv().await {
                            delivery.push(sample(plan, &mut connection).await, |_| true);
                        }
                    } => {}
                }
            });
            runtime.shutdown_background();
        })?;
        Ok(Self { requests, _cancel_on_drop: cancel_on_drop, completion })
    }
}

#[repr(C)]
pub struct MonitorSample {
    document: *mut c_char,
    ready: bool,
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_read_open() -> *mut MonitorRead {
    MonitorRead::open().map_or(ptr::null_mut(), |reader| Box::into_raw(Box::new(reader)))
}

/// # Safety
/// The argument must be a readable NUL-terminated mode name.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_read_request(reader: &MonitorRead, mode: *const c_char) -> bool {
    if mode.is_null() {
        return false;
    }
    let Some(plan) = SamplePlan::for_mode(unsafe { CStr::from_ptr(mode) }.to_bytes()) else {
        return false;
    };
    reader.requests.try_send(plan).is_ok()
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_read_fd(reader: &MonitorRead) -> i32 {
    reader.completion.fd()
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_read_take(reader: &MonitorRead) -> MonitorSample {
    let result = reader.completion.take();
    MonitorSample {
        ready: result.is_some(),
        document: result.flatten().map_or(ptr::null_mut(), CString::into_raw),
    }
}

/// # Safety
/// Drop once after removing the notifier and all remaining worker references.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_read_drop(worker: *mut MonitorRead) {
    if !worker.is_null() {
        drop(unsafe { Box::from_raw(worker) });
    }
}

fn load(before: &Value, after: &Value) -> Option<f64> {
    let before = before.as_array()?;
    let after = after.as_array()?;
    if before.len() != 8 || after.len() != 8 {
        return None;
    }
    let mut total = 0.0;
    let mut idle = 0.0;
    for (index, (before, after)) in before.iter().zip(after).enumerate() {
        let delta = after.as_f64()? - before.as_f64()?;
        if !delta.is_finite() || delta < 0.0 {
            return None;
        }
        total += delta;
        if index == 3 || index == 4 {
            idle += delta;
        }
    }
    (total.is_finite() && total > 0.0).then(|| 100.0 * (total - idle) / total)
}

fn cpu_loads(before: &Value, after: &Value) -> Value {
    Value::Object(after.as_object().into_iter().flatten().map(|(cpu, counters)| {
        (cpu.clone(), load(&before[cpu], counters).map_or(Value::Null, Value::from))
    }).collect::<Map<_, _>>())
}

#[derive(Default)]
pub struct Monitor {
    session: session::Session,
    previous_ticks: Value,
    previous_counters: Value,
    previous_sample: i64,
    sensor: String,
    events: MonitorEvents,
}

fn number(value: &Value, scale: f64) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0).map(|value| value / scale)
}

fn average_load(cpus: &Value, loads: &Value) -> Option<f64> {
    let (sum, count) = cpus.as_str()?.split(' ').filter(|cpu| !cpu.is_empty())
        .filter_map(|cpu| loads[format!("cpu{cpu}")].as_f64())
        .fold((0.0, 0), |(sum, count), load| (sum + load, count + 1));
    (count != 0).then(|| sum / f64::from(count))
}

fn temperatures(readings: &Value) -> (Option<f64>, Option<f64>) {
    let (mut cpu, mut gpu) = (None::<f64>, None::<f64>);
    for reading in readings.as_array().into_iter().flatten() {
        let (Some(label), Some(value)) = (reading["label"].as_str(), reading["value"].as_f64()) else { continue };
        if label.starts_with("cpuss")
            || label.as_bytes().strip_prefix(b"cpu-").and_then(|suffix| suffix.first()).is_some_and(u8::is_ascii_digit)
        {
            cpu = Some(cpu.map_or(value, |old| old.max(value)));
        }
        if label.starts_with("gpu") {
            gpu = Some(gpu.map_or(value, |old| old.max(value)));
        }
    }
    (cpu, gpu)
}

fn application_metrics(
    apps: &[Value], metrics: &mut Map<String, Value>, counters: &mut Map<String, Value>, charts: &mut Vec<Value>,
) {
    for app in apps {
        let unit = app["unit"].as_str().unwrap_or_default();
        let title = app["title"].as_str().unwrap_or_default();
        metrics.insert(format!("app/{unit}/memory"), json!(number(&app["memory"], 1_048_576.0)));
        if app["cpuUsage"].as_f64().is_some() {
            counters.insert(format!("app/{unit}/cpu"), json!({
                "value": app["cpuUsage"], "scale": 0.0001, "generation": app["invocation"],
            }));
        }
        charts.extend([
            json!({"id":format!("app/{unit}/memory"),"title":format!("{title} / memory"),"unit":"MiB","maximum":0}),
            json!({"id":format!("app/{unit}/cpu"),"title":format!("{title} / CPU"),"unit":"% of one CPU","maximum":0}),
        ]);
    }
}

fn truncate(value: &Value, limit: usize) -> String {
    let mut units = 0;
    value.as_str().unwrap_or_default().chars().take_while(|ch| {
        units += ch.len_utf16();
        units <= limit
    }).collect()
}

fn sensor_group(source: &str) -> &'static str {
    for (prefix, group) in [("SensorProxy/", "desktop"), ("bus/iio/", "iio"),
        ("class/thermal/", "thermal"), ("class/hwmon/", "hwmon")]
    {
        if source.starts_with(prefix) {
            return group;
        }
    }
    "other"
}

fn status_kind(status: &str) -> &'static str {
    match status {
        "unavailable (kernel timeout)" => "timeout",
        "publisher_stale" | "sample_stale" => "stale",
        _ => ["cached", "read", "unavailable"].into_iter().find(|prefix| status.starts_with(*prefix)).unwrap_or("other"),
    }
}

impl Monitor {
    fn reset(&mut self) {
        self.previous_ticks = Value::Null;
        self.previous_counters = Value::Null;
        self.previous_sample = 0;
    }

    fn select_sensor(&mut self, timeline: &mut Timeline, id: &str) -> bool {
        if self.sensor == id {
            return false;
        }
        timeline.remove(&format!("sensor:{}", self.sensor));
        self.sensor = id.into();
        true
    }

    fn observe_sensors(&self, snapshot: &Value, timeline: &mut Timeline) -> Value {
        let mut catalog = Vec::new();
        let mut values = Map::new();
        for reading in snapshot["readings"].as_array().into_iter().flatten().take(512) {
            let Some(id) = reading["source"].as_str().filter(|id| !id.is_empty() && id.encode_utf16().count() <= 256)
                else { continue };
            let status = reading["status"].as_str().unwrap_or_default();
            let kind = status_kind(status);
            let available = !matches!(kind, "unavailable" | "timeout" | "stale");
            let value = reading["value"].as_f64().filter(|value| available && value.is_finite());
            catalog.push(json!({"id":id,"label":truncate(&reading["label"],160),
                "unit":truncate(&reading["unit"],40),"group":sensor_group(id)}));
            let text = if available { truncate(&reading["text"], 256) } else { String::new() };
            values.insert(id.into(), json!({"value":value,"text":text,
                "status":truncate(&reading["status"],200),"statusKind":kind}));
        }
        if !self.sensor.is_empty() {
            let selected = values.get(&self.sensor).and_then(|reading| reading["value"].as_f64());
            timeline.sample(&format!("sensor:{}", self.sensor), selected);
        }
        json!({"catalog":catalog,"values":values})
    }

    fn observe(&mut self, snapshot: &Value, timeline: &mut Timeline) -> Value {
        let ticks = &snapshot["ticks"];
        let loads = cpu_loads(&self.previous_ticks, ticks);
        self.previous_ticks = ticks.clone();
        let cores = loads.as_object().into_iter().flatten()
            .map(|(id, load)| json!({"id":id,"load":load})).collect::<Vec<_>>();
        let mut metadata = Vec::new();
        let mut values = Map::new();
        for device in snapshot["devices"].as_array().into_iter().flatten() {
            let Some(id) = device["id"].as_str().filter(|id| !id.is_empty()) else { continue };
            let Some(mut configuration) = device.as_object().cloned() else { continue };
            configuration.remove("frequency");
            metadata.push(configuration);
            let cpu = device["kind"] == "cpu";
            let frequency = number(&device["frequency"], if cpu { 1000.0 } else { 1_000_000.0 });
            let load = average_load(&device["cpus"], &loads);
            values.insert(id.into(), json!({"frequency":frequency,"load":load}));
            timeline.sample(&format!("{id}/frequency"), frequency);
            if cpu {
                timeline.sample(&format!("{id}/load"), load);
            }
        }
        let (cpu_temperature, gpu_temperature) = temperatures(&snapshot["temperatures"]);
        timeline.sample("cpuTemperature", cpu_temperature);
        timeline.sample("gpuTemperature", gpu_temperature);
        let mut state = json!({"values":values,"cores":cores,"cpuTemperature":cpu_temperature,"gpuTemperature":gpu_temperature});
        let resources = &snapshot["resources"];
        if snapshot["profileMetrics"] == true || resources.as_object().is_some_and(|value| !value.is_empty()) {
            self.observe_resources(snapshot, resources, &mut state, timeline);
            let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            let events = self.events.observe(&state, at);
            state["events"] = events;
        }
        json!({"metadata":metadata,"state":state})
    }

    fn observe_resources(&mut self, snapshot: &Value, resources: &Value, state: &mut Value, timeline: &mut Timeline) {
        let sampled = snapshot["sampleMonotonicMs"].as_f64().unwrap_or_default() as i64;
        let apps = snapshot["applications"].as_array().map(Vec::as_slice).unwrap_or_default();
        let mut metrics = resources["metrics"].as_object().cloned().unwrap_or_default();
        let mut counters = resources["counters"].as_object().cloned().unwrap_or_default();
        let mut charts = resources["charts"].as_array().cloned().unwrap_or_default();
        if snapshot["profileMetrics"] == true {
            application_metrics(apps, &mut metrics, &mut counters, &mut charts);
        }
        let counters = Value::Object(counters);
        let duration = sampled.saturating_sub(self.previous_sample) as f64 / 1000.0;
        let rates = crate::resource::rates(&self.previous_counters, &counters, duration);
        self.previous_counters = counters;
        self.previous_sample = sampled;
        for (key, value) in rates.as_object().into_iter().flatten() {
            metrics.insert(key.clone(), value.clone());
        }
        for op in ["read", "write"] {
            let count = rates[format!("io/{op}-ops")].as_f64();
            let duration = rates[format!("io/{op}-ms")].as_f64();
            let latency = count.zip(duration).filter(|(count, _)| *count > 0.0)
                .map(|(count, duration)| duration / count);
            metrics.insert(format!("io/{op}-latency"), json!(latency));
        }
        for (name, value) in &metrics {
            timeline.sample(name, value.as_f64());
        }
        let mut applications = Vec::new();
        let mut application_values = Map::new();
        for app in apps {
            let unit = app["unit"].as_str().unwrap_or_default();
            application_values.insert(unit.into(), json!({
                "memory": number(&app["memory"], 1_048_576.0), "cpu": metrics.get(&format!("app/{unit}/cpu")),
            }));
            let mut details = app.as_object().cloned().unwrap_or_default();
            details.remove("memory");
            details.remove("cpuUsage");
            applications.push(details);
        }
        state["sections"] = resources["sections"].clone();
        state["controls"] = resources["controls"].clone();
        state["charts"] = json!(charts);
        state["metrics"] = metrics.into();
        state["powerProfile"] = snapshot["powerProfile"].as_str().unwrap_or_default().into();
        state["applications"] = json!(applications);
        state["applicationValues"] = application_values.into();
        state["lastPreset"] = snapshot["lastPreset"].as_str().unwrap_or_default().into();
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_new() -> *mut Monitor {
    Box::into_raw(Box::new(Monitor::default()))
}

/// # Safety
/// Drop the handle once, after all calls using it have returned.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_drop(monitor: *mut Monitor) {
    if !monitor.is_null() {
        drop(unsafe { Box::from_raw(monitor) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_reset(monitor: &mut Monitor) {
    monitor.reset();
}

#[no_mangle]
pub extern "C" fn uke_qt_monitor_events(monitor: &Monitor) -> *mut c_char {
    crate::client::text(monitor.events.document().to_string())
}

unsafe fn read_document(document: *const u8, length: usize) -> Option<Value> {
    if document.is_null() || length > MAX_DOCUMENT {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(document, length) };
    serde_json::from_slice(bytes).ok()
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_observe(
    monitor: &mut Monitor, timeline: &mut Timeline, document: *const u8, length: usize,
) -> *mut c_char {
    let Some(document) = (unsafe { read_document(document, length) }) else { return ptr::null_mut() };
    crate::client::text(monitor.observe(&document, timeline).to_string())
}

/// # Safety
/// A non-null ID points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_select_sensor(
    monitor: &mut Monitor, timeline: &mut Timeline, id: *const u8, length: usize,
) -> bool {
    if id.is_null() {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(id, length) };
    std::str::from_utf8(bytes).is_ok_and(|id| monitor.select_sensor(timeline, id))
}

/// # Safety
/// A non-null document points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_monitor_observe_sensors(
    monitor: &Monitor, timeline: &mut Timeline, document: *const u8, length: usize,
) -> *mut c_char {
    let Some(document) = (unsafe { read_document(document, length) }) else { return ptr::null_mut() };
    if !document.is_object() {
        return ptr::null_mut();
    }
    crate::client::text(monitor.observe_sensors(&document, timeline).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_events_preserve_history_across_pauses_and_bound_the_latest_changes() {
        let mut monitor = Monitor::default();
        assert_eq!(monitor.events.observe(&json!({"powerProfile":"balanced",
            "controls":[{"title":"ZRAM","value":"on"}],
            "metrics":{"psi/memory/some":9.5,"psi/io/some":15}
        }), 10), json!([]));
        monitor.reset();
        let updated = json!({"powerProfile":"performance",
            "controls":[{"title":"ZRAM","value":""}],
            "metrics":{"psi/memory/some":10,"psi/io/some":0}
        });
        assert_eq!(monitor.events.observe(&updated, 20), json!([
            {"at":20,"kind":"pressure","title":"psi/memory/some","value":"elevated"},
            {"at":20,"kind":"pressure","title":"psi/io/some","value":"normal"},
            {"at":20,"kind":"power","title":"","value":"performance"},
        ]));
        assert_eq!(monitor.events.observe(&updated, 30)[0]["at"], 20);
        assert_eq!(monitor.events.observe(&json!({"controls":[{"title":"ZRAM","value":"off"}]}), 40)[0],
                   json!({"at":40,"kind":"control","title":"ZRAM","value":"off"}));
        for value in 41..=200 {
            monitor.events.note(value, EventKind::Control, "ZRAM", &value.to_string());
        }
        let latest = monitor.events.observe(&json!({}), 201);
        assert_eq!(latest.as_array().unwrap().len(), RECENT_EVENTS);
        assert_eq!(latest[0]["at"], 200);
        assert_eq!(latest[99]["at"], 101);
    }

    #[test]
    fn samples_only_the_providers_required_for_each_monitoring_page() {
        for (mode, frequencies, applications, power_profile) in [
            (c"cpu", true, false, true), (c"gpu", true, false, false),
            (c"manager-overview", true, false, true), (c"memory", false, false, false),
            (c"storage", false, false, false), (c"thermal", false, false, false),
            (c"profiles", false, true, false), (c"diagnostics", false, false, true),
        ] {
            let plan = SamplePlan::for_mode(mode.to_bytes()).unwrap();
            assert_eq!(plan, SamplePlan { mode, frequencies, applications, power_profile });
        }
        for mode in ["", "sensors", "network", "Memory"] {
            assert_eq!(SamplePlan::for_mode(mode.as_bytes()), None);
        }
    }

    #[test]
    fn monitoring_worker_signals_once_for_each_requested_snapshot() {
        let reader = MonitorRead::open().unwrap();
        for mode in [b"memory".as_slice(), b"thermal"] {
            reader.requests.try_send(SamplePlan::for_mode(mode).unwrap()).unwrap();
            assert!(crate::task_io::wait_readable(reader.completion.fd(), Duration::from_secs(2)).unwrap());
            let report = reader.completion.take().unwrap().unwrap();
            let report: Value = serde_json::from_slice(report.as_bytes()).unwrap();
            assert!(report["resources"].is_object());
            assert!(report["sampleMonotonicMs"].is_u64());
            assert!(report.get("powerProfile").is_none());
            assert!(!crate::task_io::wait_readable(reader.completion.fd(), Duration::ZERO).unwrap());
        }
    }

    #[test]
    fn calculates_cpu_load_and_keeps_missing_or_reset_counters_unavailable() {
        let before = json!({"cpu0":[0,0,0,0,0,0,0,0], "cpu1":[10,0,0,0,0,0,0,0],
            "cpu2":[0,0,0,0,0,0,0,0], "cpu4":[0,0,0,0,0,0,0,0]});
        let after = json!({"cpu0":[3,0,0,2,3,0,0,0], "cpu1":[9,0,0,0,0,0,0,0],
            "cpu2":[0,0,0,0,0,0,0,0], "cpu3":[1,0,0,0,0,0,0,0], "cpu4":[1,0,0,0,null,0,0,0]});
        assert_eq!(cpu_loads(&before, &after), json!({"cpu0":37.5, "cpu1":null, "cpu2":null, "cpu3":null, "cpu4":null}));
    }

    #[test]
    fn assembles_frequency_application_and_io_values_from_one_snapshot() {
        let mut monitor = Monitor::default();
        let mut timeline = Timeline::new();
        let mut base = json!({
            "ticks":{"cpu0":[0,0,0,0,0,0,0,0]}, "sampleMonotonicMs": 1000,
            "devices":[{"id":"cpu:policy0","kind":"cpu","cpus":"0","frequency":"200000"},
                       {"id":"gpu:gpu0","kind":"gpu","frequency":"300000000"}],
            "temperatures":[{"label":"cpu-0","value":35},{"label":"cpuss-1","value":42},{"label":"gpu-0","value":39}],
            "profileMetrics":true,
            "applications":[{"unit":"app.scope","title":"App","memory":"2097152","cpuUsage":1000,"invocation":"one"}],
            "resources":{"metrics":{"memory/used":2048},"counters":{
                "io/read-ops":{"value":20,"generation":"disk"}, "io/read-ms":{"value":130,"generation":"disk"}
            }},
        });
        let first = monitor.observe(&base, &mut timeline);
        assert_eq!(first["state"]["metrics"]["io/read-latency"], Value::Null);
        assert_eq!(first["state"]["values"]["cpu:policy0"]["load"], Value::Null);
        base["ticks"]["cpu0"] = json!([3,0,0,2,3,0,0,0]);
        base["sampleMonotonicMs"] = 2000.into();
        base["applications"][0]["cpuUsage"] = 21_000.into();
        base["resources"]["counters"]["io/read-ops"]["value"] = 25.into();
        base["resources"]["counters"]["io/read-ms"]["value"] = 145.into();
        let next = monitor.observe(&base, &mut timeline);
        assert_eq!(next["state"]["values"]["cpu:policy0"], json!({"frequency":200.0,"load":37.5}));
        assert_eq!(next["state"]["values"]["gpu:gpu0"]["frequency"], 300.0);
        assert_eq!(next["state"]["cpuTemperature"], 42.0);
        assert_eq!(next["state"]["gpuTemperature"], 39.0);
        assert_eq!(next["state"]["metrics"]["io/read-latency"], 3.0);
        assert_eq!(next["state"]["applicationValues"]["app.scope"], json!({"memory":2.0,"cpu":2.0}));
        assert_eq!(next["state"]["charts"].as_array().unwrap().len(), 2);
        assert!(next["metadata"][0].get("frequency").is_none());
        assert!(next["state"]["applications"][0].get("memory").is_none());
        base["sampleMonotonicMs"] = 3000.into();
        base["applications"][0]["invocation"] = "two".into();
        assert_eq!(monitor.observe(&base, &mut timeline)["state"]["applicationValues"]["app.scope"]["cpu"], Value::Null);
    }

    #[test]
    fn categorizes_bounded_sensor_readings_and_keeps_unavailable_measurements_missing() {
        let mut monitor = Monitor::default();
        let mut timeline = Timeline::new();
        let light = "SensorProxy/LightLevel";
        assert!(monitor.select_sensor(&mut timeline, light));
        assert!(!monitor.select_sensor(&mut timeline, light));
        let mut readings = vec![
            json!({"source":light,"label":"LightLevel","status":"cached fixture","value":42}),
            json!({"source":"class/thermal/thermal_zone0/temp","status":"unavailable","value":8}),
            json!({"source":"bus/iio/in_accel_x","status":"read","value":null,"text":"normal"}),
            json!({"source":"class/hwmon/hwmon0/temp","label":"a".repeat(161),"unit":"b".repeat(41),"value":31}),
            json!({"source":"😀".repeat(129),"value":9}),
        ];
        readings.resize_with(512, || json!({"source":"", "value":0}));
        readings.push(json!({"source":"beyond-limit", "value":1}));
        let report = monitor.observe_sensors(&json!({"readings":readings}), &mut timeline);
        assert_eq!(report["catalog"].as_array().unwrap().len(), 4);
        assert_eq!(report["catalog"][0]["group"], "desktop");
        assert_eq!(report["catalog"][1]["group"], "thermal");
        assert_eq!(report["catalog"][2]["group"], "iio");
        assert_eq!(report["catalog"][3]["group"], "hwmon");
        assert_eq!(report["catalog"][3]["label"].as_str().unwrap().len(), 160);
        assert_eq!(report["catalog"][3]["unit"].as_str().unwrap().len(), 40);
        assert_eq!(report["values"][light]["statusKind"], "cached");
        assert_eq!(report["values"]["class/thermal/thermal_zone0/temp"]["value"], Value::Null);
        assert!(report["values"].get("beyond-limit").is_none());
        monitor.reset();
        assert_eq!(monitor.sensor, light);
        assert!(monitor.select_sensor(&mut timeline, ""));
        assert!(monitor.sensor.is_empty());
    }
}
