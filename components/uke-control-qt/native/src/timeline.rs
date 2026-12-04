// SPDX-License-Identifier: MIT

use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_char;
use std::mem;
use std::time::Instant;

const MAX_METRICS: usize = 256;
const MAX_POINTS: usize = 600;

#[derive(Clone, Copy)]
struct Point {
    time: f64,
    value: Option<f64>,
}

pub struct Timeline {
    origin: Instant,
    series: BTreeMap<String, VecDeque<Point>>,
}

impl Timeline {
    pub(crate) fn new() -> Self {
        Self { origin: Instant::now(), series: BTreeMap::new() }
    }

    fn now(&self) -> f64 {
        self.origin.elapsed().as_millis() as f64 / 1000.0
    }

    fn record(points: &mut VecDeque<Point>, point: Point) {
        if let Some(last) = points.back_mut().filter(|last| point.time <= last.time) {
            last.value = point.value;
            return;
        }
        if points.len() == MAX_POINTS {
            points.pop_front();
        }
        points.push_back(point);
    }

    fn add(&mut self, metric: &str, point: Point) {
        if let Some(points) = self.series.get_mut(metric) {
            Self::record(points, point);
            return;
        }
        if self.series.len() == MAX_METRICS {
            let oldest = self.series.iter().min_by(|(_, left), (_, right)| {
                left.back().unwrap().time.total_cmp(&right.back().unwrap().time)
            }).map(|(name, _)| name.clone());
            if let Some(oldest) = oldest {
                self.series.remove(&oldest);
            }
        }
        self.series.insert(metric.to_owned(), VecDeque::from([point]));
    }

    fn gap(&mut self, time: f64) {
        for points in self.series.values_mut() {
            Self::record(points, Point { time, value: None });
        }
    }

    pub(crate) fn sample(&mut self, name: &str, value: Option<f64>) {
        self.add(name, Point { time: self.now(), value: value.filter(|value| value.is_finite()) });
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.series.remove(name);
    }

    pub(crate) fn samples(&self) -> impl Iterator<Item = (&str, f64, Option<f64>)> {
        self.series.iter().flat_map(|(name, points)| {
            points.iter().map(move |point| (name.as_str(), point.time, point.value))
        })
    }

    fn plot(&self, metric: &str, seconds: i32, end: f64, maximum: f64, interval: i32) -> Value {
        let mut start = (end - f64::from(seconds.clamp(30, 600))).max(0.0);
        let storage = metric.starts_with("io/");
        let max_gap = (f64::from(interval) * 2.5).max(3.0);
        let mut previous = None::<f64>;
        let mut segments = Vec::<Vec<Value>>::new();
        let mut segment = Vec::new();
        let mut minimum = f64::MAX;
        let mut high = f64::MIN;
        let mut count = 0;
        for point in self.series.get(metric).into_iter().flatten() {
            if point.time < start {
                continue;
            }
            if (point.value.is_none() || previous.is_some_and(|last| point.time - last > max_gap))
                && !segment.is_empty()
            {
                segments.push(mem::take(&mut segment));
            }
            previous = point.value.map(|_| point.time);
            let Some(value) = point.value else { continue };
            if storage && count == 0 {
                start = start.max(point.time.min(end - 1.0));
            }
            minimum = minimum.min(value);
            high = high.max(value);
            count += 1;
            segment.push(json!({"time": point.time, "value": value}));
        }
        if !segment.is_empty() {
            segments.push(segment);
        }
        if count == 0 {
            (minimum, high) = (0.0, 1.0);
        }
        if maximum.is_finite() && maximum > 0.0 {
            (minimum, high) = (0.0, maximum);
        } else if storage {
            (minimum, high) = (0.0, (high * 1.12).max(0.01));
        } else {
            let pad = ((high - minimum) * 0.15).max(1.0);
            minimum -= pad;
            high += pad;
        }
        json!({"segments": segments, "start": start, "end": (start + 1.0).max(end),
            "minimum": minimum, "maximum": high, "points": count, "available": count >= 2})
    }
}

unsafe fn metric<'a>(data: *const u8, length: usize) -> Option<&'a str> {
    if data.is_null() {
        return None;
    }
    std::str::from_utf8(unsafe { std::slice::from_raw_parts(data, length) }).ok()
}

#[no_mangle]
pub extern "C" fn uke_qt_timeline_new() -> *mut Timeline {
    Box::into_raw(Box::new(Timeline::new()))
}

/// # Safety
/// Drop the handle once, after all calls using it have returned.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_timeline_drop(timeline: *mut Timeline) {
    if !timeline.is_null() {
        drop(unsafe { Box::from_raw(timeline) });
    }
}

#[no_mangle]
pub extern "C" fn uke_qt_timeline_clear(timeline: &mut Timeline) {
    timeline.series.clear();
}

#[no_mangle]
pub extern "C" fn uke_qt_timeline_gap(timeline: &mut Timeline) {
    timeline.gap(timeline.now());
}

/// # Safety
/// A non-null name points to length readable bytes throughout the call.
#[no_mangle]
pub unsafe extern "C" fn uke_qt_timeline_plot(
    timeline: &Timeline, name: *const u8, length: usize, seconds: i32, maximum: f64, interval: i32,
) -> *mut c_char {
    let name = unsafe { metric(name, length) }.unwrap_or_default();
    crate::client::text(timeline.plot(name, seconds, timeline.now(), maximum, interval).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(timeline: &mut Timeline, name: &str, time: f64, value: f64) {
        timeline.add(name, Point { time, value: Some(value) });
    }

    #[test]
    fn bounds_transient_channels_and_samples_and_preserves_same_tick_replacement() {
        let mut timeline = Timeline::new();
        for index in 0..300 {
            add(&mut timeline, &format!("transient/{index:03}"), 1.0, index as f64);
        }
        assert_eq!(timeline.series.len(), MAX_METRICS);
        assert!(!timeline.series.contains_key("transient/000"));
        for index in 1..=602 {
            add(&mut timeline, "transient/299", f64::from(index), 3.0);
        }
        assert_eq!(timeline.series["transient/299"].len(), MAX_POINTS);
        assert_eq!(timeline.series["transient/299"].front().unwrap().time, 3.0);
        add(&mut timeline, "transient/299", 602.0, 7.0);
        assert_eq!(timeline.series["transient/299"].len(), MAX_POINTS);
        assert_eq!(timeline.series["transient/299"].back().unwrap().value, Some(7.0));
    }

    #[test]
    fn plots_elapsed_gaps_storage_window_and_fixed_upper_limit() {
        let mut timeline = Timeline::new();
        add(&mut timeline, "io/read", 10.0, 4.0);
        add(&mut timeline, "io/read", 11.0, 8.0);
        timeline.gap(12.0);
        add(&mut timeline, "io/read", 13.0, 15.0);
        add(&mut timeline, "io/read", 18.0, 10.0);
        let plot = timeline.plot("io/read", 30, 20.0, 0.0, 1);
        assert_eq!(plot["start"], 10.0);
        assert_eq!(plot["points"], 4);
        assert_eq!(plot["segments"].as_array().unwrap().len(), 3);
        assert_eq!(plot["segments"][0][1], json!({"time":11.0,"value":8.0}));
        let fixed = timeline.plot("io/read", 30, 20.0, 100.0, 1);
        assert_eq!(fixed["maximum"], 100.0);
        let empty = timeline.plot("unknown", 30, 40.0, 0.0, 1);
        assert_eq!(empty["available"], false);
        assert_eq!(empty["start"], 10.0);
    }
}
