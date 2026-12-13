// SPDX-License-Identifier: Apache-2.0
// Projection and group assignment from the NT36532 TouchCore.

use std::cmp::{Ordering, Reverse};

use super::baseline::Matrix;
use super::matrix::{COLUMNS, Domain, Nodes, Peak, ROWS};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Axis {
    Columns,
    Rows,
}

impl Axis {
    pub(super) fn coordinate(self, node: usize) -> usize {
        match self {
            Self::Columns => node % COLUMNS,
            Self::Rows => node / COLUMNS,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Plan {
    pub(super) axis: Axis,
    pub(super) cuts: Vec<usize>,
}

#[derive(Clone, Copy, Default)]
struct Profile {
    span: usize,
    sum: i32,
    average: i32,
    peak: i32,
}

impl Profile {
    fn score(self) -> i32 {
        self.sum + self.peak
    }
}

fn profiles(filtered: &Matrix, axis: Axis) -> Vec<Profile> {
    let (lines, width) = match axis {
        Axis::Columns => (COLUMNS, ROWS),
        Axis::Rows => (ROWS, COLUMNS),
    };
    (0..lines)
        .map(|line| {
            let mut first = None;
            let mut last = 0;
            let mut count = 0;
            let mut profile = Profile::default();
            for position in 0..width {
                let index = match axis {
                    Axis::Columns => position * COLUMNS + line,
                    Axis::Rows => line * COLUMNS + position,
                };
                let value = filtered[index];
                if value != 0 {
                    first.get_or_insert(position);
                    last = position;
                    count += 1;
                    profile.sum += value;
                    profile.peak = profile.peak.max(value);
                }
            }
            if let Some(first) = first {
                profile.span = last - first;
                profile.average = profile.sum / count;
            }
            profile
        })
        .collect()
}

fn valley(profiles: &[Profile], left: usize, right: usize, axis: Axis) -> Option<usize> {
    let left_profile = profiles[left];
    let right_profile = profiles[right];
    let span_limit = match axis {
        Axis::Columns => 13,
        Axis::Rows => 7,
    };
    (left + 1..right)
        .filter(|&index| {
            let candidate = profiles[index];
            let (reference_sum, reference_peak) = match (index - left).cmp(&(right - index)) {
                Ordering::Less => (left_profile.sum, left_profile.peak),
                Ordering::Greater => (right_profile.sum, right_profile.peak),
                Ordering::Equal => {
                    let reference = if right_profile.average <= left_profile.average {
                        left_profile
                    } else {
                        right_profile
                    };
                    (reference.sum, left_profile.peak.max(right_profile.peak))
                }
            };
            candidate.span < span_limit
                && f64::from(candidate.sum) < f64::from(left_profile.sum) * 0.9
                && f64::from(candidate.sum) < f64::from(right_profile.sum) * 0.9
                && (candidate.sum as f32) < reference_sum as f32 * 0.75
                && (candidate.peak as f32) < reference_peak as f32 * 0.75
        })
        .min_by_key(|&index| (profiles[index].score(), Reverse(index)))
}

fn peak_coordinates(peaks: &[Peak], axis: Axis) -> Vec<usize> {
    let mut coordinates: Vec<usize> = peaks.iter().map(|peak| axis.coordinate(peak.index)).collect();
    coordinates.sort_unstable();
    coordinates
}

pub(super) fn peak_plan(filtered: &Matrix, domain: &Domain) -> Option<Plan> {
    if domain.peaks.len() < 2 {
        return None;
    }
    for axis in [Axis::Columns, Axis::Rows] {
        let coordinates = peak_coordinates(&domain.peaks, axis);
        if coordinates.windows(2).any(|pair| pair[0] == pair[1]) {
            continue;
        }
        let profiles = profiles(filtered, axis);
        let cuts = coordinates
            .windows(2)
            .map(|pair| valley(&profiles, pair[0], pair[1], axis))
            .collect::<Option<Vec<usize>>>();
        if let Some(cuts) = cuts {
            return Some(Plan { axis, cuts });
        }
    }
    None
}

pub(super) fn history_plan(filtered: &Matrix, peaks: &[Peak], axis: Axis) -> Plan {
    let profiles = profiles(filtered, axis);
    let cuts = peak_coordinates(peaks, axis)
        .windows(2)
        .map(|pair| {
            let (left, right) = (pair[0], pair[1]);
            (left + 1..right)
                .min_by_key(|&index| (profiles[index].score(), Reverse(index)))
                .unwrap_or(left)
        })
        .collect();
    Plan { axis, cuts }
}

pub(super) fn apply_plan(domain: &Domain, plan: &Plan) -> Option<Vec<Domain>> {
    let mut groups: Vec<Domain> = (0..=plan.cuts.len())
        .map(|index| Domain {
            label: domain.label + index,
            nodes: Nodes::default(),
            peaks: Vec::new(),
        })
        .collect();
    let owner = |node: usize| {
        let coordinate = plan.axis.coordinate(node);
        plan.cuts.partition_point(|&cut| cut < coordinate)
    };
    for node in domain.nodes.iter() {
        groups[owner(node)].nodes.set(node);
    }
    for &peak in &domain.peaks {
        groups[owner(peak.index)].peaks.push(peak);
    }
    groups
        .iter()
        .all(|group| group.nodes.any() && group.peaks.len() == 1)
        .then_some(groups)
}

pub(super) fn previous_labels(domain: &Domain, previous_groups: &[Domain]) -> Option<Vec<Domain>> {
    let mut groups = Vec::with_capacity(domain.peaks.len());
    let mut covered = Nodes::default();
    for previous in previous_groups {
        let nodes = domain.nodes.intersect(&previous.nodes);
        if !nodes.any() {
            continue;
        }
        let peaks: Vec<Peak> = domain
            .peaks
            .iter()
            .copied()
            .filter(|peak| nodes.has(peak.index))
            .collect();
        if peaks.len() != 1 || covered.has(peaks[0].index) {
            continue;
        }
        covered.set(peaks[0].index);
        groups.push(Domain { label: domain.label + groups.len(), nodes, peaks });
    }
    (groups.len() == domain.peaks.len()).then_some(groups)
}

pub(super) fn peak_groups(
    filtered: &Matrix,
    domains: &[Domain],
    previous_plans: &[Plan],
    previous_groups: &[Domain],
) -> Vec<Domain> {
    let mut groups = Vec::with_capacity(domains.len());
    for domain in domains {
        let split = peak_plan(filtered, domain)
            .and_then(|plan| apply_plan(domain, &plan))
            .or_else(|| {
                let mut candidates = previous_plans.iter().filter_map(|plan| apply_plan(domain, plan));
                let candidate = candidates.next()?;
                candidates.next().is_none().then_some(candidate)
            })
            .or_else(|| {
                if domain.peaks.len() > 1 {
                    previous_labels(domain, previous_groups)
                } else {
                    None
                }
            });
        match split {
            Some(split) => groups.extend(split),
            None => groups.push(domain.clone()),
        }
    }
    for (index, group) in groups.iter_mut().enumerate() {
        group.label = index + 1;
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tied_valleys_take_the_rightmost_cut_and_put_the_cut_into_the_left_group() {
        let mut filtered = [0; ROWS * COLUMNS];
        let mut nodes = Nodes::default();
        let row = 10 * COLUMNS;
        for column in 4..=8 {
            filtered[row + column] = 150;
            nodes.set(row + column);
        }
        filtered[row + 4] = 800;
        filtered[row + 8] = 800;
        let domain = Domain {
            label: 8,
            nodes,
            peaks: vec![
                Peak { index: row + 4, value: 800 },
                Peak { index: row + 8, value: 800 },
            ],
        };
        let plan = peak_plan(&filtered, &domain).unwrap();
        assert_eq!(plan, Plan { axis: Axis::Columns, cuts: vec![7] });
        assert_eq!(history_plan(&filtered, &domain.peaks, Axis::Columns), plan);
        let groups = apply_plan(&domain, &plan).unwrap();
        assert_eq!(groups[0].label, 8);
        assert_eq!(groups[1].label, 9);
        assert_eq!(groups[0].nodes.count(), 4);
        assert_eq!(groups[1].nodes.count(), 1);

        filtered[row + 5..row + 8].fill(800);
        assert!(peak_plan(&filtered, &domain).is_none());
        let original = std::slice::from_ref(&domain);
        let reused = peak_groups(&filtered, original, std::slice::from_ref(&plan), &[]);
        assert_eq!(reused.len(), 2);
        assert_eq!(reused[0].label, 1);
        assert_eq!(reused[0].nodes, groups[0].nodes);
        assert_eq!(reused[1].nodes, groups[1].nodes);
        let ambiguous = [plan.clone(), plan];
        assert_eq!(peak_groups(&filtered, original, &ambiguous, &[]).len(), 1);
        assert_eq!(peak_groups(&filtered, original, &ambiguous, &groups).len(), 2);
    }
}
