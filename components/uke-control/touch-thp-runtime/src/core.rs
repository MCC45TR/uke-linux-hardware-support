// SPDX-License-Identifier: Apache-2.0
// Frame processing and retained state from the NT36532 TouchCore.

use super::baseline::{PEAK_THRESHOLD, Reference};
use super::daemon::Contacts;
use super::geometry::Geometry;
use super::history::History;
use super::input::Slot;
use super::matrix;
use super::packet::Frame;
use super::palm::PalmState;
use super::projection::{peak_groups, peak_plan};
use super::tracker::Tracker;

pub struct TouchCore {
    geometry: Geometry,
    baseline: Reference,
    tracker: Tracker,
    palm: PalmState,
    history: History,
}

impl TouchCore {
    pub fn new(geometry: &Geometry) -> Self {
        Self {
            geometry: geometry.clone(),
            baseline: Reference::default(),
            tracker: Tracker::default(),
            palm: PalmState::default(),
            history: History::default(),
        }
    }
}

impl Contacts for TouchCore {
    fn reset_from(&mut self, reference: &Frame) {
        self.baseline.reset_from(reference);
        self.tracker.reset();
        self.palm = PalmState::default();
        self.history = History::default();
    }

    fn process(&mut self, frame: &Frame) -> &[Slot] {
        let (delta, maximum) = self.baseline.difference(frame);
        let coordinate_delta = matrix::coordinate_filter(&delta, maximum);
        let projected = matrix::projection(&delta);
        let coordinate_labels = if maximum >= PEAK_THRESHOLD + 100 {
            &coordinate_delta
        } else {
            &projected
        };
        let strict = matrix::strict(&delta);
        let search = matrix::peaks(&delta);
        let local_peak_count = search.len();
        let peaks = matrix::remove_equal_neighbors(&delta, search);
        let domains = matrix::domains(&strict, &peaks, false);
        let palm = self.palm.update(&delta, &peaks, &domains, &self.history.domains, maximum);
        let processing = if palm { &[] } else { domains.as_slice() };
        let plans = processing.iter().filter_map(|domain| peak_plan(&projected, domain)).collect();
        let mut groups = peak_groups(&projected, processing, &self.history.plans, &self.history.groups);
        if processing.iter().any(|domain| domain.peaks.len() > 1) {
            groups = self.history.apply(&projected, processing, &peaks, &groups, local_peak_count > peaks.len());
        }
        self.history.remember(&projected, domains, &peaks, &groups, plans, palm);
        self.history.groups = matrix::coordinate_groups(groups, coordinate_labels, &coordinate_delta, &peaks);
        let contacts: Vec<_> = self.history.groups.iter()
            .filter_map(|domain| matrix::contact(&coordinate_delta, domain, &self.geometry))
            .collect();
        self.baseline.advance(frame, maximum, local_peak_count != 0);
        self.tracker.update(&contacts)
    }
}
