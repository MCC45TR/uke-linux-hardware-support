// SPDX-License-Identifier: Apache-2.0
// NT36532 reference refresh from the retained nvt_touch_core.

use super::packet::{Frame, NODE_COUNT};

pub type Matrix = [i32; NODE_COUNT];
pub const PEAK_THRESHOLD: i32 = 220;

#[derive(Default)]
pub struct Reference {
    matrix: Option<Box<Matrix>>,
    refresh: usize,
    previous_counter: Option<u16>,
    previous_peak: bool,
}

impl Reference {
    pub fn difference(&mut self, frame: &Frame) -> (Matrix, i32) {
        let baseline = self.matrix.get_or_insert_with(|| {
            self.previous_counter = Some(frame.counter);
            Box::new(frame.matrix)
        });
        let delta = std::array::from_fn(|index| frame.matrix[index] - baseline[index]);
        let maximum = delta.iter().copied().max().unwrap_or(i32::MIN);
        (delta, maximum)
    }

    pub fn advance(&mut self, frame: &Frame, maximum: i32, peak_active: bool) {
        if matches!(frame.scan_mode, 2 | 4)
            && self.previous_counter != Some(frame.counter)
            && maximum <= PEAK_THRESHOLD
            && !self.previous_peak
        {
            if self.refresh < 8 {
                self.refresh += 1;
            } else {
                if let Some(baseline) = self.matrix.as_mut() {
                    **baseline = frame.matrix;
                }
                self.refresh = 0;
            }
        } else {
            self.refresh = 0;
        }
        self.previous_counter = Some(frame.counter);
        self.previous_peak = peak_active;
    }

    pub fn reset_from(&mut self, frame: &Frame) {
        *self = Self { matrix: Some(Box::new(frame.matrix)), previous_counter: Some(frame.counter), ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(counter: u16) -> Frame {
        Frame { matrix: [10; NODE_COUNT], counter, scan_mode: 4 }
    }

    #[test]
    fn refreshes_on_the_ninth_qualified_frame_and_resets_on_repeats_or_peaks() {
        let mut reference = Reference::default();
        let mut initial = sample(0);
        initial.matrix = [0; NODE_COUNT];
        assert_eq!(reference.difference(&initial).1, 0);
        for counter in 1..=8 {
            let frame = sample(counter);
            assert_eq!(reference.difference(&frame).1, 10);
            reference.advance(&frame, 10, false);
        }
        let frame = sample(8);
        reference.advance(&frame, 10, false);
        assert_eq!(reference.difference(&sample(9)).1, 10);
        reference.advance(&sample(9), 10, true);
        reference.advance(&sample(10), 10, false);
        for counter in 11..=19 {
            let frame = sample(counter);
            assert_eq!(reference.difference(&frame).1, 10);
            reference.advance(&frame, 10, false);
        }
        assert_eq!(reference.difference(&sample(20)).1, 0);
    }
}
