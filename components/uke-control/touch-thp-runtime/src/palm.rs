// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 MCC45TR
//
// Port of the NT36532 TouchCore palm classifier.

use super::baseline::Matrix;
use super::matrix::{COLUMNS, Domain, Nodes, Peak, ROWS};

#[derive(Default)]
pub(super) struct PalmState {
    latched: bool,
    retain: i32,
    previous_shapes: Vec<PalmShape>,
}

struct PalmShape {
    nodes: Nodes,
    major_length: f64,
    ratio: f64,
    lifetime: i32,
}

type Point = (i32, i32);

fn coordinates(index: usize) -> Point {
    ((index % COLUMNS) as i32, (index / COLUMNS) as i32)
}

fn peak_has_dense_area(delta: &Matrix, peak: &Peak, required_nodes: usize) -> bool {
    let threshold = (peak.value * 6 / 10).max(200);
    let (column, row) = (peak.index % COLUMNS, peak.index / COLUMNS);
    let mut left = column;
    let mut right = column;
    let mut count = 0;
    let mut scan = |scan_row: usize| {
        let row_start = scan_row * COLUMNS;
        let admits = |scan_column: &usize| {
            let value = delta[row_start + scan_column];
            value > threshold && value <= peak.value
        };
        let before = count;
        for scan_column in (0..=column).rev().take_while(admits) {
            left = left.min(scan_column);
            count += 1;
        }
        for scan_column in (column + 1..COLUMNS).take_while(admits) {
            right = right.max(scan_column);
            count += 1;
        }
        count != before
    };
    for scan_row in (0..=row).rev() {
        if !scan(scan_row) {
            break;
        }
    }
    for scan_row in row + 1..ROWS {
        if !scan(scan_row) {
            break;
        }
    }
    right - left > 3 && count >= required_nodes
}

fn shape(points: &[Point], right: i32, bottom: i32, area: i32) -> (f64, f64, f64) {
    let working: Vec<Point> = points
        .iter()
        .copied()
        .filter(|&(column, row)| column < right && row < bottom)
        .collect();
    if working.len() < 2 {
        return (0.0, 0.0, 1.0);
    }
    let mut length = 0.0;
    let mut endpoints = (working[0], working[0]);
    for &first in &working {
        for &second in &working {
            let distance = f64::from(first.0 - second.0).hypot(f64::from(first.1 - second.1));
            if length <= distance {
                length = distance;
                endpoints = (first, second);
            }
        }
    }
    let (first, second) = endpoints;
    let center = ((first.0 + second.0) / 2, (first.1 + second.1) / 2);
    let row_difference = second.1 - first.1;
    let slope = if row_difference == 0 {
        0.0
    } else {
        f64::from(first.0 - second.0) / f64::from(row_difference)
    };
    let perpendicular = if slope == 0.0 { 0.0 } else { -1.0 / slope };
    let line_scale = (perpendicular * perpendicular + 1.0).sqrt();
    let offset = f64::from(center.0) - perpendicular * f64::from(center.1);
    let mut radius: f64 = 0.0;
    for (column, row) in working {
        let distance = ((f64::from(column) - perpendicular * f64::from(row)) - offset).abs()
            / line_scale;
        if distance < 0.5 {
            radius = radius.max(f64::from(column - center.0).hypot(f64::from(row - center.1)));
        }
    }
    let ratio = if length == 0.0 {
        1.0
    } else {
        f64::from(area) / (length * length)
    };
    (length, radius * 2.0, ratio)
}

impl PalmState {
    pub(super) fn no_touch(&mut self, maximum: i32) {
        if !self.latched {
            self.retain = 0;
        } else if self.retain < 1 {
            self.latched = false;
        } else {
            let previous = self.retain;
            self.retain -= 1;
            if previous >= 7 && maximum <= 199 {
                self.retain >>= 1;
            }
        }
        self.previous_shapes.clear();
    }

    pub(super) fn update(
        &mut self,
        delta: &Matrix,
        peaks: &[Peak],
        domains: &[Domain],
        previous_domains: &[Domain],
        maximum: i32,
    ) -> bool {
        if peaks.is_empty() {
            self.no_touch(maximum);
            return false;
        }
        let required_nodes = if maximum > 700 { 52 } else { 62 };
        let mut detected = peaks.iter().any(|peak| {
            peak.value >= maximum / 2
                && peak.value >= 500
                && peak_has_dense_area(delta, peak, required_nodes)
        });
        let positive = delta.iter().filter(|&&value| value > 300).count();
        let negative = delta.iter().filter(|&&value| value < -300).count();
        detected |= positive + negative > 720 || (positive > 110 && negative > 30);

        let previous_coordinates: Vec<Point> = previous_domains
            .iter()
            .filter_map(|domain| {
                // The upstream maximum selection retains the first peak on ties.
                domain.peaks.iter().rev().max_by_key(|peak| peak.value)
            })
            .map(|peak| coordinates(peak.index))
            .collect();
        let mut current_shapes = Vec::with_capacity(domains.len());
        for domain in domains {
            let points: Vec<Point> = domain.nodes.iter().map(coordinates).collect();
            let (mut left, mut top) = (COLUMNS as i32, ROWS as i32);
            let (mut right, mut bottom) = (0, 0);
            for &(column, row) in &points {
                left = left.min(column);
                right = right.max(column);
                top = top.min(row);
                bottom = bottom.max(row);
            }
            let area = points.len().saturating_sub(1) as i32;
            let (column_span, row_span) = (right - left, bottom - top);
            let overlap = previous_coordinates
                .iter()
                .filter(|&&(column, row)| {
                    // Previous peak coordinates already lie inside the sensor.
                    (left - 2..=right + 2).contains(&column)
                        && (top - 2..=bottom + 2).contains(&row)
                })
                .count();
            let (major_length, minor_width, ratio) = shape(&points, right, bottom, area);
            let mut lifetime = 0;
            if !self.latched && area > 9 && major_length > 7.0 && minor_width > 3.9 && ratio < 0.75
            {
                let threshold = (area * 65 / 100) as usize;
                if let Some(previous) = self.previous_shapes.iter().find(|previous| {
                    domain.nodes.intersect(&previous.nodes).count() >= threshold
                }) {
                    if (major_length - previous.major_length).abs() < 1.5 && previous.ratio != 0.0 {
                        lifetime = previous.lifetime.saturating_add(1);
                    }
                }
            }
            current_shapes.push(PalmShape {
                nodes: domain.nodes,
                major_length,
                ratio,
                lifetime,
            });
            let broad = ((row_span < 12 && column_span < 12) || maximum < 1101)
                && ratio > 0.8
                && ((row_span > 7 && column_span > 7)
                    || (row_span > 6 && column_span > 6 && row_span + column_span > 14))
                && ((area >= 58 && maximum > 1100) || (area >= 54 && maximum < 1101));
            let mut filled = false;
            if row_span > 8 && column_span > 8 {
                let fill = area * 100 / ((row_span + 1) * (column_span + 1));
                filled = fill <= 99 && area > fill * 62 / 100 && maximum <= 1049;
            }
            let persistent = !self.latched
                && ((area >= 43 && lifetime > 1) || area > 49 || (ratio > 0.5 && area >= 48))
                && maximum < 950;
            if overlap < 2 {
                detected |= broad || filled || persistent;
            }
        }
        if detected {
            self.latched = true;
            self.retain = 50;
        }
        self.previous_shapes = if self.latched { Vec::new() } else { current_shapes };
        self.latched
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_peak_and_quiet_decay_keep_the_original_thresholds() {
        let mut delta = [0; ROWS * COLUMNS];
        let index = 12 * COLUMNS + 15;
        for row in 9..17 {
            for column in 11..18 {
                delta[row * COLUMNS + column] = 481;
            }
        }
        delta[index] = 800;
        let mut palm = PalmState::default();
        assert!(palm.update(&delta, &[Peak { index, value: 800 }], &[], &[], 800));
        for expected in [24, 11, 5, 4, 3, 2, 1, 0] {
            assert!(!palm.update(&delta, &[], &[], &[], 199));
            assert!(palm.latched);
            assert_eq!(palm.retain, expected);
        }
        palm.no_touch(199);
        assert!(!palm.latched);

        delta[9 * COLUMNS + 15] = 480;
        delta[16 * COLUMNS + 15] = 480;
        assert!(!palm.update(&delta, &[Peak { index, value: 800 }], &[], &[], 800));
    }

    #[test]
    fn previous_peaks_suppress_a_broad_shape_inside_the_expanded_border() {
        let mut delta = [0; ROWS * COLUMNS];
        let mut nodes = Nodes::default();
        for row in 12..22 {
            for column in 17..27 {
                nodes.set(row * COLUMNS + column);
            }
        }
        let first = Peak { index: 16 * COLUMNS + 22, value: 980 };
        let second = Peak { index: 10 * COLUMNS + 15, value: 120 };
        delta[first.index] = first.value;
        let domain = Domain { label: 1, nodes, peaks: vec![first] };
        let previous = [
            domain.clone(),
            Domain { label: 2, nodes: Nodes::default(), peaks: vec![second] },
        ];
        let mut palm = PalmState::default();
        assert!(!palm.update(&delta, &[first], std::slice::from_ref(&domain), &previous, 980));
        assert!(palm.update(&delta, &[first], &[domain], &[], 980));
    }
}
