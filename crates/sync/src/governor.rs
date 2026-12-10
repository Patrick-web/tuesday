//! How often to poll, so a working day fits in the daily call limit (docs/plan.md,
//! section 3). Pure arithmetic, no clock: the caller passes the time in.
//!
//! The base interval follows what you are doing: 20 s while you use Tuesday, 60 s when
//! it is in front but idle, 180 s in the background, nothing while the Mac sleeps. Then
//! the calls left today (less a reserve kept for edits) are spread over the rest of the
//! working day; when that allows fewer polls than the base interval would use, the
//! interval stretches. Below the reserve, only a manual refresh (⌘R) calls monday.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    /// Window focused, input in the last 2 minutes.
    Active,
    /// Window focused, no recent input.
    Idle,
    /// Another app is in front.
    Background,
    /// The Mac is asleep or the screen is locked.
    Asleep,
}

#[derive(Debug, Clone)]
pub struct Governor {
    pub daily_limit: u64,
    /// Kept for edits; polling never spends it.
    pub reserve: u64,
    /// How long a working day is assumed to last from the first poll.
    pub workday: Duration,
    /// Average calls per poll (1 when nothing changed, 2 or more when something did).
    pub calls_per_poll: f64,
}

impl Default for Governor {
    fn default() -> Self {
        Self {
            daily_limit: 1000,
            reserve: 150,
            workday: Duration::from_secs(10 * 3600),
            calls_per_poll: 1.25,
        }
    }
}

const DAY: u64 = 24 * 3600;
const ACTIVE_SHARE: f64 = 0.5;
const QUIET_INTERVAL: f64 = 120.0;

impl Governor {
    pub fn base(activity: Activity) -> Option<Duration> {
        match activity {
            Activity::Active => Some(Duration::from_secs(20)),
            Activity::Idle => Some(Duration::from_secs(60)),
            Activity::Background => Some(Duration::from_secs(180)),
            Activity::Asleep => None,
        }
    }

    /// Calls polling may still spend today.
    pub fn spendable(&self, used_today: u64) -> u64 {
        self.daily_limit
            .saturating_sub(self.reserve)
            .saturating_sub(used_today)
    }

    /// Time until the next poll, or `None` to stop polling (asleep, or only the reserve
    /// is left). `now` and `day_start` are seconds since 1970 (UTC); `day_start` is the
    /// first poll of this UTC day.
    pub fn interval(
        &self,
        activity: Activity,
        used_today: u64,
        now: u64,
        day_start: u64,
    ) -> Option<Duration> {
        let base = Self::base(activity)?;
        let spendable = self.spendable(used_today);
        if spendable == 0 {
            return None;
        }
        // The limit resets at midnight UTC.
        let midnight = (now / DAY + 1) * DAY;
        let end = (day_start + self.workday.as_secs())
            .max(now + 2 * 3600)
            .min(midnight);
        let horizon = end.saturating_sub(now).max(60) as f64;
        let polls = spendable as f64 / self.calls_per_poll;
        // Assume half the rest of the day is spent using Tuesday and the other half
        // idle or in the background (about one poll in 2 minutes). Polls the quiet
        // half won't use go to the active half.
        let quiet_polls = horizon * (1.0 - ACTIVE_SHARE) / QUIET_INTERVAL;
        let active_polls = (polls - quiet_polls).max(polls * 0.25).max(1.0);
        let active = horizon * ACTIVE_SHARE / active_polls;
        let scale = match activity {
            Activity::Active => 1.0,
            Activity::Idle => 2.0,
            _ => 4.0,
        };
        Some(base.max(Duration::from_secs_f64(active * scale)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_START: u64 = 1_796_860_800 + 6 * 3600; // 06:00 UTC, 09:00 in Nairobi

    #[test]
    fn follows_activity_and_stops_at_the_reserve() {
        let g = Governor::default();
        let at = |a, used| g.interval(a, used, DAY_START + 3600, DAY_START);
        assert_eq!(at(Activity::Asleep, 0), None);
        assert_eq!(at(Activity::Background, 0), Some(Duration::from_secs(180)));
        assert_eq!(at(Activity::Idle, 0), Some(Duration::from_secs(60)));
        assert!(at(Activity::Active, 0).unwrap() >= Duration::from_secs(20));
        assert_eq!(
            at(Activity::Active, 850),
            None,
            "the last 150 are kept for edits"
        );
        assert!(
            at(Activity::Active, 800).unwrap() > Duration::from_secs(120),
            "few calls left: polls stretch out"
        );
    }

    /// Simulates a 10-hour day with 5 boards open. One poll covers all 5 boards; a
    /// quarter of polls find changes and cost a second call. Returns calls used and the
    /// median wait between polls while active.
    fn simulate(activity_at: impl Fn(u64) -> Activity) -> (u64, u64) {
        let g = Governor::default();
        let mut now = DAY_START;
        let end = DAY_START + 10 * 3600;
        let mut used = 0u64;
        let mut active_gaps = vec![];
        let mut seed = 7u64;
        let mut chance = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % 100
        };
        while now < end {
            let activity = activity_at((now - DAY_START) % 3600 / 60);
            let Some(wait) = g.interval(activity, used, now, DAY_START) else {
                now += 60;
                continue;
            };
            now += wait.as_secs().max(1);
            used += 1 + u64::from(chance() < 25);
            if activity == Activity::Active {
                active_gaps.push(wait.as_secs());
            }
        }
        active_gaps.sort_unstable();
        (
            used,
            active_gaps.get(active_gaps.len() / 2).copied().unwrap_or(0),
        )
    }

    /// 4 h of use, 3 h idle, 3 h in the background, interleaved through each hour.
    #[test]
    fn a_working_day_fits_the_budget() {
        let (used, median) = simulate(|minute| match minute {
            0..24 => Activity::Active,
            24..42 => Activity::Idle,
            _ => Activity::Background,
        });
        println!("mixed day: {used} calls, median gap while active {median} s");
        assert!(used <= 850, "used {used} calls");
        assert!(
            median <= 45,
            "changes show within 45 s while you work ({median} s)"
        );
    }

    /// Worst case: 10 hours of non-stop use still leaves the reserve for edits.
    #[test]
    fn ten_busy_hours_fit_the_budget() {
        let (used, median) = simulate(|_| Activity::Active);
        println!("busy day: {used} calls, median gap {median} s");
        assert!(used <= 850, "used {used} calls");
    }
}
