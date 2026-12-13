// SPDX-License-Identifier: Apache-2.0
// Domain merging and retained split history from the NT36532 TouchCore.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::baseline::Matrix;
use super::matrix::{COLUMNS, Domain, Nodes, Peak, neighbors8};
use super::packet::NODE_COUNT;
use super::projection::{Axis, Plan, apply_plan, history_plan, peak_plan, previous_labels};

#[derive(Clone)]
pub(super) struct Merge {
    nodes: Nodes,
    axis: Axis,
    blocks: Vec<usize>,
}

fn overlaps(first: &Nodes, second: &Nodes) -> bool {
    first.intersect(second).any()
}

fn distance_squared(first: usize, second: usize) -> usize {
    let rows = (first / COLUMNS).abs_diff(second / COLUMNS);
    let columns = (first % COLUMNS).abs_diff(second % COLUMNS);
    rows * rows + columns * columns
}

pub(super) fn peak_set(domain: &Domain) -> Nodes {
    let mut nodes = Nodes::default();
    for peak in &domain.peaks {
        nodes.set(peak.index);
    }
    nodes
}

fn merge_domain(target: &mut Domain, source: &Domain) {
    target.nodes.union(&source.nodes);
    target.peaks.extend_from_slice(&source.peaks);
}

fn nearest_peak_groups(filtered: &Matrix, peaks: &[Peak]) -> Vec<Domain> {
    let mut owners: Vec<Option<usize>> = vec![None; NODE_COUNT];
    let mut queue = Vec::with_capacity(17 * 17);
    for (peak_id, peak) in peaks.iter().enumerate() {
        let mut visited = Nodes::default();
        let (peak_row, peak_column) = (peak.index / COLUMNS, peak.index % COLUMNS);
        queue.clear();
        queue.push(peak.index);
        visited.set(peak.index);
        let mut head = 0;
        while head < queue.len() {
            let index = queue[head];
            head += 1;
            let fitness = |id: usize| {
                (distance_squared(index, peaks[id].index), Reverse(peaks[id].value))
            };
            if owners[index].is_none_or(|owner| fitness(peak_id) < fitness(owner)) {
                owners[index] = Some(peak_id);
            }
            for neighbor in neighbors8(index) {
                if !visited.has(neighbor)
                    && (neighbor / COLUMNS).abs_diff(peak_row) <= 8
                    && (neighbor % COLUMNS).abs_diff(peak_column) <= 8
                    && (1..=peak.value).contains(&filtered[neighbor])
                {
                    visited.set(neighbor);
                    queue.push(neighbor);
                }
            }
        }
    }
    let mut nodes = vec![Nodes::default(); peaks.len()];
    for (index, owner) in owners.into_iter().enumerate() {
        if let Some(owner) = owner {
            nodes[owner].set(index);
        }
    }
    nodes.into_iter()
        .zip(peaks.iter().copied())
        .filter(|(nodes, _)| nodes.any())
        .enumerate()
        .map(|(index, (nodes, peak))| Domain { label: index + 1, nodes, peaks: vec![peak] })
        .collect()
}

struct FrameGroups<'a> {
    filtered: &'a Matrix,
    domains: &'a [Domain],
    peaks: &'a [Peak],
    projection_groups: &'a [Domain],
}

#[derive(Default)]
pub(super) struct History {
    pub(super) domains: Vec<Domain>,
    pub(super) groups: Vec<Domain>,
    pub(super) plans: Vec<Plan>,
    sets: Vec<Nodes>,
    merges: Vec<Merge>,
}

impl Merge {
    fn matches(&self, domain: &Domain, axis: Option<Axis>) -> bool {
        self.blocks.iter().sum::<usize>() == domain.peaks.len()
            && overlaps(&self.nodes, &domain.nodes)
            && axis.is_none_or(|axis| self.axis == axis)
    }
}

fn groups_by_peak(groups: &[Domain]) -> BTreeMap<usize, &Domain> {
    groups.iter()
        .filter(|group| group.peaks.len() == 1)
        .map(|group| (group.peaks[0].index, group))
        .collect()
}

fn apply_blocks(
    frame: &FrameGroups<'_>,
    domain: &Domain,
    history: &Merge,
    peaks: &[Peak],
    projected: &BTreeMap<usize, &Domain>,
) -> Option<Vec<Domain>> {
    let plan = history_plan(frame.filtered, peaks, history.axis);
    let split = apply_plan(domain, &plan);
    let split_groups = split.as_deref().map(groups_by_peak);
    let groups = split_groups.as_ref().unwrap_or(projected);
    let mut offset = 0;
    let mut combined = Vec::with_capacity(history.blocks.len());
    for &size in &history.blocks {
        let mut block = Domain::default();
        for peak in &peaks[offset..offset + size] {
            merge_domain(&mut block, groups.get(&peak.index)?);
        }
        combined.push(block);
        offset += size;
    }
    (!combined.is_empty()).then_some(combined)
}

impl History {
    pub(super) fn apply(
        &self,
        filtered: &Matrix,
        domains: &[Domain],
        peaks: &[Peak],
        projection_groups: &[Domain],
        peak_was_filtered: bool,
    ) -> Vec<Domain> {
        let frame = FrameGroups { filtered, domains, peaks, projection_groups };
        let order: BTreeMap<usize, usize> =
            peaks.iter().enumerate().map(|(rank, peak)| (peak.index, rank)).collect();
        let projected = groups_by_peak(frame.projection_groups);
        let mut selected = Vec::with_capacity(projection_groups.len());
        for domain in frame.domains {
            let set = peak_set(domain);
            if domain.peaks.len() < 2 {
                selected.extend(
                    projection_groups.iter().filter(|group| group.peaks.iter()
                        .any(|peak| set.has(peak.index))).cloned(),
                );
                continue;
            }
            let ordered: Vec<Peak> = frame.peaks.iter().copied()
                .filter(|peak| set.has(peak.index)).collect();
            if let [first, second] = domain.peaks.as_slice() {
                let row = (first.index / COLUMNS).abs_diff(second.index / COLUMNS);
                let column = (first.index % COLUMNS).abs_diff(second.index % COLUMNS);
                if row.max(column) <= 2 && row.min(column) <= 1 {
                    selected.push(Domain { label: 0, nodes: domain.nodes, peaks: ordered });
                } else if frame.domains.len() > 1 && peak_was_filtered
                    && ordered.iter().all(|peak| projected.contains_key(&peak.index))
                {
                    selected.extend(ordered.iter().map(|peak| projected[&peak.index].clone()));
                } else {
                    selected.extend(nearest_peak_groups(frame.filtered, &ordered));
                }
                continue;
            }

            let plan = peak_plan(frame.filtered, domain);
            let planned_axis = plan.as_ref().map(|plan| plan.axis);
            let mut candidates = self.merges.iter().filter(|entry| entry.matches(domain, planned_axis));
            let candidate = candidates.next().filter(|_| candidates.next().is_none());
            let restored = planned_axis
                .filter(|_| candidate.is_none() && !self.sets.contains(&set))
                .filter(|_| previous_labels(domain, &self.groups).is_some())
                .map(|axis| Merge {
                    nodes: domain.nodes,
                    axis,
                    blocks: vec![1; domain.peaks.len()],
                });
            let active = candidate.or(restored.as_ref());
            let mut spatial = Vec::new();
            let mut ranks = Vec::new();
            if let Some(axis) = planned_axis.or(active.map(|entry| entry.axis)) {
                spatial.clone_from(&domain.peaks);
                spatial.sort_by_key(|peak| axis.coordinate(peak.index));
                ranks.extend(spatial.iter().map(|peak| order[&peak.index]));
            }
            let ordered_history = !ranks.is_empty() && ranks.windows(2).all(|pair| pair[0] < pair[1]);
            if let Some(history) = active.filter(|history| {
                history.blocks.iter().any(|&size| size > 1) || domains.len() > 1 || ordered_history
            }) {
                if let Some(groups) = apply_blocks(&frame, domain, history, &spatial, &projected) {
                    selected.extend(groups);
                    continue;
                }
            }
            if ordered_history {
                selected.extend(spatial.iter().map(|peak| {
                    projected.get(&peak.index).copied().cloned().unwrap_or_default()
                }));
            } else if domains.len() == 1 && !ranks.is_empty() && self.sets.contains(&set) {
                let mut runs: Vec<(usize, Domain)> = Vec::new();
                for (peak, rank) in spatial.iter().zip(ranks) {
                    let group = projected.get(&peak.index).copied().cloned().unwrap_or_default();
                    if let Some((previous, combined)) = runs.last_mut().filter(|(previous, _)| rank < *previous) {
                        merge_domain(combined, &group);
                        *previous = rank;
                    } else {
                        runs.push((rank, group));
                    }
                }
                selected.extend(runs.into_iter().map(|(_, group)| group));
            } else {
                selected.extend(nearest_peak_groups(frame.filtered, &ordered));
            }
        }
        selected.sort_by_key(|domain| domain.peaks.iter()
            .map(|peak| order[&peak.index]).min().unwrap_or(usize::MAX));
        for (index, group) in selected.iter_mut().enumerate() {
            group.label = index + 1;
        }
        selected
    }

    pub(super) fn remember(
        &mut self,
        filtered: &Matrix,
        domains: Vec<Domain>,
        peaks: &[Peak],
        groups: &[Domain],
        plans: Vec<Plan>,
        palm: bool,
    ) {
        let order: BTreeMap<usize, usize> =
            peaks.iter().enumerate().map(|(rank, peak)| (peak.index, rank)).collect();
        let mut merges = Vec::new();
        if !palm {
            for domain in &domains {
                let plan = peak_plan(filtered, domain);
                let planned_axis = plan.as_ref().map(|plan| plan.axis);
                let mut candidates = self.merges.iter().filter(|entry| entry.matches(domain, planned_axis));
                let axis = planned_axis.or_else(|| {
                    let candidate = candidates.next()?;
                    candidates.next().is_none().then_some(candidate.axis)
                });
                let Some(axis) = axis else { continue };
                let set = peak_set(domain);
                let mut belonging: Vec<&Domain> = groups.iter().filter(|group| {
                    group.peaks.iter().any(|peak| set.has(peak.index))
                }).collect();
                if belonging.iter().map(|group| group.peaks.len()).sum::<usize>() != domain.peaks.len() {
                    continue;
                }
                belonging.sort_by_key(|group| {
                    group.peaks.iter().map(|peak| axis.coordinate(peak.index)).min()
                });
                let merged = belonging.iter().any(|group| group.peaks.len() > 1);
                if !merged && !self.merges.iter().any(|entry| entry.matches(domain, Some(axis))) {
                    if domain.peaks.len() < 3 {
                        continue;
                    }
                    let ranks: Vec<usize> = belonging.iter().flat_map(|group| group.peaks.iter())
                        .map(|peak| order[&peak.index]).collect();
                    let recovered = previous_labels(domain, &self.groups).is_some() && !self.sets.contains(&set);
                    if !ranks.windows(2).all(|pair| pair[0] < pair[1]) && !recovered {
                        continue;
                    }
                }
                merges.push(Merge {
                    nodes: domain.nodes,
                    axis,
                    blocks: belonging.iter().map(|group| group.peaks.len()).collect(),
                });
            }
        }
        if palm || (plans.is_empty() && peaks.len() < 2) {
            self.plans.clear();
        } else if !plans.is_empty() {
            self.plans = plans;
        }
        self.sets = if palm { Vec::new() } else { domains.iter().map(peak_set).collect() };
        self.domains = domains;
        self.merges = merges;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_partitions_equal_distance_by_peak_strength_then_input_order() {
        let row = 10 * COLUMNS;
        let weak = Peak { index: row + 3, value: 350 };
        let strong = Peak { index: row + 7, value: 450 };
        let mut filtered = [0; NODE_COUNT];
        filtered[row + 3..=row + 7].fill(120);
        filtered[weak.index] = weak.value;
        filtered[strong.index] = strong.value;
        let groups = nearest_peak_groups(&filtered, &[weak, strong]);
        assert!(!groups[0].nodes.has(row + 5));
        assert!(groups[1].nodes.has(row + 5));
        let strong = Peak { value: weak.value, ..strong };
        filtered[strong.index] = strong.value;
        let groups = nearest_peak_groups(&filtered, &[weak, strong]);
        assert!(groups[0].nodes.has(row + 5));
        assert!(!groups[1].nodes.has(row + 5));
    }
}
