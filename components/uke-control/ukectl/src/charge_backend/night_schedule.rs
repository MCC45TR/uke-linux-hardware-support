// SPDX-License-Identifier: MIT

use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const NIGHT_START: i64 = 22 * HOUR;
const MORNING_END: i64 = 8 * HOUR;
const HISTORY_AGE: i64 = 15 * DAY;
const HISTORY_LIMIT: usize = 30;
const PREDICTION_MINIMUM: usize = 4;
const FALLBACK_LIMIT: usize = 7;

/// Milliseconds since local midnight. UTC timestamps are stored separately.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "i64", into = "i64")]
pub(super) struct LocalTime(i64);

impl LocalTime {
    pub(super) fn new(millis: i64) -> Option<Self> {
        (0..DAY).contains(&millis).then_some(Self(millis))
    }

    pub(super) fn parse(value: &str) -> Option<Self> {
        Self::new(i64::from(crate::actions::wake_minutes(value)?) * MINUTE)
    }

    pub(super) const DEFAULT_START: Self = Self(NIGHT_START);

    pub(super) fn until_next_night_ms(self, start: Self) -> i64 {
        let delay = start.0 - self.0;
        if delay > 0 { delay } else { delay + DAY }
    }

    pub(super) fn during_night(self) -> bool {
        self.0 >= NIGHT_START || self.0 / MINUTE <= MORNING_END / MINUTE
    }
}

impl TryFrom<i64> for LocalTime {
    type Error = &'static str;
    fn try_from(millis: i64) -> Result<Self, Self::Error> {
        Self::new(millis).ok_or("invalid time of day")
    }
}

impl From<LocalTime> for i64 {
    fn from(time: LocalTime) -> Self { time.0 }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FullSample {
    pub(super) local: LocalTime,
    pub(super) minutes_to_detach: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Session {
    pub(super) ended_unix_ms: i64,
    pub(super) start_local: LocalTime,
    pub(super) end_local: LocalTime,
    pub(super) duration_mins: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) full: Option<FullSample>,
}

impl Session {
    pub(super) fn eligible_for_learning(&self) -> bool {
        self.start_local.during_night()
            && self.end_local.during_night()
            && (180..=600).contains(&self.duration_mins)
    }
}

impl Session {
    fn eligible_for_fallback(&self) -> bool {
        let Some(full) = self.full else { return false; };
        let start = self.start_local.0 / MINUTE;
        let full_min = full.local.0 / MINUTE;
        let wait_to_full = (full_min - start).rem_euclid(24 * 60);
        self.ended_unix_ms > 0 && full.local.during_night()
            && (full.minutes_to_detach >= 300 || wait_to_full >= 360)
    }

    pub(super) fn recordable(&self) -> bool {
        self.eligible_for_fallback() || self.eligible_for_learning()
    }
}

fn recent_prediction(session: &Session, now_unix_ms: i64) -> bool {
    session.eligible_for_learning()
        && (now_unix_ms.saturating_sub(HISTORY_AGE)..=now_unix_ms).contains(&session.ended_unix_ms)
}

pub(super) fn prune_history(history: &mut Vec<Session>, now_unix_ms: i64) {
    history.sort_unstable_by_key(|session| session.ended_unix_ms);
    history.dedup_by_key(|session| session.ended_unix_ms);
    history.reverse();
    let mut fallback = 0;
    let mut prediction = 0;
    history.retain(|session| {
        if session.ended_unix_ms > now_unix_ms { return false; }
        let keep_fallback = fallback < FALLBACK_LIMIT && session.eligible_for_fallback();
        let keep_prediction = prediction < HISTORY_LIMIT && recent_prediction(session, now_unix_ms);
        fallback += usize::from(keep_fallback);
        prediction += usize::from(keep_prediction);
        keep_fallback || keep_prediction
    });
    history.reverse();
}

pub(super) struct FallbackWindow {
    pub(super) start: LocalTime,
    pub(super) earliest_end: LocalTime,
    earliest_start: LocalTime,
}

impl FallbackWindow {
    pub(super) fn contains(&self, local: LocalTime) -> bool {
        let current = local.0 / MINUTE;
        let start = self.earliest_start.0 / MINUTE;
        let end = self.earliest_end.0 / MINUTE;
        if start <= end { (start..=end).contains(&current) } else { current >= start || current <= end }
    }
}

pub(super) fn fallback_window(history: &[Session]) -> Option<FallbackWindow> {
    let records = history.iter().rev().filter(|session| session.eligible_for_fallback()).take(FALLBACK_LIMIT);
    let starts: Vec<i64> = records.clone().map(|session| {
        let minute = session.start_local.0 / MINUTE;
        if minute <= 120 { minute + 1440 } else { minute }
    }).collect();
    let len = i64::try_from(starts.len()).ok()?;
    let mean = starts.iter().sum::<i64>().checked_div(len)?;
    let variance = starts.iter().map(|minute| (minute - mean).pow(2)).sum::<i64>() / len;
    let deviation = variance.isqrt();
    let start = (mean % 1440) * MINUTE;
    let earliest_end = records.map(|session| session.end_local.0 / MINUTE * MINUTE).min()?;
    Some(FallbackWindow { start: LocalTime(start), earliest_end: LocalTime(earliest_end),
        earliest_start: LocalTime((start - deviation * MINUTE).max(0)) })
}

pub(super) fn prediction_end(history: &[Session], now_unix_ms: i64) -> Option<LocalTime> {
    let records: Vec<Session> = history.iter().rev().filter(|session| recent_prediction(session, now_unix_ms))
        .take(HISTORY_LIMIT).copied().collect();
    average_end(&records)
}

fn night_order(local_millis: i64) -> i64 {
    if local_millis <= MORNING_END {
        local_millis + DAY
    } else {
        local_millis
    }
}

/// Run on a pruned history. The learned disconnect time is averaged across midnight.
pub(super) fn average_end(history: &[Session]) -> Option<LocalTime> {
    if !(PREDICTION_MINIMUM..=HISTORY_LIMIT).contains(&history.len())
        || !history.iter().all(Session::eligible_for_learning)
    {
        return None;
    }
    let sum: i64 = history.iter().map(|session| night_order(session.end_local.0)).sum();
    LocalTime::new((sum / history.len() as i64) % DAY)
}

/// The OEM profile determines the time allowed for charging after release.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RechargeAllowance {
    OneHour,
    TwoHours,
}

impl RechargeAllowance {
    pub(super) fn for_tablet(fast_class: bool, quick_type: Option<u32>) -> Self {
        if fast_class && quick_type.is_some_and(|quick_type| quick_type != 1) {
            Self::OneHour
        } else {
            Self::TwoHours
        }
    }

    fn millis(self) -> i64 {
        match self {
            Self::OneHour => HOUR,
            Self::TwoHours => 2 * HOUR,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ReleaseTiming {
    History(RechargeAllowance),
    Prediction,
}

impl ReleaseTiming {
    fn recharge_ms(self) -> i64 {
        match self {
            Self::History(allowance) => allowance.millis(),
            Self::Prediction => HOUR,
        }
    }

    fn minimum_hold_ms(self) -> i64 {
        match self {
            Self::History(_) => 2 * HOUR,
            Self::Prediction => 75 * MINUTE,
        }
    }

    pub(super) fn limit_with_alarm(self, now: u64, release: u64, alarm: Option<u64>) -> Option<u64> {
        let Some(alarm) = alarm else { return Some(release); };
        let deadline = release.min(alarm.checked_sub(u64::try_from(self.recharge_ms() / 1000).ok()?)?);
        let minimum = u64::try_from(self.minimum_hold_ms() / 1000).ok()?;
        (deadline.checked_sub(now)? >= minimum).then_some(deadline)
    }
}

fn delay_before_wake(local: LocalTime, wake: i64, timing: ReleaseTiming) -> Option<i64> {
    let next_wake = if wake < local.0 { wake + DAY } else { wake };
    let delay = next_wake - timing.recharge_ms() - local.0;
    // A missed morning cutoff must never extend a hold into the following night.
    let morning = if local.0 / MINUTE > MORNING_END / MINUTE { DAY + MORNING_END } else { MORNING_END };
    (next_wake <= morning && delay >= timing.minimum_hold_ms()).then_some(delay)
}

pub(super) fn history_release_ms(
    local: LocalTime,
    learned_end: LocalTime,
    next_alarm: Option<LocalTime>,
    recharge: RechargeAllowance,
) -> Option<i64> {
    if !local.during_night() { return None; }
    history_cutoff_ms(local, learned_end, next_alarm, recharge)
}

pub(super) fn learned_release_ms(
    local: LocalTime, window: &FallbackWindow, next_alarm: Option<LocalTime>, recharge: RechargeAllowance,
) -> Option<i64> {
    if !window.contains(local) { return None; }
    history_cutoff_ms(local, window.earliest_end, next_alarm, recharge)
}

fn history_cutoff_ms(
    local: LocalTime, learned_end: LocalTime, next_alarm: Option<LocalTime>, recharge: RechargeAllowance,
) -> Option<i64> {
    let end = learned_end.0 / MINUTE * MINUTE;
    let alarm = next_alarm.map_or(DAY, |alarm| alarm.0 / MINUTE * MINUTE);
    let wake = MORNING_END.min(end).min(alarm);
    if wake == local.0 / MINUTE * MINUTE {
        return None;
    }
    delay_before_wake(local, wake, ReleaseTiming::History(recharge))
}

pub(super) fn predicted_release_ms(local: LocalTime, learned_end: LocalTime, alarm: LocalTime) -> Option<i64> {
    if !local.during_night() { return None; }
    let adjusted_end = night_order(learned_end.0 - 51 * MINUTE);
    let wake = (DAY + MORNING_END).min(adjusted_end).min(night_order(alarm.0)) % DAY;
    delay_before_wake(local, wake, ReleaseTiming::Prediction)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: i64, minute: i64) -> LocalTime {
        LocalTime::new(hour * HOUR + minute * MINUTE).unwrap()
    }

    fn session(start: LocalTime, end: LocalTime, duration_mins: u16) -> Session {
        Session { ended_unix_ms: 1, start_local: start, end_local: end, duration_mins, full: None }
    }

    #[test]
    fn actual_alarm_only_shortens_a_plan_and_preserves_the_minimum_hold() {
        let now = 1000;
        let learned = ReleaseTiming::History(RechargeAllowance::TwoHours);
        assert_eq!(learned.limit_with_alarm(now, 21000, None), Some(21000));
        assert_eq!(learned.limit_with_alarm(now, 21000, Some(28300)), Some(21000));
        assert_eq!(learned.limit_with_alarm(now, 21000, Some(15400)), Some(8200));
        assert_eq!(learned.limit_with_alarm(now, 21000, Some(15399)), None);
        assert_eq!(learned.limit_with_alarm(now, 21000, Some(1)), None);

        let prediction = ReleaseTiming::Prediction;
        assert_eq!(prediction.limit_with_alarm(now, 21000, Some(9100)), Some(5500));
        assert_eq!(prediction.limit_with_alarm(now, 21000, Some(9099)), None);
    }

    #[test]
    fn fallback_uses_witnessed_full_and_the_smallest_of_seven_end_minutes() {
        let make = |start, full, end, after_full| Session {
            full: Some(FullSample { local: full, minutes_to_detach: after_full }),
            ..session(start, end, 500)
        };
        let before_midnight = make(time(23, 30), time(2, 0), time(7, 15), 315);
        let after_midnight = make(time(0, 30), time(6, 45), time(7, 30), 45);
        assert!(before_midnight.eligible_for_fallback() && after_midnight.eligible_for_fallback());
        assert!(!session(time(23, 30), time(7, 15), 500).eligible_for_fallback());
        assert!(!make(time(0, 30), time(4, 50), time(8, 0), 190).eligible_for_fallback());
        assert!(!make(time(0, 30), time(8, 1), time(14, 0), 359).eligible_for_fallback());
        let window = fallback_window(&[before_midnight, after_midnight]).unwrap();
        assert_eq!(window.start, time(0, 0));
        assert_eq!(window.earliest_end, time(7, 15));
        assert_eq!(window.earliest_start, time(0, 0));
        assert_eq!(learned_release_ms(time(1, 0), &window, None, RechargeAllowance::TwoHours),
            Some(4 * HOUR + 15 * MINUTE));
        assert_eq!(time(23, 0).until_next_night_ms(window.start), HOUR);

        let too_old = make(time(23, 0), time(7, 0), time(6, 0), 360);
        let mut history = vec![too_old];
        history.extend((2..=8).map(|ended_unix_ms| Session { ended_unix_ms, ..before_midnight }));
        assert_eq!(fallback_window(&history).unwrap().earliest_end, time(7, 15));
    }

    #[test]
    fn oem_learning_boundaries() {
        assert!(session(time(22, 0), time(8, 0), 600).eligible_for_learning());
        assert!(session(time(23, 0), time(2, 0), 180).eligible_for_learning());
        assert!(!session(time(21, 59), time(2, 0), 241).eligible_for_learning());
        assert!(!session(time(23, 0), time(8, 1), 541).eligible_for_learning());
        assert!(!session(time(23, 0), time(2, 0), 179).eligible_for_learning());
        assert!(!session(time(22, 0), time(8, 0), 601).eligible_for_learning());
        assert!(LocalTime(MORNING_END + MINUTE - 1).during_night());
        assert!(LocalTime::new(-1).is_none());
        assert!(LocalTime::new(DAY).is_none());
    }

    #[test]
    fn average_uses_cross_midnight_time_and_minimum_history() {
        let history = [
            session(time(22, 0), time(6, 0), 480),
            session(time(23, 0), time(7, 0), 480),
        ].repeat(2);
        assert_eq!(average_end(&history[..3]), None);
        assert_eq!(average_end(&history), Some(time(6, 30)));
        let midnight = [
            session(time(22, 0), time(23, 30), 180),
            session(time(22, 0), time(0, 30), 180),
        ].repeat(2);
        assert_eq!(average_end(&midnight), Some(time(0, 0)));
    }

    #[test]
    fn history_excludes_expired_future_duplicate_and_ineligible_sessions() {
        let now = 20 * DAY;
        let valid = session(time(22, 0), time(6, 0), 480);
        let mut history = vec![
            Session { ended_unix_ms: now - HISTORY_AGE + 1, ..valid },
            Session { ended_unix_ms: now - HISTORY_AGE - 1, ..valid },
            Session { ended_unix_ms: now + 1, ..valid },
            Session { ended_unix_ms: now - 1, ..valid },
            Session { ended_unix_ms: now - 1, ..valid },
            Session { ended_unix_ms: now, duration_mins: 179, ..valid },
        ];
        prune_history(&mut history, now);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].ended_unix_ms, now - HISTORY_AGE + 1);
        assert_eq!(history[1].ended_unix_ms, now - 1);

        history.extend((2..=40).rev().map(|day| Session { ended_unix_ms: now - day, ..valid }));
        prune_history(&mut history, now);
        assert_eq!(history.len(), HISTORY_LIMIT);
        assert_eq!(history[0].ended_unix_ms, now - 30);
        assert_eq!(history[29].ended_unix_ms, now - 1);
    }

    #[test]
    fn prediction_uses_alarm_and_seventy_five_minute_floor() {
        let end = time(6, 30);
        assert_eq!(predicted_release_ms(time(23, 0), end, time(7, 0)), Some(5 * HOUR + 39 * MINUTE));
        assert_eq!(predicted_release_ms(time(23, 0), end, time(5, 0)), Some(5 * HOUR));
        assert_eq!(predicted_release_ms(time(2, 45), end, time(5, 0)), Some(75 * MINUTE));
        assert_eq!(predicted_release_ms(time(2, 46), end, time(5, 0)), None);
        assert_eq!(predicted_release_ms(time(4, 5), end, time(5, 0)), None);
    }

    #[test]
    fn history_reserves_recharge_time_and_two_hour_floor() {
        use RechargeAllowance::{OneHour, TwoHours};
        assert_eq!(history_release_ms(time(23, 0), time(7, 0), Some(time(6, 30)), TwoHours),
            Some(5 * HOUR + 30 * MINUTE));
        assert_eq!(history_release_ms(time(23, 0), time(9, 0), None, OneHour), Some(8 * HOUR));
        assert_eq!(history_release_ms(time(4, 0), time(8, 0), None, TwoHours), Some(2 * HOUR));
        assert_eq!(history_release_ms(LocalTime(4 * HOUR + 1), time(8, 0), None, TwoHours), None);
        assert_eq!(history_release_ms(time(6, 1), time(8, 0), None, TwoHours), None);
    }

    #[test]
    fn tablet_allowance_and_wake_time_follow_the_stock_contract() {
        use RechargeAllowance::{OneHour, TwoHours};
        assert_eq!(RechargeAllowance::for_tablet(false, Some(2)), TwoHours);
        assert_eq!(RechargeAllowance::for_tablet(true, Some(1)), TwoHours);
        assert_eq!(RechargeAllowance::for_tablet(true, None), TwoHours);
        assert_eq!(RechargeAllowance::for_tablet(true, Some(2)), OneHour);
        assert_eq!(LocalTime::parse("07:30"), Some(time(7, 30)));
        for invalid in ["7:30", "07:60", "24:00", "07:+1", "0700"] {
            assert_eq!(LocalTime::parse(invalid), None);
        }
    }

    #[test]
    fn next_night_rearms_after_the_current_night_has_started() {
        assert_eq!(time(2, 0).until_next_night_ms(LocalTime::DEFAULT_START), 20 * HOUR);
        assert_eq!(time(21, 59).until_next_night_ms(LocalTime::DEFAULT_START), MINUTE);
        assert_eq!(time(22, 0).until_next_night_ms(LocalTime::DEFAULT_START), DAY);
        assert_eq!(time(23, 59).until_next_night_ms(LocalTime::DEFAULT_START), 22 * HOUR + MINUTE);
    }

    #[test]
    fn overnight_owner_refuses_daytime_and_already_passed_morning_targets() {
        assert_eq!(predicted_release_ms(time(14, 0), time(6, 30), time(7, 0)), None);
        assert_eq!(predicted_release_ms(time(6, 0), time(6, 30), time(5, 0)), None);
        assert_eq!(history_release_ms(time(6, 0), time(6, 30), Some(time(5, 0)),
            RechargeAllowance::OneHour), None);
    }
}
