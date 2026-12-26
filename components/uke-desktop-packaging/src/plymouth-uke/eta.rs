// SPDX-License-Identifier: GPL-2.0-or-later
//! Estimate only the current provider's progress phase. Start a new Eta
//! whenever the provider, phase or unit of progress changes.

const MIN_SAMPLES: usize = 5;
// Retain eight seconds even with two percentage changes per second.
const CAPACITY: usize = 17;
const MIN_SPAN_MS: u64 = 8_000;
const MAX_GAP_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    percent: u32,
    ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Eta {
    samples: [Sample; CAPACITY],
    len: usize,
    last_seen_ms: u64,
}

impl Eta {
    pub fn observe(&mut self, percent: u32, monotonic_ms: u64) {
        // Completion still needs a provider result. Never extrapolate past it.
        if percent >= 100 {
            *self = Self::default();
            return;
        }
        if let Some(last) = self.samples[..self.len].last() {
            if monotonic_ms < self.last_seen_ms
                || percent < last.percent
                || monotonic_ms - last.ms >= MAX_GAP_MS
            {
                self.len = 0;
            } else if percent == last.percent {
                // Heartbeats must not push the last progress timestamp forward.
                self.last_seen_ms = monotonic_ms;
                return;
            } else if monotonic_ms == last.ms || percent - last.percent > 20 {
                // Batched notifications and large jumps break rate continuity.
                self.len = 0;
            }
        }
        self.last_seen_ms = monotonic_ms;
        if self.len == CAPACITY {
            self.samples.rotate_left(1);
            self.len -= 1;
        }
        self.samples[self.len] = Sample {
            percent,
            ms: monotonic_ms,
        };
        self.len += 1;
    }

    pub fn seconds(&self, monotonic_ms: u64) -> Option<u32> {
        if self.len < MIN_SAMPLES || monotonic_ms < self.last_seen_ms {
            return None;
        }
        let mut window = &self.samples[..self.len];
        let last = window.last()?;
        // Use the shortest recent window meeting both confidence criteria.
        while window.len() > MIN_SAMPLES && last.ms - window[1].ms >= MIN_SPAN_MS {
            window = &window[1..];
        }
        let first = window[0];
        let span = last.ms - first.ms;
        let age = monotonic_ms - last.ms;
        // Give the provider two ordinary reporting intervals to advance.
        let expiry = (2 * span / (window.len() as u64 - 1)).clamp(2_000, MAX_GAP_MS);
        if span < MIN_SPAN_MS || age >= expiry {
            return None;
        }

        // Compare each interval's time per percentage point with the entire
        // window. This accepts unequal steps, but suppresses stalls and bursts
        // even when they cancel out in the overall rate. Products are bounded
        // by 16 gaps of under 30 s and fewer than 100 percentage points.
        let progress = u64::from(last.percent - first.percent);
        for pair in window.windows(2) {
            let elapsed = (pair[1].ms - pair[0].ms) * progress;
            let expected = span * u64::from(pair[1].percent - pair[0].percent);
            if 3 * elapsed.abs_diff(expected) > expected {
                return None;
            }
        }
        let remaining_ms = (span * u64::from(100 - last.percent)).div_ceil(progress);
        if age >= remaining_ms {
            return None;
        }
        Some((remaining_ms - age).div_ceil(1_000) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady() -> Eta {
        let mut eta = Eta::default();
        for n in 0..5 {
            eta.observe(20 + 5 * n, u64::from(n) * 5_000);
        }
        eta
    }

    #[test]
    fn estimates_from_observed_deltas_even_if_start_was_missed() {
        let mut eta = steady();
        assert_eq!(eta.seconds(20_000), Some(60));
        assert_eq!(eta.seconds(21_100), Some(59));
        eta.observe(43, 23_000);
        eta.observe(50, 30_000);
        assert_eq!(eta.seconds(30_000), Some(50));
    }

    #[test]
    fn frequent_updates_can_still_accumulate_enough_history() {
        for interval in [500, 1_000, 2_000, 5_000] {
            let mut eta = Eta::default();
            for n in 0..=80 {
                eta.observe(n, u64::from(n) * interval);
            }
            assert_eq!(
                eta.seconds(80 * interval),
                Some((20 * interval / 1_000) as u32)
            );
        }
    }

    #[test]
    fn requires_enough_distinct_samples_and_elapsed_time() {
        let mut eta = Eta::default();
        assert_eq!(eta.seconds(0), None);
        for n in 0..4 {
            eta.observe(n, u64::from(n) * 3_000);
        }
        eta.observe(3, 12_000);
        assert_eq!(eta.seconds(12_000), None);
        for n in 0..10 {
            eta.observe(n, 15_000 + u64::from(n) * 100);
        }
        assert_eq!(eta.seconds(16_000), None);
    }

    #[test]
    fn heartbeats_cannot_keep_a_stalled_estimate_alive() {
        let mut eta = steady();
        for ms in [22_000, 26_000, 30_000] {
            eta.observe(40, ms);
        }
        assert_eq!(eta.seconds(30_000), None);
        eta.observe(41, 52_000);
        assert_eq!(eta.seconds(52_000), None);
    }

    #[test]
    fn discontinuities_require_a_new_window() {
        for (percent, ms) in [
            (39, 25_000),
            (100, 25_000),
            (u32::MAX, 25_000),
            (75, 25_000),
            (45, 20_000),
            (45, 19_000),
            (45, u64::MAX),
        ] {
            let mut eta = steady();
            eta.observe(percent, ms);
            assert_eq!(eta.seconds(ms), None);
        }
        assert_eq!(steady().seconds(19_999), None);
        assert_eq!(steady().seconds(u64::MAX), None);
    }

    #[test]
    fn tolerates_jitter_but_rejects_noisy_and_changing_rates() {
        let mut eta = Eta::default();
        for (percent, ms) in [(0, 0), (5, 5_200), (10, 9_900), (15, 15_100), (20, 20_000)] {
            eta.observe(percent, ms);
        }
        assert_eq!(eta.seconds(20_000), Some(80));
        eta.observe(25, 21_000);
        eta.observe(30, 30_000);
        assert_eq!(eta.seconds(30_000), None);
        for n in 1..=4 {
            eta.observe(30 + 5 * n, 30_000 + u64::from(n) * 10_000);
        }
        assert_eq!(eta.seconds(70_000), Some(100));
    }

    #[test]
    fn stays_bounded_and_never_claims_completion() {
        let mut eta = Eta::default();
        for n in 0..5 {
            eta.observe(91 + 2 * n, u64::MAX - 10_000 + u64::from(n) * 2_000);
        }
        assert_eq!(eta.seconds(u64::MAX - 2_000), Some(1));
        assert_eq!(eta.seconds(u64::MAX - 1_000), None);
        eta.observe(100, u64::MAX);
        assert_eq!(eta.seconds(u64::MAX), None);
    }
}
