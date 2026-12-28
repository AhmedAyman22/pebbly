//! A focus session: time counted down on one Jira task, and what of it goes into the task's work
//! log. Pure: every call takes `utc` (Unix seconds), which goes on over a restart of Pebbly.

use super::jira::{date, Task};

/// Nobody looked at the session for this long (the PC slept, Pebbly was closed): that time wasn't
/// worked, so the session pauses where it was last seen.
const GAP_S: i64 = 150;

/// The end of a session stays in front this long.
pub const FOCUS_MOMENT_MS: u64 = 6000;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Focus {
    pub task: Task,
    /// When it was started.
    pub started: i64,
    goal_s: u32,
    /// Run before the current stretch.
    done_s: u32,
    /// The current stretch's start; `None`: paused.
    since: Option<i64>,
    /// Last looked at.
    seen: i64,
}

impl Focus {
    pub fn start(task: Task, minutes: u32, utc: i64) -> Self {
        Focus { task, started: utc, goal_s: minutes * 60, done_s: 0, since: Some(utc), seen: utc }
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// The seconds worked, never past the goal.
    pub fn ran_s(&self, utc: i64) -> u32 {
        let stretch = self.since.map_or(0, |s| (utc - s).clamp(0, self.goal_s as i64) as u32);
        (self.done_s + stretch).min(self.goal_s)
    }

    pub fn left_s(&self, utc: i64) -> u32 {
        self.goal_s - self.ran_s(utc)
    }

    /// How much of the goal is done, 0 to 1.
    pub fn part(&self, utc: i64) -> f32 {
        self.ran_s(utc) as f32 / self.goal_s.max(1) as f32
    }

    pub fn pause(&mut self, utc: i64) {
        self.done_s = self.ran_s(utc);
        self.since = None;
    }

    pub fn resume(&mut self, utc: i64) {
        if self.since.is_none() {
            self.since = Some(utc);
            self.seen = utc;
        }
    }

    pub fn add_minutes(&mut self, minutes: u32) {
        self.goal_s += minutes * 60;
    }

    /// Looks at the session: pauses it after a gap (or a clock set back). `true` when the goal
    /// is reached.
    pub fn look(&mut self, utc: i64) -> bool {
        if self.running() && !(0..=GAP_S).contains(&(utc - self.seen)) {
            self.pause(self.seen);
        }
        self.seen = utc;
        self.left_s(utc) == 0
    }

    /// The work it comes to, in Jira's whole minutes (it takes no less than one).
    pub fn spent(&self, utc: i64) -> Spent {
        Spent { task: self.task.clone(), started: self.started, minutes: ((self.ran_s(utc) + 30) / 60).max(1) }
    }
}

/// Time on its way into a task's work log.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Spent {
    pub task: Task,
    pub started: i64,
    pub minutes: u32,
}

/// "25 min", "1 h 05 min".
pub fn minutes_text(m: u32) -> String {
    if m < 60 { format!("{m} min") } else { format!("{} h {:02} min", m / 60, m % 60) }
}

/// A time as Jira's work log takes it: "2026-12-28T08:04:58.000+0000".
pub fn jira_time(utc: i64) -> String {
    let s = utc.rem_euclid(86_400);
    format!("{}T{:02}:{:02}:{:02}.000+0000", date(utc.div_euclid(86_400)), s / 3600, s / 60 % 60, s % 60)
}

/// Whether Jira's `answer` (a time in the account's own zone, "…T10:04:58.000+0200") is `utc`.
pub fn same_time(answer: &str, utc: i64) -> bool {
    let offset = || {
        let zone = answer.get(answer.len().checked_sub(5)?..)?;
        let n: i64 = zone.get(1..)?.parse().ok()?;
        let s = (n / 100 * 60 + n % 100) * 60;
        match zone.get(..1)? {
            "+" => Some(s),
            "-" => Some(-s),
            _ => None,
        }
    };
    offset().is_some_and(|o| answer.get(..19) == jira_time(utc + o).get(..19))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::jira::Category;

    const T: i64 = 1_798_445_098; // 2026-12-28T08:04:58Z

    fn task() -> Task {
        Task { key: "PB-12".into(), title: "Fix login".into(), status: "In Progress".into(), category: Category::Doing, url: "https://a.atlassian.net/browse/PB-12".into() }
    }

    /// Looks each minute, as the app at least does.
    fn work(f: &mut Focus, from: i64, minutes: i64) -> bool {
        (1..=minutes).map(|m| f.look(from + m * 60)).last().unwrap_or(false)
    }

    #[test]
    fn counts_down_to_the_goal() {
        let mut f = Focus::start(task(), 25, T);
        assert!(!work(&mut f, T, 24));
        assert_eq!((f.left_s(T + 24 * 60), f.spent(T + 24 * 60).minutes), (60, 24));
        assert!(f.look(T + 25 * 60));
        assert_eq!(f.spent(T + 25 * 60 + 100).minutes, 25, "a late look adds nothing");
        f.add_minutes(5);
        assert_eq!(f.left_s(T + 25 * 60), 300);
    }

    #[test]
    fn a_pause_is_not_work() {
        let mut f = Focus::start(task(), 25, T);
        work(&mut f, T, 10);
        f.pause(T + 600);
        assert!(!f.look(T + 7200));
        f.resume(T + 7200);
        assert!(f.running() && !f.look(T + 7260));
        assert_eq!(f.ran_s(T + 7260), 660);
        assert_eq!(f.spent(T + 7260), Spent { task: task(), started: T, minutes: 11 });
    }

    #[test]
    fn sleep_and_restarts_are_not_work() {
        let mut f = Focus::start(task(), 25, T);
        work(&mut f, T, 10);
        // Kept, Pebbly restarted within the minute: goes on.
        let mut f: Focus = serde_json::from_slice(&serde_json::to_vec(&f).unwrap()).unwrap();
        assert!(!f.look(T + 660) && f.running());
        assert!(!f.look(T + 9000), "not finished by sleeping");
        assert_eq!((f.running(), f.ran_s(T + 9000)), (false, 660));
        // The clock set back.
        f.resume(T + 9000);
        assert!(!f.look(T + 5000) && !f.running());
        assert_eq!(f.ran_s(T + 5000), 660);
    }

    #[test]
    fn times_as_jira_writes_them() {
        assert_eq!(jira_time(T), "2026-12-28T08:04:58.000+0000");
        for same in ["2026-12-28T10:04:58.000+0200", "2026-12-28T08:04:58.000+0000", "2026-12-28T04:34:58.000-0330"] {
            assert!(same_time(same, T), "{same}");
        }
        for other in ["2026-12-28T08:04:58.000+0200", "2026-12-28T08:04:59.000+0000", "", "é+000", "soon"] {
            assert!(!same_time(other, T), "{other}");
        }
        assert_eq!((minutes_text(25), minutes_text(65)), ("25 min".into(), "1 h 05 min".into()));
        assert_eq!(Focus::start(task(), 25, T).spent(T + 3).minutes, 1);
    }
}
