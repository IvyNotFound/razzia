//! When to check, and what. Pure computation, in UTC.

use chrono::{DateTime, TimeDelta, Utc};

/// Gives the network and the Windows session time to settle.
pub(crate) const STARTUP_DELAY: TimeDelta = TimeDelta::seconds(30);
/// Same reason, when the network comes back or after sleep.
pub(crate) const WAKE_DELAY: TimeDelta = TimeDelta::seconds(15);
/// At startup, a full check that succeeded this recently is enough: restarting Razzia, installing
/// it or a crash must not query the stores every time.
const RECENT_AT_STARTUP: TimeDelta = TimeDelta::minutes(30);
/// Same idea after sleep.
const RECENT_AT_WAKE: TimeDelta = TimeDelta::hours(1);
/// Stores rarely publish on the exact second.
const START_MARGIN: TimeDelta = TimeDelta::minutes(1);
const FIRST_BACKOFF: TimeDelta = TimeDelta::minutes(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Job {
    /// Search, then every store.
    Full,
    /// Search, then only the failing stores: the failures of other offers wait for the normal
    /// check.
    Retry,
    /// Offers already known of one store, for example after a login.
    Known,
}

#[derive(Debug, Clone)]
pub(crate) struct Plan {
    pub now: DateTime<Utc>,
    pub online: bool,
    pub paused: bool,
    /// "Check now": overrides the pause and the delays.
    pub manual: bool,
    pub full_requested: bool,
    pub known_requested: bool,
    pub hold_until: DateTime<Utc>,
    /// Last full check of this run, or the recent one of the previous run.
    pub last_full: Option<DateTime<Utc>>,
    pub interval: TimeDelta,
    pub retry_at: Option<DateTime<Utc>>,
    /// Start times of the announced offers.
    pub starts: Vec<DateTime<Utc>>,
}

impl Plan {
    /// `None`: sleep until a signal.
    pub fn next(&self) -> Option<(DateTime<Utc>, Job)> {
        if !self.online {
            return None;
        }
        if self.manual {
            return Some((self.now, Job::Full));
        }
        if self.paused {
            return None;
        }
        let full = match self.last_full {
            Some(last) if !self.full_requested => self
                .starts
                .iter()
                .map(|s| *s + START_MARGIN)
                .filter(|s| *s > last)
                .chain([last + self.interval])
                .min(),
            _ => Some(self.hold_until),
        };
        [
            full.map(|at| (at, Job::Full)),
            self.retry_at.map(|at| (at, Job::Retry)),
            self.known_requested
                .then_some((self.hold_until, Job::Known)),
        ]
        .into_iter()
        .flatten()
        // What is already due is brought to now: the full check wins.
        .map(|(at, job)| (at.max(self.hold_until).max(self.now), job))
        .min()
    }
}

/// Check that succeeded before this startup and is still valid. The interval then runs from it;
/// otherwise, a full check starts after [`STARTUP_DELAY`], whatever the interval.
pub(crate) fn still_recent(
    last: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    // A future date comes from a clock corrected since.
    last.filter(|at| (TimeDelta::zero()..RECENT_AT_STARTUP).contains(&(now - *at)))
}

/// True if waking up deserves a check, even before the interval ends.
pub(crate) fn stale_at_wake(last: Option<DateTime<Utc>>, now: DateTime<Utc>) -> bool {
    last.is_none_or(|at| now - at > RECENT_AT_WAKE)
}

/// Backoff after `failures` failed checks in a row, capped at the normal interval.
pub(crate) fn backoff(failures: u32, interval: TimeDelta) -> TimeDelta {
    (FIRST_BACKOFF * (1 << failures.saturating_sub(1).min(10))).min(interval)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: i64, minutes: i64) -> DateTime<Utc> {
        "2026-12-27T00:00:00Z".parse::<DateTime<Utc>>().unwrap()
            + TimeDelta::hours(hours)
            + TimeDelta::minutes(minutes)
    }

    fn plan() -> Plan {
        Plan {
            now: at(1, 0),
            online: true,
            paused: false,
            manual: false,
            full_requested: false,
            known_requested: false,
            hold_until: at(0, 0),
            last_full: Some(at(0, 0)),
            interval: TimeDelta::hours(6),
            retry_at: None,
            starts: vec![],
        }
    }

    #[test]
    fn the_first_check_waits_for_the_startup_delay() {
        let p = Plan {
            last_full: None,
            hold_until: at(1, 1),
            ..plan()
        };
        assert_eq!(p.next(), Some((at(1, 1), Job::Full)));
    }

    #[test]
    fn the_interval_is_the_default() {
        assert_eq!(plan().next(), Some((at(6, 0), Job::Full)));
    }

    #[test]
    fn an_announced_start_comes_first_and_only_once() {
        let p = Plan {
            starts: vec![at(8, 0), at(2, 0)],
            ..plan()
        };
        assert_eq!(p.next(), Some((at(2, 1), Job::Full)));
        let after = Plan {
            last_full: Some(at(2, 1)),
            now: at(2, 2),
            ..p
        };
        assert_eq!(after.next(), Some((at(8, 1), Job::Full)));
    }

    #[test]
    fn overdue_work_runs_now_and_the_full_check_wins() {
        let p = Plan {
            now: at(20, 0),
            retry_at: Some(at(3, 0)),
            known_requested: true,
            ..plan()
        };
        assert_eq!(p.next(), Some((at(20, 0), Job::Full)));
        let held = Plan {
            hold_until: at(20, 1),
            ..p
        };
        assert_eq!(held.next(), Some((at(20, 1), Job::Full)));
    }

    #[test]
    fn nothing_runs_offline_or_paused_except_a_manual_check() {
        let offline = Plan {
            online: false,
            manual: true,
            ..plan()
        };
        assert_eq!(offline.next(), None);
        let paused = Plan {
            paused: true,
            full_requested: true,
            ..plan()
        };
        assert_eq!(paused.next(), None);
        let manual = Plan {
            manual: true,
            ..paused
        };
        assert_eq!(manual.next(), Some((at(1, 0), Job::Full)));
    }

    #[test]
    fn backoff_doubles_up_to_the_interval() {
        let hours = TimeDelta::hours;
        let minutes = TimeDelta::minutes;
        assert_eq!(backoff(1, hours(6)), minutes(5));
        assert_eq!(backoff(2, hours(6)), minutes(10));
        assert_eq!(backoff(4, hours(6)), minutes(40));
        assert_eq!(backoff(8, hours(6)), hours(6));
        assert_eq!(backoff(u32::MAX, hours(1)), hours(1));
    }
}
