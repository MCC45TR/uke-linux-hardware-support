// SPDX-License-Identifier: Apache-2.0
// Spatial NT36532 touch processing from the retained nvt_touch_core.

use std::cmp::Reverse;

use super::baseline::{Matrix, PEAK_THRESHOLD};
use super::geometry::Geometry;
use super::packet::NODE_COUNT;
use super::tracker::Contact;

pub(super) const ROWS: usize = 40;
pub(super) const COLUMNS: usize = 60;
pub(super) const NOISE: i32 = 100;
pub(super) const COORDINATE_REDUCTION: i32 = 25;
const WORDS: usize = NODE_COUNT.div_ceil(64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Nodes([u64; WORDS]);

impl Default for Nodes {
    fn default() -> Self { Self([0; WORDS]) }
}

impl Nodes {
    pub(super) fn set(&mut self, index: usize) {
        self.0[index / 64] |= 1 << (index % 64);
    }

    pub(super) fn has(&self, index: usize) -> bool {
        self.0[index / 64] & (1 << (index % 64)) != 0
    }

    pub(super) fn any(&self) -> bool {
        self.0.iter().any(|&word| word != 0)
    }

    pub(super) fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }

    pub(super) fn intersect(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|index| self.0[index] & other.0[index]))
    }

    pub(super) fn without(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|index| self.0[index] & !other.0[index]))
    }

    pub(super) fn union(&mut self, other: &Self) {
        for (word, &additional) in self.0.iter_mut().zip(&other.0) {
            *word |= additional;
        }
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().copied().enumerate().flat_map(|(index, mut word)| {
            std::iter::from_fn(move || {
                if word == 0 { return None; }
                let offset = word.trailing_zeros() as usize;
                word &= word - 1;
                Some(index * 64 + offset)
            })
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Peak {
    pub(super) index: usize,
    pub(super) value: i32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Domain {
    pub(super) label: usize,
    pub(super) nodes: Nodes,
    pub(super) peaks: Vec<Peak>,
}

pub(super) fn neighbors8(index: usize) -> impl Iterator<Item = usize> {
    let (row, column) = (index / COLUMNS, index % COLUMNS);
    (row.saturating_sub(1)..=(row + 1).min(ROWS - 1)).flat_map(move |other| {
        (column.saturating_sub(1)..=(column + 1).min(COLUMNS - 1)).filter_map(move |column| {
            let adjacent = other * COLUMNS + column;
            (adjacent != index).then_some(adjacent)
        })
    })
}

pub(super) fn neighbors4(index: usize) -> impl Iterator<Item = usize> {
    let (row, column) = (index / COLUMNS, index % COLUMNS);
    [
        (row > 0).then(|| index - COLUMNS),
        (column > 0).then(|| index - 1),
        (column + 1 < COLUMNS).then_some(index + 1),
        (row + 1 < ROWS).then_some(index + COLUMNS),
    ].into_iter().flatten()
}

pub(super) fn projection(delta: &Matrix) -> Matrix {
    delta.map(|value| if value >= NOISE { value } else { 0 })
}

pub(super) fn strict(delta: &Matrix) -> Matrix {
    delta.map(|value| if value > NOISE { value } else { 0 })
}

pub(super) fn coordinate_filter(delta: &Matrix, maximum: i32) -> Matrix {
    if maximum < PEAK_THRESHOLD + 100 {
        return *delta;
    }
    let mut filtered = projection(delta);
    for row in 1..ROWS - 1 {
        for column in 1..COLUMNS - 1 {
            let index = row * COLUMNS + column;
            let current = delta[index];
            if current < 1 { continue; }
            let mut similar_low = 0;
            let mut large_gap = 0;
            for neighbor in neighbors8(index).map(|index| delta[index]).filter(|&value| value >= 1) {
                let difference = (current - neighbor).abs();
                similar_low += u8::from(difference < 38 && neighbor < 160);
                large_gap += u8::from(difference > PEAK_THRESHOLD);
            }
            if similar_low > 2 || (similar_low > 1 && large_gap == 0) {
                filtered[index] = 0;
            }
        }
    }
    filtered
}

pub(super) fn peaks(delta: &Matrix) -> Vec<Peak> {
    delta.iter().copied().enumerate().filter_map(|(index, value)| {
        (value >= PEAK_THRESHOLD && neighbors8(index).all(|neighbor| delta[neighbor] <= value))
            .then_some(Peak { index, value })
    }).collect()
}

fn positive_cross_average(delta: &Matrix, index: usize) -> i32 {
    let (total, count) = neighbors4(index).map(|other| delta[other]).filter(|&item| item > 0)
        .fold((delta[index], 1), |(total, count), item| (total + item, count + 1));
    total / count
}

pub(super) fn remove_equal_neighbors(delta: &Matrix, mut peaks: Vec<Peak>) -> Vec<Peak> {
    peaks.sort_by_key(|peak| Reverse(peak.value));
    let mut enabled = vec![true; peaks.len()];
    for (index, pair) in peaks.windows(2).enumerate() {
        let [first, second] = [pair[0], pair[1]];
        let separation = (first.index / COLUMNS).abs_diff(second.index / COLUMNS)
            + (first.index % COLUMNS).abs_diff(second.index % COLUMNS);
        if first.value == second.value && separation < 2 {
            let remove = usize::from(positive_cross_average(delta, second.index)
                < positive_cross_average(delta, first.index));
            enabled[index + remove] = false;
        }
    }
    peaks.into_iter().zip(enabled).filter_map(|(peak, enabled)| enabled.then_some(peak)).take(32).collect()
}

pub(super) fn domains(filtered: &Matrix, peaks: &[Peak], orthogonal: bool) -> Vec<Domain> {
    let mut remaining = filtered.map(|value| value > 0);
    let mut lookup = [None; NODE_COUNT];
    for &peak in peaks { lookup[peak.index] = Some(peak); }
    let mut found = Vec::with_capacity(peaks.len());
    let mut queue = Vec::new();
    for first in 0..NODE_COUNT {
        if !remaining[first] { continue; }
        queue.clear();
        queue.push(first);
        remaining[first] = false;
        let mut nodes = Nodes::default();
        nodes.set(first);
        let mut at = 0;
        while let Some(&current) = queue.get(at) {
            at += 1;
            let mut visit = |neighbor: usize| {
                if remaining[neighbor] {
                    remaining[neighbor] = false;
                    nodes.set(neighbor);
                    queue.push(neighbor);
                }
            };
            if orthogonal {
                neighbors4(current).for_each(&mut visit);
            } else {
                neighbors8(current).for_each(&mut visit);
            }
        }
        let domain_peaks: Vec<_> = nodes.iter().filter_map(|index| lookup[index]).collect();
        if !domain_peaks.is_empty() {
            found.push(Domain { label: found.len() + 1, nodes, peaks: domain_peaks });
        }
    }
    found
}

pub(super) fn coordinate_groups(
    mut groups: Vec<Domain>,
    labels: &Matrix,
    delta: &Matrix,
    peaks: &[Peak],
) -> Vec<Domain> {
    let mut labeled = Nodes::default();
    for group in &groups {
        labeled.union(&group.nodes);
    }
    let mut additions = vec![Nodes::default(); groups.len()];
    for domain in domains(labels, peaks, true) {
        let mut owners = groups.iter().enumerate().filter_map(|(index, group)| {
            group.nodes.intersect(&domain.nodes).any().then_some(index)
        });
        if let Some(owner) = owners.next() {
            if owners.next().is_none() {
                additions[owner].union(&domain.nodes.without(&labeled));
            }
        }
    }
    for (group, added) in groups.iter_mut().zip(additions) {
        group.nodes.union(&added);
    }
    if groups.len() < 2 {
        return groups;
    }
    let representatives: Vec<Option<Peak>> = groups.iter().map(|group| {
        group.peaks.iter().copied().rev().max_by_key(|peak| peak.value)
    }).collect();
    let active: Vec<bool> = representatives.iter().map(|representative| {
        representative.is_some_and(|first| {
            representatives.iter().flatten().any(|second| {
                let row = (first.index / COLUMNS).abs_diff(second.index / COLUMNS);
                let column = (first.index % COLUMNS).abs_diff(second.index % COLUMNS);
                row * row + column * column > 49
            })
        })
    }).collect();
    if !active.iter().any(|&value| value) {
        return groups;
    }
    let mut labeled = Nodes::default();
    for group in &groups {
        labeled.union(&group.nodes);
    }
    let mut growth: Vec<Nodes> = groups.iter().map(|group| group.nodes).collect();
    for (index, &value) in delta.iter().enumerate() {
        if value <= COORDINATE_REDUCTION || labeled.has(index) {
            continue;
        }
        for ((group, &active), target) in groups.iter().zip(&active).zip(&mut growth) {
            if active && neighbors4(index).any(|neighbor| group.nodes.has(neighbor)) {
                target.set(index);
            }
        }
    }
    for (group, nodes) in groups.iter_mut().zip(growth) {
        group.nodes = nodes;
    }
    groups
}

fn map_edge(value: i32, maximum: i32, low_edge_bias: bool) -> i32 {
    const EDGE: i32 = 600;
    const BASE: i32 = 2700;
    const GAIN: i32 = 4350;
    if value < EDGE {
        let mapped = (GAIN * (EDGE - value) / BASE).min(EDGE - 1);
        EDGE - mapped - i32::from(low_edge_bias)
    } else if value > maximum - EDGE {
        let start = maximum - EDGE;
        start + (GAIN * (value - start) / BASE).min(EDGE - 1)
    } else {
        value
    }
}

pub(super) fn contact(delta: &Matrix, domain: &Domain, geometry: &Geometry) -> Option<Contact> {
    let mut denominator = 0;
    let mut row_sum = 0.0f32;
    let mut column_sum = 0.0f32;
    for index in domain.nodes.iter() {
        let weight = (delta[index] - COORDINATE_REDUCTION).max(0);
        denominator += weight;
        row_sum += (weight * geometry.rows[index / COLUMNS] * 10) as f32;
        column_sum += (weight * geometry.columns[index % COLUMNS] * 10) as f32;
    }
    if denominator == 0 {
        return None;
    }
    let coordinate = |weighted: f32, maximum| ((weighted / denominator as f32 + 0.5) as i32).clamp(0, maximum - 1);
    Some(Contact {
        x: map_edge(coordinate(column_sum, geometry.width), geometry.width, false),
        y: map_edge(coordinate(row_sum, geometry.height), geometry.height, true),
        peak: domain.peaks.iter().map(|peak| peak.value).fold(0, i32::max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_noise_edges_plateau_ties_and_the_spatial_connectivity() {
        let mut delta = [0; NODE_COUNT];
        delta[0] = 220;
        delta[1] = 220;
        delta[2] = 100;
        assert_eq!(projection(&delta)[2], 100);
        assert_eq!(strict(&delta)[2], 0);
        let plateau = remove_equal_neighbors(&delta, peaks(&delta));
        assert_eq!(plateau, [Peak { index: 0, value: 220 }]);
        delta[2 * COLUMNS + 3] = 500;
        delta[COLUMNS + 2] = 130;
        let candidates = remove_equal_neighbors(&delta, peaks(&delta));
        assert_eq!(domains(&strict(&delta), &candidates, false).len(), 1);
        assert_eq!(domains(&strict(&delta), &candidates, true).len(), 2);
        let result = coordinate_filter(&delta, 500);
        assert_eq!(result[2 * COLUMNS + 3], 500);
        assert_eq!(coordinate_filter(&delta, 319), delta);
    }
}
