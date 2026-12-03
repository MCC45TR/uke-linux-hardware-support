// SPDX-License-Identifier: MIT

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub time: f64,
    pub value: f64,
    x: f64,
    y: f64,
}

pub struct Plot {
    start: f64,
    end: f64,
    low: f64,
    high: f64,
    segments: Vec<Vec<Point>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub fn new(width: f64, height: f64, label_width: f64, font_height: f64) -> Self {
        let left = (width * 0.45).min(label_width + 14.0);
        let top = font_height / 2.0 + 4.0;
        Self { left, top, width: (width - left - 8.0).max(1.0),
            height: (height - top - font_height * 1.5 - 8.0).max(1.0) }
    }

    pub fn bottom(self) -> f64 { self.top + self.height }

    pub fn right(self) -> f64 { self.left + self.width }

    pub fn x(self, fraction: f64) -> f64 { self.left + self.width * fraction }

    pub fn y(self, fraction: f64) -> f64 { self.bottom() - self.height * fraction }

    pub fn battery_history(width: f64, height: f64) -> Self {
        Self { left: 42.0, top: 12.0, width: (width - 56.0).max(1.0), height: (height - 42.0).max(1.0) }
    }
}

fn number(object: &Value, field: &str) -> f64 {
    let value = &object[field];
    value.as_f64().or_else(|| value.as_str()?.parse().ok()).unwrap_or_default()
}

impl Plot {
    pub fn read(report: &Value) -> Self {
        let (low, high) = (number(report, "minimum"), number(report, "maximum"));
        Self::read_range(report, low, high)
    }

    pub fn battery_history(report: &Value) -> Self {
        Self::read_range(report, 0.0, 100.0)
    }

    fn read_range(report: &Value, low: f64, high: f64) -> Self {
        let (start, end) = (number(report, "start"), number(report, "end"));
        let interval = end - start;
        let range = high - low;
        let segments = report["segments"].as_array().into_iter().flatten().filter_map(Value::as_array)
            .map(|segment| segment.iter().filter_map(|row| {
                let time = number(row, "time");
                let value = number(row, "value");
                if !(time.is_finite() && value.is_finite()) { return None; }
                let x = if interval > 0.0 { (time - start) / interval } else { 0.0 };
                let y = if range > 0.0 { (value - low) / range } else { 0.0 };
                Some(Point { time, value, x, y })
            }).collect()).collect();
        Self { start, end, low, high, segments }
    }

    pub fn drawable(&self) -> bool { self.high > self.low && self.end > self.start }

    pub fn labels(&self) -> [f64; 3] { [self.low, (self.low + self.high) / 2.0, self.high] }

    pub fn span(&self) -> f64 { self.end - self.start }

    pub fn epoch_endpoints(&self) -> (i64, i64) { (self.start as i64, self.end as i64) }

    pub fn elapsed(&self, point: Point) -> f64 { (self.end - point.time).max(0.0) }

    pub fn cursor_x(&self, area: Area, time: f64) -> Option<f64> {
        (self.end > self.start && (self.start..=self.end).contains(&time))
            .then(|| area.x((time - self.start) / self.span()))
    }

    pub fn coordinates(&self, area: Area) -> impl Iterator<Item = impl Iterator<Item = (f64, f64)> + '_> + '_ {
        self.segments.iter().map(move |segment| {
            segment.iter().map(move |point| (area.x(point.x), area.y(point.y)))
        })
    }

    pub fn nearest(&self, fraction: f64) -> Option<Point> {
        if !fraction.is_finite() { return None; }
        let target = self.start + fraction.clamp(0.0, 1.0) * (self.end - self.start);
        let mut best = None;
        let mut distance = f64::MAX;
        for point in self.segments.iter().flatten() {
            let candidate = (point.time - target).abs();
            if candidate < distance {
                distance = candidate;
                best = Some(*point);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn projects_segments_and_keeps_gaps_and_nearest_ties_in_input_order() {
        let plot = Plot::read(&json!({"start":0,"end":20,"minimum":100,"maximum":200,"segments":[
            [{"time":2,"value":125}], [], [{"time":18,"value":175}, {"time":"NaN","value":160}]
        ]}));
        assert_eq!(plot.segments.len(), 3);
        assert!(plot.segments[1].is_empty());
        assert_eq!(plot.segments[2].len(), 1);
        assert_eq!(plot.segments[0][0], Point { time: 2.0, value: 125.0, x: 0.1, y: 0.25 });
        assert_eq!(plot.segments[2][0], Point { time: 18.0, value: 175.0, x: 0.9, y: 0.75 });
        assert_eq!(plot.nearest(0.5).unwrap().time, 2.0);
        assert_eq!(plot.nearest(1.5).unwrap().time, 18.0);
        assert!(plot.nearest(f64::NAN).is_none());
    }

    #[test]
    fn lays_out_axes_segments_and_cursor_at_the_same_coordinates() {
        let plot = Plot::read(&json!({"start":0,"end":20,"minimum":100,"maximum":200,"segments":[
            [{"time":5,"value":125}], [], [{"time":15,"value":175}]
        ]}));
        let area = Area::new(212.0, 167.0, 30.0, 15.0);
        assert_eq!(area, Area { left:44.0, top:11.5, width:160.0, height:125.0 });
        let narrow = Area::new(5.0, 5.0, 100.0, 15.0);
        assert_eq!((narrow.width, narrow.height), (1.0, 1.0));
        assert!(plot.drawable());
        assert_eq!(plot.labels(), [100.0, 150.0, 200.0]);
        assert_eq!(plot.span(), 20.0);
        assert_eq!(plot.elapsed(plot.nearest(0.25).unwrap()), 15.0);
        let segments: Vec<Vec<_>> = plot.coordinates(area).map(Iterator::collect).collect();
        assert_eq!(segments, [vec![(84.0, 105.25)], vec![], vec![(164.0, 42.75)]]);
        assert_eq!(plot.cursor_x(area, 5.0), Some(segments[0][0].0));
        assert_eq!(plot.cursor_x(area, 15.0), Some(segments[2][0].0));
        assert_eq!(plot.cursor_x(area, 21.0), None);
        assert_eq!(area.right(), 204.0);
        assert!(!Plot::read(&Value::Null).drawable());
    }

    #[test]
    fn battery_history_projects_charge_and_preserves_gap_segments_at_epoch_times() {
        let start = 1_796_230_000_i64;
        let history = Plot::battery_history(&json!({"start": start, "end": start + 3600,
            "segments": [[{"time": start + 900, "value": 25}], [{"time": start + 2700, "value": 75}]]}));
        let area = Area::battery_history(256.0, 202.0);
        assert_eq!(history.epoch_endpoints(), (start, start + 3600));
        assert_eq!(history.labels(), [0.0, 50.0, 100.0]);
        assert_eq!(history.coordinates(area).map(|segment| segment.collect::<Vec<_>>()).collect::<Vec<_>>(),
            [vec![(92.0, 132.0)], vec![(192.0, 52.0)]]);
        assert!(!Plot::battery_history(&json!({"start": start, "end": start})).drawable());
    }
}
