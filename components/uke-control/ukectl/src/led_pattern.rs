// SPDX-License-Identifier: MIT
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pattern {
    Steady,
    Blink,
    Breathe,
}

impl Pattern {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "steady" => Some(Self::Steady),
            "blink" => Some(Self::Blink),
            "breathe" => Some(Self::Breathe),
            _ => None,
        }
    }
}

// The kernel maps non-zero percentages to eight physical levels. Round up
// here so that the driver's integer division preserves the intended level.
pub(crate) struct Pulse {
    pub rgb: u32,
    pattern: Pattern,
    level: u32,
    start: Instant,
    duration: Duration,
}

impl Pulse {
    pub fn new(rgb: u32, pattern: Pattern, level: u32, seconds: u32, start: Instant) -> Option<Self> {
        if !(1..=0xffffff).contains(&rgb) || !(1..=8).contains(&level) || !(1..=10).contains(&seconds) {
            return None;
        }
        Some(Self { rgb, pattern, level, start, duration: Duration::from_secs(seconds.into()) })
    }

    // Return the brightness and the delay until the next actual change.
    // A late wakeup skips missed frames instead of replaying them.
    pub fn frame(&self, now: Instant) -> Option<(u32, Duration)> {
        let elapsed = now.saturating_duration_since(self.start);
        if elapsed >= self.duration { return None; }
        let (level, until) = match self.pattern {
            Pattern::Steady => (self.level, self.duration),
            Pattern::Blink => {
                let step = elapsed.as_millis() as u64 / 500;
                (if step % 2 == 0 { self.level } else { 0 }, Duration::from_millis((step + 1) * 500))
            }
            Pattern::Breathe => {
                let steps = u64::from(self.level) * 2;
                let step = elapsed.as_millis() as u64 * steps / 2000;
                let phase = step % steps;
                let level = if phase < steps / 2 { phase + 1 } else { steps - phase - 1 };
                (level as u32, Duration::from_millis(((step + 1) * 2000).div_ceil(steps)))
            }
        };
        Some(((level * 100).div_ceil(8), until.min(self.duration) - elapsed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_patterns_skip_late_frames_and_release() {
        let now = Instant::now();
        for pattern in [Pattern::Steady, Pattern::Blink, Pattern::Breathe] {
            for level in 1..=8 {
                let p = Pulse::new(1, pattern, level, 3, now).unwrap();
                let mut t = now;
                let mut levels = Vec::new();
                while let Some((percent, delay)) = p.frame(t) {
                    assert!(delay > Duration::ZERO && percent <= 100);
                    levels.push(percent * 8 / 100);
                    t += delay;
                }
                assert_eq!(t - now, Duration::from_secs(3));
                assert_eq!(levels.iter().max(), Some(&level));
                match pattern {
                    Pattern::Steady => assert_eq!(levels, [level]),
                    Pattern::Blink => assert_eq!(levels, [level, 0, level, 0, level, 0]),
                    Pattern::Breathe => assert!(levels.contains(&0)),
                }
                assert!(p.frame(now + Duration::from_secs(9)).is_none());
            }
        }
        for (color, level, seconds) in [(0,1,1), (1,0,1), (1,9,1), (1,1,0), (1,1,11)] {
            assert!(Pulse::new(color, Pattern::Blink, level, seconds, now).is_none());
        }
    }
}
